//! The speed limit of the transfers with servers (RC-130-83) on tokio's paused clock: its pace for
//! one job and for several, a change while they run, pause and cancel while they wait, the longest
//! silence on a connection, and what lies in memory meanwhile. Which jobs it counts is
//! `speed_limit_ways.rs`.

use std::{
    io,
    path::Path,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::Duration,
};

use async_trait::async_trait;
use rc_ops::{
    Backend, JobId, JobKind, JobOptions, JobSnapshot, JobSpec, JobState, MIN_SPEED_LIMIT, OpsError,
    Queue, Reconnect, RetryPolicy,
};
use rc_vfs::{BackendId, MemoryFs, Vfs, VfsPath, WriteMode, WriteStream};
use tokio::{io::AsyncWrite, time::Instant};

use crate::support::{Harness, flaky::Flaky, mem, payload, read, write};

const KIB: u64 = 1024;
const SIZE: usize = 1024 * 1024;

fn at(backend: &BackendId, path: &str) -> VfsPath {
    VfsPath {
        backend: backend.clone(),
        path: path.into(),
    }
}

fn copy(source: VfsPath, target: VfsPath) -> JobSpec {
    JobSpec {
        kind: JobKind::Copy {
            sources: vec![source],
            target,
        },
        options: JobOptions::default(),
    }
}

/// The end of a job, however long the paused clock says it took.
async fn ended(queue: &Queue, id: JobId) -> JobSnapshot {
    let done = queue.wait(id).await.expect("the job is known");
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    done
}

fn near(took: Duration, seconds: f64) {
    let took = took.as_secs_f64();
    assert!(
        (seconds * 0.93..=seconds * 1.05).contains(&took),
        "{took} s, not about {seconds} s"
    );
}

/// A harness whose `Memory(1)` holds `/up/<n>.bin` of [`SIZE`] bytes for each of `files`.
async fn start(files: usize) -> (Harness, MemoryFs) {
    let harness = Harness::start();
    let here = harness.memory(1);
    for n in 0..files {
        let data = payload(SIZE, n as u8);
        write(&here, &format!("/up/{n}.bin"), &data).await;
    }
    (harness, here)
}

#[tokio::test(start_paused = true)]
async fn one_job_keeps_the_limit() {
    let (harness, _here) = start(1).await;
    let server = harness.memory_as(BackendId::sftp(1));
    harness.queue.set_speed_limit(128 * KIB);
    assert_eq!(harness.queue.speed_limit(), 128 * KIB);
    let started = Instant::now();
    let spec = copy(mem(1, "/up/0.bin"), at(&BackendId::sftp(1), "/in"));
    let job = harness.queue.submit(spec).expect("accepted");
    ended(&harness.queue, job.id).await;
    near(started.elapsed(), 8.0);
    assert!(read(&server, "/in/0.bin").await == payload(SIZE, 0));
}

/// One limit for all servers together, and each job gets its share: four that begin together end
/// together.
#[tokio::test(start_paused = true)]
async fn several_jobs_share_the_limit_and_none_starves() {
    let (harness, _here) = start(4).await;
    harness.queue.set_speed_limit(256 * KIB);
    let started = Instant::now();
    let mut jobs = Vec::new();
    for n in 0..4 {
        let server = BackendId::sftp(10 + n);
        harness.memory_as(server.clone());
        let spec = copy(mem(1, &format!("/up/{n}.bin")), at(&server, "/in"));
        let id = harness.queue.submit(spec).expect("accepted").id;
        let queue = harness.queue.clone();
        jobs.push(tokio::spawn(async move {
            ended(&queue, id).await;
            Instant::now()
        }));
    }
    let mut first = None;
    for job in jobs {
        let end = job.await.expect("ends");
        first = Some(first.map_or(end, |first: Instant| first.min(end)));
    }
    near(started.elapsed(), 16.0);
    let first = first.expect("four jobs") - started;
    assert!(
        first > Duration::from_secs(14),
        "the first ended at {first:?}"
    );
}

/// Slower, faster and off, each while the transfer runs, hold at once.
#[tokio::test(start_paused = true)]
async fn a_change_holds_for_the_running_transfer_at_once() {
    // The first limit, how long it holds, the second one, and how long all of it takes.
    let changes = [
        (512 * KIB, 1, 64 * KIB, 9.0),
        (64 * KIB, 4, 768 * KIB, 5.0),
        (64 * KIB, 4, 0, 4.0),
        (0, 0, 128 * KIB, 8.0),
    ];
    for (first, held, second, seconds) in changes {
        let (harness, _here) = start(1).await;
        harness.memory_as(BackendId::sftp(1));
        harness.queue.set_speed_limit(first);
        let started = Instant::now();
        let spec = copy(mem(1, "/up/0.bin"), at(&BackendId::sftp(1), "/in"));
        let job = harness.queue.submit(spec).expect("accepted");
        if held > 0 {
            tokio::time::sleep(Duration::from_secs(held)).await;
        }
        harness.queue.set_speed_limit(second);
        ended(&harness.queue, job.id).await;
        near(started.elapsed(), seconds);
    }
}

