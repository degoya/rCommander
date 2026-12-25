//! A job whose code panics (RC-130-80): it ends as failed with `job_panicked`, whoever waits is
//! answered and the next job of its lane starts; nothing half written stays, no source of a move
//! goes, and only a panic counts as one.

use std::{
    io,
    path::Path,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll},
};

use async_trait::async_trait;
use rc_ops::{
    AT_ONCE, Arrival, Arrived, Backend, ConflictChoice, DEFAULT_LIST, ErrorPolicy, FileMark,
    JobChange, JobId, JobKind, JobOptions, JobServers, JobSnapshot, JobSpec, JobState, NewFiles,
    OpsError, Reconnect, SavedJob, TransferStore, per_item,
};
use rc_vfs::{BackendId, MemoryFs, ReadStream, Vfs, VfsPath};
use tokio::io::{AsyncRead, ReadBuf};

use crate::support::{Harness, exists, flaky::wait_until, mem, payload, read, write};

const SERVER: BackendId = BackendId::sftp(8);
const SIZE: usize = 64 * 1024;
/// More than the four buffers of 4 KiB: some of the file is written by then.
const DIES_AFTER: usize = 20 * 1024;

/// A backend whose code panics in the middle of reading a file named `bad.bin`.
struct Dying(MemoryFs);

struct DyingReader {
    inner: ReadStream,
    through: usize,
}

impl AsyncRead for DyingReader {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        assert!(self.through < DIES_AFTER, "the test backend panics");
        let before = buffer.filled().len();
        let polled = Pin::new(&mut self.inner).poll_read(context, buffer);
        self.through += buffer.filled().len() - before;
        polled
    }
}

#[async_trait]
impl rc_vfs::testing::Forward for Dying {
    fn inner(&self) -> &dyn Vfs {
        &self.0
    }
    async fn open_read(&self, path: &Path) -> rc_vfs::Result<ReadStream> {
        let inner = self.0.open_read(path).await?;
        if path.ends_with("bad.bin") {
            return Ok(Box::new(DyingReader { inner, through: 0 }));
        }
        Ok(inner)
    }
}

/// A store whose records all have the number 41.
#[derive(Default)]
struct Records {
    forgotten: Mutex<Vec<i64>>,
    dies: bool,
}

impl Records {
    fn forgotten(&self) -> Vec<i64> {
        self.forgotten.lock().expect("forgotten").clone()
    }
}

#[async_trait]
impl TransferStore for Records {
    async fn save(&self, _spec: &JobSpec) -> Option<i64> {
        assert!(!self.dies, "the test store panics");
        Some(41)
    }
    async fn mark(&self, _record: i64, _mark: &FileMark) {}
    async fn forget(&self, record: i64) {
        self.forgotten.lock().expect("forgotten").push(record);
    }
}

fn store(harness: &Harness, dies: bool) -> Arc<Records> {
    let store = Arc::new(Records {
        dies,
        ..Records::default()
    });
    harness
        .queue
        .set_store(Arc::clone(&store) as Arc<dyn TransferStore>);
    store
}

/// `a.bin`, `bad.bin` and `c.bin` in `/src` of a [`Dying`] backend registered as `id`.
async fn dying(harness: &Harness, id: BackendId) -> MemoryFs {
    let fs = MemoryFs::new();
    for name in ["a.bin", "bad.bin", "c.bin"] {
        write(&fs, &format!("/src/{name}"), &payload(SIZE, 5)).await;
    }
    harness
        .queue
        .register(id, Backend::new(Arc::new(Dying(fs.clone()))));
    fs
}

fn on_server(path: &str) -> VfsPath {
    VfsPath {
        backend: SERVER,
        path: path.into(),
    }
}

fn copy(names: &[&str], target: VfsPath, on_error: ErrorPolicy) -> JobSpec {
    JobSpec {
        kind: JobKind::Copy {
            sources: names
                .iter()
                .map(|name| mem(1, &format!("/src/{name}")))
                .collect(),
            target,
        },
        options: JobOptions {
            on_error,
            ..JobOptions::default()
        },
    }
}

fn assert_panicked(job: &JobSnapshot) {
    assert_eq!(job.state, JobState::Failed, "{:?}", job.failures);
    let codes: Vec<&str> = job.failures.iter().map(|each| each.code.as_str()).collect();
    assert_eq!(codes, ["job_panicked"]);
    assert_eq!(job.question, None);
}

