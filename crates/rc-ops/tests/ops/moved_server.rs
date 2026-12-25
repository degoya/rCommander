//! A connection that leads to another server while a job runs on it, or before a kept job is
//! resumed (RC-130-23): the job ends or waits with `server_moved`, the other server stays as it
//! was.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use crate::support::{
    Harness, exists,
    flaky::{Flaky, wait_until},
    mem, payload, read, write,
};
use async_trait::async_trait;
use rc_ops::{
    Backend, JobId, JobKind, JobOptions, JobServers, JobSpec, JobState, OpsError, Reconnect,
    RetryPolicy, SavedJob,
};
use rc_vfs::{BackendId, MemoryFs, Vfs, VfsPath};

const SIZE: usize = 2 * 1024 * 1024;
const HALF: u64 = 1024 * 1024 + 123;
const SERVER: BackendId = BackendId::sftp(1);

/// Opens each of `servers` in turn, the last one from then on, and names the one it opened.
struct Opener {
    servers: Mutex<Vec<(Flaky, &'static str)>>,
    opened: Mutex<Option<&'static str>>,
}

#[async_trait]
impl Reconnect for Opener {
    async fn reconnect(&self, _backend: &BackendId) -> Result<Arc<dyn Vfs>, OpsError> {
        let mut servers = self.servers.lock().expect("servers");
        let (server, name) = if servers.len() > 1 {
            servers.remove(0)
        } else {
            servers[0].clone()
        };
        *self.opened.lock().expect("opened") = Some(name);
        Ok(Arc::new(server))
    }