/// A copy between two places on this machine goes at its own pace, also while a server's transfer
/// waits.
#[tokio::test(start_paused = true)]
async fn a_copy_on_this_machine_is_never_slowed() {
    let (harness, _here) = start(2).await;
    let there = harness.memory(2);
    harness.memory_as(BackendId::sftp(1));
    harness.queue.set_speed_limit(MIN_SPEED_LIMIT);
    let slow = copy(mem(1, "/up/0.bin"), at(&BackendId::sftp(1), "/in"));
    let slow = harness.queue.submit(slow).expect("accepted").id;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let started = Instant::now();
    let quick = copy(mem(1, "/up/1.bin"), mem(2, "/copy"));
    let quick = harness.queue.submit(quick).expect("accepted").id;
    ended(&harness.queue, quick).await;
    assert!(started.elapsed() < Duration::from_millis(50));
    assert!(read(&there, "/copy/1.bin").await == payload(SIZE, 1));
    let slow = harness.queue.job(slow).expect("known");
    assert_eq!(slow.state, JobState::Running);
}

/// A paused job moves nothing, its share goes to the other one, and a cancel does not wait for the
/// job's turn.
#[tokio::test(start_paused = true)]
async fn pause_and_cancel_act_while_a_job_waits_for_its_turn() {
    let (harness, _here) = start(2).await;
    let queue = &harness.queue;
    queue.set_speed_limit(MIN_SPEED_LIMIT);
    let mut ids = Vec::new();
    for n in 0..2 {
        let server = BackendId::sftp(1 + n);
        harness.memory_as(server.clone());
        let spec = copy(mem(1, &format!("/up/{n}.bin")), at(&server, "/in"));
        ids.push(queue.submit(spec).expect("accepted").id);
    }
    let done = |id: JobId| queue.job(id).expect("known").progress.bytes_done;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let shared = done(ids[1]);
    assert!((28 * KIB..=40 * KIB).contains(&shared), "{shared}");

    assert_eq!(queue.pause(ids[0]).expect("pauses").state, JobState::Paused);
    // The slice under way may still land.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let (still, other) = (done(ids[0]), done(ids[1]));
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(done(ids[0]), still, "paused");
    let alone = done(ids[1]) - other;
    assert!((310 * KIB..=330 * KIB).contains(&alone), "{alone}");

    queue.resume(ids[0]).expect("resumes");
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(done(ids[0]) > still, "it goes on");

    for id in ids {
        let started = Instant::now();
        queue.cancel(id).expect("cancels");
        let job = queue.wait(id).await.expect("known");
        assert_eq!(job.state, JobState::Cancelled);
        assert!(started.elapsed() < Duration::from_millis(50));
    }
}

/// The speed and the time left are those of the limit: the bytes are counted as they go, not a
/// whole buffer at a time.
#[tokio::test(start_paused = true)]
async fn the_progress_moves_with_every_slice() {
    let (harness, _here) = start(1).await;
    harness.memory_as(BackendId::sftp(1));
    harness.queue.set_transfer_limits(SIZE, 2, 4);
    harness.queue.set_speed_limit(MIN_SPEED_LIMIT);
    let spec = copy(mem(1, "/up/0.bin"), at(&BackendId::sftp(1), "/in"));
    let id = harness.queue.submit(spec).expect("accepted").id;
    let mut last = 0;
    for _ in 0..10 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let now = harness.queue.job(id).expect("known").progress.bytes_done;
        let moved = now - last;
        assert!((28 * KIB..=40 * KIB).contains(&moved), "{moved}");
        last = now;
    }
    harness.queue.cancel(id).expect("cancels");
}

/// Slow, the transfer holds the stream pair's four buffers and no more: what was read and not yet
/// written never grows.
#[tokio::test(start_paused = true)]
async fn no_more_is_read_ahead_than_without_a_limit() {
    let harness = Harness::start();
    let here = Flaky::new(MemoryFs::new());
    let server = Flaky::new(MemoryFs::new());
    write(&here.fs, "/up/0.bin", &payload(SIZE, 0)).await;
    for (id, fs) in [(BackendId::Memory(1), &here), (BackendId::sftp(1), &server)] {
        let backend = Backend::new(Arc::new(fs.clone()));
        harness.queue.register(id, backend);
    }
    harness.queue.set_speed_limit(MIN_SPEED_LIMIT);
    let spec = copy(mem(1, "/up/0.bin"), at(&BackendId::sftp(1), "/in"));
    let id = harness.queue.submit(spec).expect("accepted").id;
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(700)).await;
        let (read, written) = (here.link().read, server.link().written);
        assert!(read - written <= 4 * 4096, "{read} read, {written} written");
    }
    harness.queue.cancel(id).expect("cancels");
}