#[tokio::test]
async fn a_move_that_panics_fails_keeps_its_source_and_the_old_target_and_frees_the_lane() {
    let harness = Harness::start();
    let store = store(&harness, false);
    let from = dying(&harness, BackendId::Memory(1)).await;
    let server = harness.memory_as(SERVER);
    harness.queue.set_transfer_limits(4096, 1, 1);
    write(&server, "/up/bad.bin", b"old").await;
    let options = JobOptions {
        on_conflict: Some(ConflictChoice::Overwrite),
        ..JobOptions::default()
    };
    let spec = JobSpec {
        kind: JobKind::Move {
            sources: vec![mem(1, "/src/bad.bin")],
            target: on_server("/up"),
        },
        options,
    };
    let first = harness.queue.submit(spec).expect("accepted").id;
    let next = copy(&["c.bin"], on_server("/up"), ErrorPolicy::Ask);
    let next = harness.queue.submit(next).expect("accepted").id;

    let job = harness.finish(first).await;
    assert_panicked(&job);
    assert_eq!(job.failures[0].path, mem(1, "/src/bad.bin"));
    assert_eq!(read(&from, "/src/bad.bin").await, payload(SIZE, 5));
    assert_eq!(read(&server, "/up/bad.bin").await, b"old");
    assert!(!exists(&server, "/up/bad.bin.rcpart").await, "no part");
    assert_eq!(
        harness.changes(first).last(),
        Some(&JobChange::Finished {
            state: JobState::Failed
        })
    );

    assert_eq!(harness.finish(next).await.state, JobState::Completed);
    assert_eq!(read(&server, "/up/c.bin").await, payload(SIZE, 5));
    // Both are over: a restart offers neither again.
    assert_eq!(store.forgotten(), [41, 41]);
}

async fn batch_states(on_error: ErrorPolicy, list: rc_ops::QueueListId) -> Vec<JobSnapshot> {
    let harness = Harness::start();
    dying(&harness, BackendId::Memory(1)).await;
    let to = harness.memory(2);
    let specs = per_item(copy(
        &["a.bin", "bad.bin", "c.bin"],
        mem(2, "/out"),
        on_error,
    ));
    let batch = harness.queue.submit_batch(specs, list).expect("accepted");
    let mut ended = Vec::new();
    for job in batch {
        ended.push(harness.finish(job.id).await);
    }
    assert_eq!(read(&to, "/out/a.bin").await, payload(SIZE, 5));
    // Written in place on this backend: the half file is gone, as after a cancel.
    assert!(!exists(&to, "/out/bad.bin").await);
    ended
}

#[tokio::test]
async fn a_batch_goes_on_after_a_member_that_panics() {
    for list in [DEFAULT_LIST, AT_ONCE] {
        let ended = batch_states(ErrorPolicy::Ask, list).await;
        assert_eq!(ended[0].state, JobState::Completed);
        assert_panicked(&ended[1]);
        assert_eq!(ended[2].state, JobState::Completed);
    }
}

#[tokio::test]
async fn a_batch_that_stops_at_errors_stops_at_a_panic_too() {
    let ended = batch_states(ErrorPolicy::Cancel, DEFAULT_LIST).await;
    assert_eq!(ended[0].state, JobState::Completed);
    assert_panicked(&ended[1]);
    assert_eq!(ended[2].state, JobState::Cancelled);
}

fn restore(harness: &Harness) -> JobId {
    let saved = SavedJob {
        record: 9,
        spec: copy(&["bad.bin"], on_server("/up"), ErrorPolicy::Ask),
        mark: None,
        servers: JobServers::default(),
    };
    let id = harness.queue.restore(saved).expect("restored").id;
    harness.queue.resume(id).expect("resumed");
    id
}

#[tokio::test]
async fn a_restored_job_that_panics_fails_and_is_not_restored_again() {
    let harness = Harness::start();
    let store = store(&harness, false);
    dying(&harness, BackendId::Memory(1)).await;
    let server = harness.memory_as(SERVER);
    let id = restore(&harness);
    assert_panicked(&harness.finish(id).await);
    assert!(!exists(&server, "/up/bad.bin").await);
    assert_eq!(store.forgotten(), [9]);
}

/// Opening a server panics.
struct DyingReconnect;