    fn server(&self, _backend: &BackendId) -> Option<String> {
        self.opened.lock().expect("opened").map(str::to_owned)
    }
}

fn upload() -> JobSpec {
    JobSpec {
        kind: JobKind::Copy {
            sources: vec![mem(2, "/home/big.bin")],
            target: VfsPath {
                backend: SERVER,
                path: "/up".into(),
            },
        },
        options: JobOptions::default(),
    }
}

/// `/home/big.bin` here and the server `one`, whose connection breaks in the middle of the file.
async fn start() -> (Harness, Flaky, Vec<u8>) {
    let harness = Harness::start();
    harness.queue.set_retry(RetryPolicy {
        attempts: 3,
        delay: Duration::from_millis(5),
    });
    let local = harness.memory(2);
    let one = Flaky::new(MemoryFs::new());
    harness.queue.register(
        SERVER,
        Backend::new(Arc::new(one.clone())).on_server(Some("one".to_owned())),
    );
    let data = payload(SIZE, 7);
    write(&local, "/home/big.bin", &data).await;
    {
        let mut link = one.link();
        link.break_writes_after = Some(HALF);
        link.write_breaks = 1;
    }
    (harness, one, data)
}

fn opens(harness: &Harness, servers: &[(&Flaky, &'static str)]) {
    let servers = servers
        .iter()
        .map(|(server, name)| (Flaky::clone(server), *name))
        .collect();
    harness.queue.set_reconnect(Arc::new(Opener {
        servers: Mutex::new(servers),
        opened: Mutex::new(None),
    }));
}

/// The kept upload, begun on the server `began`, in the queue again and resumed.
fn resumed(harness: &Harness, began: Option<&str>) -> JobId {
    let restored = harness
        .queue
        .restore(SavedJob {
            servers: JobServers {
                source: None,
                target: began.map(str::to_owned),
            },
            record: 9,
            spec: upload(),
            mark: None,
        })
        .expect("restored");
    harness.queue.resume(restored.id).expect("resume");
    restored.id
}

/// Waits until the job `id` pauses again, and says why.
async fn refused(harness: &Harness, id: JobId) -> String {
    let queue = harness.queue.clone();
    wait_until("the job pauses again with a failure", || {
        queue
            .job(id)
            .is_ok_and(|job| job.state == JobState::Paused && !job.failures.is_empty())
    })
    .await;
    let waiting = harness.queue.job(id).expect("known");
    waiting.failures[0].code.clone()
}

#[tokio::test]
async fn a_job_does_not_go_on_on_another_server() {
    let (harness, _one, _data) = start().await;
    let two = Flaky::new(MemoryFs::new());
    opens(&harness, &[(&two, "two")]);
    let job = harness.run(upload()).await;
    assert_eq!(job.state, JobState::Failed);
    let codes: Vec<&str> = job
        .failures
        .iter()
        .map(|failure| failure.code.as_str())
        .collect();
    assert_eq!(codes, ["server_moved"]);
    assert_eq!(two.link().written, 0, "nothing reached the other server");
    assert!(!exists(&two.fs, "/up").await);
}

#[tokio::test]
async fn a_job_goes_on_on_the_server_it_began_on() {
    let (harness, one, data) = start().await;
    opens(&harness, &[(&one, "one")]);
    let job = harness.run(upload()).await;
    assert_eq!(job.state, JobState::Completed, "{:?}", job.failures);
    assert_eq!(read(&one.fs, "/up/big.bin").await, data);
}

#[tokio::test]
async fn a_kept_job_waits_until_its_connection_leads_to_its_server_again() {
    let (harness, one, data) = start().await;
    one.link().write_breaks = 0;
    one.link().break_writes_after = None;
    harness.queue.unregister(&SERVER);
    let two = Flaky::new(MemoryFs::new());
    harness.queue.register(
        SERVER,
        Backend::new(Arc::new(two.clone())).on_server(Some("two".to_owned())),
    );
    let id = resumed(&harness, Some("one"));
    assert_eq!(refused(&harness, id).await, "server_moved");
    assert_eq!(two.link().written, 0);

    harness.queue.register(
        SERVER,
        Backend::new(Arc::new(one.clone())).on_server(Some("one".to_owned())),
    );
    harness.queue.resume(id).expect("resume again");
    let job = harness.finish(id).await;
    assert_eq!(job.state, JobState::Completed, "{:?}", job.failures);
    assert_eq!(read(&one.fs, "/up/big.bin").await, data);
}

/// Nothing is open after a restart: the queue opens the backend itself and compares its server.
#[tokio::test]
async fn a_kept_job_compares_the_server_it_opens() {
    let (harness, _one, _data) = start().await;
    harness.queue.unregister(&SERVER);
    let two = Flaky::new(MemoryFs::new());
    opens(&harness, &[(&two, "two")]);
    let id = resumed(&harness, Some("one"));
    assert_eq!(refused(&harness, id).await, "server_moved");
    assert_eq!(two.link().written, 0, "nothing reached the other server");
}

/// A job that named no server - loaded from a list, kept by an older version - stays on the one
/// it was given when its turn came.
#[tokio::test]
async fn a_resumed_job_does_not_go_on_on_another_server_after_a_lost_connection() {
    let (harness, one, _data) = start().await;
    harness.queue.unregister(&SERVER);
    let two = Flaky::new(MemoryFs::new());
    opens(&harness, &[(&one, "one"), (&two, "two")]);
    let id = resumed(&harness, None);
    let job = harness.finish(id).await;
    assert_eq!(job.state, JobState::Failed);
    assert_eq!(job.failures[0].code, "server_moved");
    assert_eq!(two.link().written, 0, "nothing reached the other server");
}

/// Opens nothing: the way to the server refuses, and counts how often it was tried.
struct Refusing(std::sync::atomic::AtomicUsize);

#[async_trait]
impl Reconnect for Refusing {
    async fn reconnect(&self, _backend: &BackendId) -> Result<Arc<dyn Vfs>, OpsError> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Err(OpsError::from(rc_vfs::VfsError::Io {
            path: "/".into(),
            source: std::io::Error::new(std::io::ErrorKind::PermissionDenied, "proxy_refused"),
        }))
    }
}

#[tokio::test]
async fn a_way_that_refuses_pauses_the_job_without_further_tries() {
    let (harness, one, _data) = start().await;
    // The old link stays broken.
    one.link().write_breaks = u32::MAX;
    one.link().break_writes_after = Some(0);
    let refusing = Arc::new(Refusing(std::sync::atomic::AtomicUsize::new(0)));
    harness
        .queue
        .set_reconnect(Arc::clone(&refusing) as Arc<dyn Reconnect>);
    let id = harness.queue.submit(upload()).expect("accepted").id;
    refused(&harness, id).await;
    assert_eq!(
        refusing.0.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "three tries were allowed"
    );
    harness.queue.cancel(id).expect("cancel");
}
