//! `http-streams` through a store: a part out of a source, an answer into a sink, and the limits.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use tokio::sync::Semaphore;
use wasmtime::Store;

use super::{MAX_PART_BYTES, OWN_PART_BUFFERS, earned};
use crate::{
    PluginLimits,
    failure::codes,
    http::{
        HttpGrant,
        fake_s3::{FakeS3, KEY_ID, reply},
        signed_tests::grant,
    },
    runtime::{CLEANUP_TIME, HTTP_TIME_BUDGET, PluginStoreState, SandboxEngine},
    streams::{BytesSource, MemorySink, SourceReader},
};

/// A store with `grant`, and the flag that stops its calls.
fn store(grant: HttpGrant) -> (Store<PluginStoreState>, Arc<AtomicBool>) {
    let cancel = Arc::new(AtomicBool::new(false));
    let mut store = SandboxEngine::new(PluginLimits::default(), 5_000)
        .expect("a sandbox")
        .create_store("plugin", "1.0.0", Arc::clone(&cancel))
        .expect("a store");
    store.data_mut().http = Some(grant);
    (store, cancel)
}

/// Bytes that tell where they come from.
fn contents(length: usize) -> Vec<u8> {
    (0..length).map(|at| (at / 251 + at) as u8).collect()
}

fn put(store: &mut Store<PluginStoreState>, bytes: Vec<u8>) -> u32 {
    let source = Arc::new(BytesSource::new("file", bytes));
    store.data_mut().streams.add_source(source)
}

fn sink(store: &mut Store<PluginStoreState>) -> (u32, MemorySink) {
    let sink = MemorySink::new();
    let handle = store
        .data_mut()
        .streams
        .add_sink(Box::new(sink.clone()), u64::MAX);
    (handle, sink)
}

/// Longer than a window, from the middle of the source: hashed, signed and sent as one body.
#[tokio::test]
async fn a_part_of_a_source_is_signed_and_sent() {
    let server = FakeS3::verifying().await;
    let (mut store, _) = store(grant(server.port, true));
    let bytes = contents(5 * 1024 * 1024);
    let source = put(&mut store, bytes.clone());
    let answer = store
        .data_mut()
        .http_send(
            "PUT".to_owned(),
            "/bucket/a b?partNumber=1&uploadId=x+y".to_owned(),
            Vec::new(),
            source,
            1000,
            3 * 1024 * 1024 + 7,
        )
        .await
        .expect("an answer");
    assert_eq!(
        (answer.status, answer.body.as_slice()),
        (200, b"stored".as_slice())
    );
    let seen = server.requests().remove(0);
    assert_eq!(seen.target, "/bucket/a%20b?partNumber=1&uploadId=x%2By");
    assert!(seen.body == bytes[1000..1000 + 3 * 1024 * 1024 + 7]);
}

/// Too long a part, a source that ends early, a handle nobody gave out: nothing is sent.
#[tokio::test]
async fn a_part_beyond_its_limits_is_not_sent() {
    let server = FakeS3::verifying().await;
    let (mut store, _) = store(grant(server.port, false));
    let source = put(&mut store, contents(100));
    for (handle, offset, length, code) in [
        (
            source,
            0,
            MAX_PART_BYTES + 1,
            codes::PLUGIN_REQUEST_TOO_LARGE,
        ),
        (source, 0, 101, codes::PLUGIN_SOURCE_FAILED),
        (source, 101, 1, codes::PLUGIN_SOURCE_FAILED),
        (source, u64::MAX, 1, codes::PLUGIN_SOURCE_FAILED),
        (source + 9, 0, 1, codes::PLUGIN_UNKNOWN_HANDLE),
    ] {
        let failure = store
            .data_mut()
            .http_send(
                "PUT".to_owned(),
                "/bucket/key".to_owned(),
                Vec::new(),
                handle,
                offset,
                length,
            )
            .await
            .expect_err(code);
        assert_eq!(failure.code.as_deref(), Some(code));
    }
    assert!(server.requests().is_empty());
}