#[async_trait]
impl Reconnect for DyingReconnect {
    async fn reconnect(&self, _backend: &BackendId) -> Result<Arc<dyn Vfs>, OpsError> {
        panic!("the test hook panics")
    }
}

/// Nothing was done yet: the job fails, and its record stays for the next start.
#[tokio::test]
async fn a_restored_job_whose_server_panics_while_it_opens_fails_and_keeps_its_record() {
    let harness = Harness::start();
    let store = store(&harness, false);
    dying(&harness, BackendId::Memory(1)).await;
    harness.queue.set_reconnect(Arc::new(DyingReconnect));
    let id = restore(&harness);
    assert_panicked(&harness.finish(id).await);
    assert!(store.forgotten().is_empty());

    // Its place in the lane is free.
    let server = harness.memory_as(SERVER);
    harness.queue.set_transfer_limits(4096, 1, 1);
    let next = copy(&["c.bin"], on_server("/up"), ErrorPolicy::Ask);
    assert_eq!(harness.run(next).await.state, JobState::Completed);
    assert!(exists(&server, "/up/c.bin").await);
}

/// What a panic outside the job's own work leaves: the event sink's, and the store's, which costs
/// only the resume after a restart.
#[tokio::test]
async fn a_panic_of_the_event_sink_ends_the_job_and_one_of_the_store_does_not() {
    let harness = Harness::start();
    dying(&harness, BackendId::Memory(1)).await;
    harness.memory(2);
    harness.on_event(|_queue, event| {
        assert!(event.change != JobChange::Started, "the test sink panics");
    });
    let job = harness
        .run(copy(&["a.bin"], mem(2, "/out"), ErrorPolicy::Ask))
        .await;
    assert_panicked(&job);

    let harness = Harness::start();
    let _store = store(&harness, true);
    dying(&harness, BackendId::Memory(1)).await;
    harness.memory_as(SERVER);
    let job = harness
        .run(copy(&["a.bin"], on_server("/up"), ErrorPolicy::Ask))
        .await;
    assert_eq!(job.state, JobState::Completed, "{:?}", job.failures);
}

/// Counts how often files are handed over.
#[derive(Default)]
struct Counted(AtomicUsize);

#[async_trait]
impl NewFiles for Counted {
    async fn wanted(&self, _how: Arrival) -> bool {
        true
    }
    async fn arrived(&self, _arrived: Arrived) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// The files a download brought before the panic still go to their virus check (RC-130-66).
#[tokio::test]
async fn the_files_that_arrived_before_the_panic_are_handed_over() {
    let harness = Harness::start();
    harness.local();
    dying(&harness, SERVER).await;
    let hook = Arc::new(Counted::default());
    harness
        .queue
        .set_new_files(Arc::clone(&hook) as Arc<dyn NewFiles>);
    let folder = tempfile::tempdir().expect("folder");
    let spec = JobSpec {
        kind: JobKind::Copy {
            sources: vec![on_server("/src/a.bin"), on_server("/src/bad.bin")],
            target: VfsPath::local(folder.path()),
        },
        options: JobOptions::default(),
    };
    let job = harness.run(spec).await;
    assert_panicked(&job);
    assert!(folder.path().join("a.bin").exists());
    assert!(!folder.path().join("bad.bin").exists());
    wait_until("handed over", || hook.0.load(Ordering::SeqCst) == 1).await;
}

/// The runtime ends while a job is at work, as at quitting: that is no panic and no end.
#[test]
fn a_job_dropped_with_its_runtime_is_not_reported_as_a_panic() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let (harness, id) = runtime.block_on(async {
        let harness = Harness::start();
        let from = harness.memory(1);
        let to = harness.memory(2);
        write(&from, "/src/a.bin", b"new").await;
        write(&to, "/out/a.bin", b"old").await;
        let spec = copy(&["a.bin"], mem(2, "/out"), ErrorPolicy::Ask);
        let id = harness.queue.submit(spec).expect("accepted").id;
        let queue = harness.queue.clone();
        wait_until("it asks", || {
            queue.job(id).is_ok_and(|job| job.question.is_some())
        })
        .await;
        (harness, id)
    });
    drop(runtime);
    let job = harness.queue.job(id).expect("known");
    assert_eq!(job.state, JobState::Waiting);
    assert!(job.failures.is_empty());
    assert!(
        !harness
            .changes(id)
            .iter()
            .any(|change| matches!(change, JobChange::Finished { .. }))
    );
}