/// The hook of a server that is back at once.
struct Back(Flaky);

#[async_trait]
impl Reconnect for Back {
    async fn reconnect(&self, _backend: &BackendId) -> Result<Arc<dyn Vfs>, OpsError> {
        Ok(Arc::new(self.0.clone()))
    }
}

/// The connection opened again after a loss is under the limit too, in both directions.
#[tokio::test(start_paused = true)]
async fn the_limit_holds_after_a_reconnect() {
    for upload in [true, false] {
        let (harness, _here) = start(1).await;
        let server = Flaky::new(MemoryFs::new());
        write(&server.fs, "/srv/big.bin", &payload(SIZE, 5)).await;
        {
            let mut link = server.link();
            (link.break_writes_after, link.write_breaks) = (Some(256 * KIB), 1);
            (link.break_reads_after, link.read_breaks) = (Some(256 * KIB), 1);
        }
        let id = BackendId::sftp(1);
        let backend = Backend::new(Arc::new(server.clone()));
        harness.queue.register(id.clone(), backend);
        harness.queue.set_reconnect(Arc::new(Back(server.clone())));
        harness.queue.set_retry(RetryPolicy {
            attempts: 2,
            delay: Duration::from_millis(5),
        });
        harness.queue.set_speed_limit(128 * KIB);
        let spec = if upload {
            copy(mem(1, "/up/0.bin"), at(&id, "/in"))
        } else {
            copy(at(&id, "/srv/big.bin"), mem(1, "/down"))
        };
        let started = Instant::now();
        let job = harness.queue.submit(spec).expect("accepted");
        ended(&harness.queue, job.id).await;
        let took = started.elapsed();
        // What the look at the part reads again counts too, so it may take a little longer.
        assert!(took >= Duration::from_millis(7400), "{upload}: {took:?}");
        let breaks = {
            let link = server.link();
            (link.write_breaks, link.read_breaks)
        };
        assert_eq!(breaks, if upload { (0, 1) } else { (1, 0) });
    }
}

/// The longest any write stream of a server was left without a byte.
type Silence = Arc<Mutex<Duration>>;

/// A server that notes its [`Silence`].
struct Watched {
    fs: MemoryFs,
    silence: Silence,
}

struct WatchedWriter {
    inner: WriteStream,
    last: Instant,
    silence: Silence,
}

impl AsyncWrite for WatchedWriter {
    fn poll_write(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let mut silence = this.silence.lock().expect("silence");
        *silence = silence.max(this.last.elapsed());
        this.last = Instant::now();
        Pin::new(&mut this.inner).poll_write(context, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(context)
    }
}

#[async_trait]
impl rc_vfs::testing::Forward for Watched {
    fn inner(&self) -> &dyn Vfs {
        &self.fs
    }
    async fn open_write(&self, path: &Path, mode: WriteMode) -> rc_vfs::Result<WriteStream> {
        Ok(Box::new(WatchedWriter {
            inner: self.fs.open_write(path, mode).await?,
            last: Instant::now(),
            silence: Arc::clone(&self.silence),
        }))
    }
}

/// The smallest limit, a buffer as large as the file and as many jobs as the settings allow: every connection
/// still moves something about every second, far below any time limit of ours or a server's.
#[tokio::test(start_paused = true)]
async fn no_connection_is_silent_for_long_at_the_smallest_limit() {
    let (harness, _here) = start(16).await;
    harness.queue.set_transfer_limits(SIZE, 8, 16);
    harness.queue.set_speed_limit(1);
    assert_eq!(harness.queue.speed_limit(), MIN_SPEED_LIMIT);
    let silence = Silence::default();
    let mut ids = Vec::new();
    for n in 0..16 {
        let server = BackendId::sftp(100 + n);
        let watched = Watched {
            fs: MemoryFs::new(),
            silence: Arc::clone(&silence),
        };
        let backend = Backend::new(Arc::new(watched));
        harness.queue.register(server.clone(), backend);
        let spec = copy(mem(1, &format!("/up/{n}.bin")), at(&server, "/in"));
        ids.push(harness.queue.submit(spec).expect("accepted").id);
    }
    tokio::time::sleep(Duration::from_secs(30)).await;
    for id in ids {
        let job = harness.queue.job(id).expect("known");
        assert_eq!(job.state, JobState::Running);
        assert!(job.progress.bytes_done >= 50 * KIB, "{:?}", job.progress);
        harness.queue.cancel(id).expect("cancels");
    }
    let silence = *silence.lock().expect("silence");
    assert!(silence > Duration::ZERO);
    assert!(silence <= Duration::from_millis(1100), "{silence:?}");
}