/// A 2xx body goes into the sink and not to the plugin; its contents are the person's, unmasked.
#[tokio::test]
async fn an_answer_goes_into_the_sink() {
    let mut bytes = contents(3 * 1024 * 1024);
    bytes.extend_from_slice(KEY_ID.as_bytes());
    let body = bytes.clone();
    let server = FakeS3::start(move |seen| match seen.verify() {
        Ok(()) => reply("206 Partial Content", "ETag: \"x\"\r\n", &body),
        Err(why) => reply("403 Forbidden", "", why.as_bytes()),
    })
    .await;
    let (mut store, _) = store(grant(server.port, false));
    let (out, sink) = sink(&mut store);
    let range = ("Range".to_owned(), "bytes=0-".to_owned());
    let answer = store
        .data_mut()
        .http_receive(
            "/bucket/key".to_owned(),
            vec![range],
            out,
            bytes.len() as u64,
        )
        .await
        .expect("an answer");
    assert_eq!(answer.status, 206);
    assert!(answer.body.is_empty());
    assert!(answer.headers.iter().any(|(name, _)| name == "etag"));
    assert!(sink.contents() == bytes);
    assert_eq!(store.data_mut().streams.committed(out), bytes.len() as u64);
    assert_eq!(server.requests()[0].header("range"), Some("bytes=0-"));
}

/// Any other status is an answer, masked as `http.request` masks it, and leaves the sink alone; a
/// wrong clock has its code here as well.
#[tokio::test]
async fn another_status_leaves_the_sink_alone() {
    let server = FakeS3::start(|_| {
        let body = format!("<Code>InvalidAccessKeyId</Code>{KEY_ID}");
        reply("403 Forbidden", "", body.as_bytes())
    })
    .await;
    let (mut store, _) = store(grant(server.port, false));
    let (out, sink) = sink(&mut store);
    let answer = store
        .data_mut()
        .http_receive("/bucket/key".to_owned(), Vec::new(), out, 10)
        .await
        .expect("an answer");
    assert_eq!(answer.status, 403);
    assert_eq!(answer.body, b"<Code>InvalidAccessKeyId</Code>[redacted]");
    assert!(sink.contents().is_empty());

    let server =
        FakeS3::start(|_| reply("403 Forbidden", "", b"<Code>RequestTimeTooSkewed</Code>")).await;
    store.data_mut().http = Some(grant(server.port, false));
    let failure = store
        .data_mut()
        .http_receive("/bucket/key".to_owned(), Vec::new(), out, 10)
        .await
        .expect_err("a wrong clock");
    assert_eq!(failure.code.as_deref(), Some(codes::PLUGIN_CLOCK_WRONG));
}

/// More than `length` is refused, stated or not; a body that ends early is no answer.
#[tokio::test]
async fn an_answer_of_another_length_is_refused() {
    let unstated = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n12345678901".to_vec();
    let cut = b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n12345".to_vec();
    for (answer, code) in [
        (
            reply("200 OK", "", b"12345678901"),
            codes::PLUGIN_HTTP_TOO_LARGE,
        ),
        (unstated, codes::PLUGIN_HTTP_TOO_LARGE),
        (cut, codes::PLUGIN_HTTP_FAILED),
    ] {
        let server = FakeS3::start(move |_| answer.clone()).await;
        let (mut store, _) = store(grant(server.port, false));
        let (out, sink) = sink(&mut store);
        let failure = store
            .data_mut()
            .http_receive("/bucket/key".to_owned(), Vec::new(), out, 10)
            .await
            .expect_err(code);
        assert_eq!(failure.code.as_deref(), Some(code));
        assert!(sink.contents().len() <= 10);
    }
}

/// A connection that closes ends a body of no stated length: the range says how long it was to be.
#[tokio::test]
async fn a_body_shorter_than_its_range_is_no_answer() {
    let short = b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-9/20\r\n\
                  Connection: close\r\n\r\n12345";
    let whole = b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-9/20\r\n\
                  Connection: close\r\n\r\n1234567890";
    for (answer, code) in [
        (short.to_vec(), Some(codes::PLUGIN_HTTP_FAILED)),
        (whole.to_vec(), None),
    ] {
        let server = FakeS3::start(move |_| answer.clone()).await;
        let (mut store, _) = store(grant(server.port, false));
        let (out, _) = sink(&mut store);
        let answer = store
            .data_mut()
            .http_receive("/bucket/key".to_owned(), Vec::new(), out, 10)
            .await;
        assert_eq!(
            answer.err().and_then(|failure| failure.code).as_deref(),
            code
        );
    }
}

/// A source that tells which parts it was asked to keep.
struct Watched {
    bytes: BytesSource,
    held: std::sync::Mutex<Vec<u64>>,
}

#[async_trait::async_trait]
impl SourceReader for Watched {
    fn info(&self) -> rc_plugin_api::SourceInfo {
        self.bytes.info()
    }

    fn hold_from(&self, offset: u64) {
        self.held.lock().expect("the parts").push(offset);
    }

    async fn read_at(&self, offset: u64, length: usize) -> std::io::Result<Vec<u8>> {
        self.bytes.read_at(offset, length).await
    }
}

/// What a source keeps costs memory: a request that is refused, or that carries nothing of it,
/// makes it keep nothing.
#[tokio::test]
async fn only_a_part_that_is_sent_is_kept() {
    let server = FakeS3::verifying().await;
    let (mut store, _) = store(grant(server.port, false));
    let watched = Arc::new(Watched {
        bytes: BytesSource::new("file", contents(100)),
        held: std::sync::Mutex::default(),
    });
    let source = store
        .data_mut()
        .streams
        .add_source(Arc::clone(&watched) as Arc<dyn SourceReader>);
    let foreign = "http://elsewhere.example.net/key";
    let host = [("Host".to_owned(), "elsewhere".to_owned())];
    let long = MAX_PART_BYTES + 1;
    for (url, headers, offset, length, passes) in [
        (foreign, &[][..], 1, 10, false),
        ("/bucket/key", &host[..], 2, 10, false),
        ("/bucket/key", &[][..], 3, long, false),
        ("/bucket/key", &[][..], 4, 0, true),
        ("/bucket/key", &[][..], 5, 10, true),
    ] {
        let sent = store
            .data_mut()
            .http_send(
                "PUT".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                source,
                offset,
                length,
            )
            .await;
        assert_eq!(sent.is_ok(), passes, "{url} from {offset}");
    }
    assert_eq!(*watched.held.lock().expect("the parts"), [5]);
}

async fn send_one(store: &mut Store<PluginStoreState>, source: u32) -> Result<u16, String> {
    store
        .data_mut()
        .http_send(
            "PUT".to_owned(),
            "/bucket/key".to_owned(),
            Vec::new(),
            source,
            0,
            10,
        )
        .await
        .map(|answer| answer.status)
        .map_err(|failure| failure.code.unwrap_or_default())
}

/// A part waits for a free buffer; the wait costs the plugin nothing and ends when the person
/// stops the call. What the plugin began at the server it can still take back.
#[tokio::test]
async fn a_part_waits_for_a_buffer_and_can_be_stopped() {
    let server = FakeS3::verifying().await;
    let buffers: &'static Semaphore = Box::leak(Box::new(Semaphore::new(1)));
    let mut limited = grant(server.port, false);
    limited.part_buffers = buffers;
    let (mut store, cancel) = store(limited);
    let source = put(&mut store, contents(10));

    // Two seconds of the call's HTTP time are left, and the wait is longer than that.
    let spent = HTTP_TIME_BUDGET - CLEANUP_TIME - Duration::from_secs(2);
    assert!(store.data_mut().credit_http_time(spent, spent));
    let held = buffers.acquire().await.expect("a buffer");
    let (sent, ()) = tokio::join!(send_one(&mut store, source), async {
        tokio::time::sleep(Duration::from_millis(2500)).await;
        assert!(server.requests().is_empty(), "sent without a buffer");
        drop(held);
    });
    assert_eq!(sent, Ok(200));
    assert_eq!(buffers.available_permits(), 1);

    let held = buffers.acquire().await.expect("a buffer");
    let started = Instant::now();
    let (sent, ()) = tokio::join!(send_one(&mut store, source), async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        cancel.store(true, Ordering::Relaxed);
    });
    assert_eq!(sent, Err(codes::PLUGIN_CANCELLED.to_owned()));
    assert!(started.elapsed() < Duration::from_secs(2));
    drop(held);
    assert_eq!(server.requests().len(), 1);

    let grant = store.data_mut().http.clone().expect("a grant");
    let undone = grant
        .request("DELETE", "/bucket/key?uploadId=1", &[], vec![])
        .await
        .expect("an answer");
    assert_eq!(undone.status, 200);
}

/// The slow uploads of one connection leave buffers to the others.
#[tokio::test]
async fn one_connection_never_holds_every_buffer() {
    let (slow, quick) = (FakeS3::silent().await, FakeS3::verifying().await);
    let buffers: &'static Semaphore = Box::leak(Box::new(Semaphore::new(OWN_PART_BUFFERS + 1)));
    let limited = |port| {
        let mut limited = grant(port, false);
        limited.part_buffers = buffers;
        limited
    };
    let blocked = limited(slow.port);
    let mut running = Vec::new();
    for _ in 0..OWN_PART_BUFFERS + 2 {
        let (mut store, cancel) = store(blocked.clone());
        let source = put(&mut store, contents(10));
        let sending = tokio::spawn(async move { send_one(&mut store, source).await });
        running.push((sending, cancel));
    }
    let own = Arc::clone(&blocked.own_parts);
    tokio::time::timeout(Duration::from_secs(5), async {
        while own.available_permits() > 0 || buffers.available_permits() > 1 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("its uploads run");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(buffers.available_permits(), 1, "the rest is the others'");

    let (mut store, _) = store(limited(quick.port));
    let source = put(&mut store, contents(10));
    assert_eq!(send_one(&mut store, source).await, Ok(200));
    for (sending, cancel) in running {
        cancel.store(true, Ordering::Relaxed);
        let ended = sending.await.expect("the task");
        assert_eq!(ended, Err(codes::PLUGIN_CANCELLED.to_owned()));
    }
    assert_eq!(own.available_permits(), OWN_PART_BUFFERS);
}

/// A part on its way ends with the call, and what the plugin began at the server it can still
/// take back.
#[tokio::test]
async fn a_part_in_flight_is_stopped_and_can_be_taken_back() {
    let server = FakeS3::silent().await;
    let (mut store, cancel) = store(grant(server.port, false));
    let source = put(&mut store, contents(10));
    let started = Instant::now();
    let (sent, ()) = tokio::join!(send_one(&mut store, source), async {
        while server.requests().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        cancel.store(true, Ordering::Relaxed);
    });
    assert_eq!(sent, Err(codes::PLUGIN_CANCELLED.to_owned()));
    assert!(started.elapsed() < Duration::from_secs(2), "it waited");
    let grant = store.data_mut().http.clone().expect("a grant");
    let undone = grant
        .request("DELETE", "/bucket/key?uploadId=1", &[], vec![])
        .await
        .expect("an answer");
    assert_eq!(undone.status, 200);
}

/// A server that keeps many small requests waiting spends the call's HTTP time; what was moved
/// earns its own.
#[tokio::test]
async fn only_moved_bytes_earn_time() {
    let server = FakeS3::verifying().await;
    let (mut store, _) = store(grant(server.port, false));
    let source = put(&mut store, contents(10));
    assert!(
        store
            .data_mut()
            .credit_http_time(HTTP_TIME_BUDGET, HTTP_TIME_BUDGET)
    );
    assert_eq!(
        send_one(&mut store, source).await,
        Err(codes::PLUGIN_HTTP_TIME_BUDGET.to_owned())
    );
    assert!(server.requests().is_empty());
    assert_eq!(earned(0), Duration::ZERO);
    assert_eq!(earned(MAX_PART_BYTES), Duration::from_secs(1024));
    assert!(earned(u64::MAX) < Duration::from_secs(31 * 24 * 60 * 60));
}

/// Parts leave the end of the call's HTTP time to the request that takes the upload back.
#[tokio::test]
async fn parts_leave_time_to_take_an_upload_back() {
    let server = FakeS3::silent().await;
    let (mut store, _) = store(grant(server.port, false));
    let source = put(&mut store, contents(10));
    let left = Duration::from_millis(300);
    let spent = HTTP_TIME_BUDGET - CLEANUP_TIME - left;
    assert!(store.data_mut().credit_http_time(spent, spent));
    let started = Instant::now();
    let failed = Err(codes::PLUGIN_HTTP_FAILED.to_owned());
    assert_eq!(send_one(&mut store, source).await, failed);
    assert!(started.elapsed() < Duration::from_secs(3), "it waited");
    let over = Err(codes::PLUGIN_HTTP_TIME_BUDGET.to_owned());
    assert_eq!(send_one(&mut store, source).await, over);
    assert_eq!(server.requests().len(), 1);
    assert!(store.data_mut().http_time_left(), "for the last request");
}

/// A store without a grant sends nothing.
#[tokio::test]
async fn a_store_without_a_grant_is_denied() {
    let (mut store, _) = store(grant(9, false));
    store.data_mut().http = None;
    let source = put(&mut store, contents(10));
    assert_eq!(
        send_one(&mut store, source).await,
        Err(codes::PLUGIN_HTTP_DENIED.to_owned())
    );
}
