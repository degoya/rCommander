//! RC-130-87: a server's own copy whose connection is lost in the middle. It is waited for and
//! opened again as for any transfer, the copy starts over, and nothing of the first try is left.

use std::{
    fs,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use rc_ops::{
    Backend, JobKind, JobOptions, JobSnapshot, JobSpec, JobState, OpsError, Reconnect, RetryPolicy,
};
use rc_remote::{SshSession, sftp::SftpLimits};
use rc_vfs::{BackendId, Vfs, VfsPath};

use crate::support::{Harness, flaky::wait_until, payload, servers::Sftp};

const SFTP: BackendId = BackendId::sftp(1);
const SIZE: usize = 5 << 20;

/// Opens a new session each time; keeps them all.
struct Again {
    sftp: Arc<Sftp>,
    sessions: Mutex<Vec<SshSession>>,
}

#[async_trait]
impl Reconnect for Again {
    async fn reconnect(&self, _backend: &BackendId) -> Result<Arc<dyn Vfs>, OpsError> {
        let (vfs, session) = self.sftp.again().await;
        self.sessions.lock().expect("sessions").push(session);
        Ok(vfs)
    }
}

fn at(path: &str) -> VfsPath {
    VfsPath {
        backend: SFTP,
        path: path.into(),
    }
}

/// `/src/big.bin` on a server that copies its own files and can be opened again, `attempts` times.
async fn start(limits: SftpLimits, attempts: u32) -> (Harness, Arc<Sftp>) {
    let sftp = Arc::new(Sftp::copying(limits, |_| {}).await);
    fs::create_dir(sftp.on_disk("/src")).expect("folder");
    fs::create_dir(sftp.on_disk("/out")).expect("folder");
    fs::write(sftp.on_disk("/src/big.bin"), payload(SIZE, 6)).expect("source");
    let harness = Harness::start();
    harness.queue.register(SFTP, Backend::new(sftp.vfs.clone()));
    harness.queue.set_reconnect(Arc::new(Again {
        sftp: Arc::clone(&sftp),
        sessions: Mutex::default(),
    }));
    harness.queue.set_retry(RetryPolicy {
        attempts,
        delay: Duration::from_millis(5),
    });
    (harness, sftp)
}

fn copy() -> JobSpec {
    JobSpec {
        kind: JobKind::Copy {
            sources: vec![at("/src/big.bin")],
            target: at("/out"),
        },
        options: JobOptions::default(),
    }
}

fn names(sftp: &Sftp) -> Vec<String> {
    let listed = fs::read_dir(sftp.on_disk("/out")).expect("list");
    listed
        .map(|entry| {
            let name = entry.expect("entry").file_name();
            name.to_string_lossy().into_owned()
        })
        .collect()
}

fn arrived(done: &JobSnapshot, sftp: &Sftp) {
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert!(done.failures.is_empty(), "{:?}", done.failures);
    assert_eq!(done.progress.bytes_done, SIZE as u64, "counted once");
    assert_eq!(names(sftp), ["big.bin"], "nothing of the first try");
    let copied = fs::read(sftp.on_disk("/out/big.bin")).expect("the copy");
    assert!(copied == payload(SIZE, 6), "another file");
}

#[tokio::test]
async fn a_lost_connection_is_opened_again_and_the_server_copies_anew() {
    let (harness, sftp) = start(SftpLimits::default(), 2).await;
    sftp.faults.lose_copy_after(1);
    let done = harness.run(copy()).await;
    arrived(&done, &sftp);
    assert_eq!(sftp.faults.contents(), (0, 0), "by the server again");
}

#[tokio::test]
async fn without_retries_left_the_job_waits_and_a_cancel_leaves_nothing() {
    for goes_on in [true, false] {
        let (harness, sftp) = start(SftpLimits::default(), 0).await;
        sftp.faults.lose_copy_after(1);
        let id = harness.queue.submit(copy()).expect("accepted").id;
        wait_until("the job waits", || {
            let job = harness.queue.job(id).expect("known");
            job.state == JobState::Paused && job.resumable
        })
        .await;
        let waiting = harness.queue.job(id).expect("known");
        let code = waiting.failures[0].code.as_str();
        assert!(matches!(code, "connection_lost" | "io"), "{code}");
        if goes_on {
            harness.queue.resume(id).expect("resume");
            arrived(&harness.finish(id).await, &sftp);
        } else {
            // The first session is only said to be lost: the removal still gets through.
            harness.queue.cancel(id).expect("cancel");
            let done = harness.finish(id).await;
            assert_eq!(done.state, JobState::Cancelled);
            assert_eq!(names(&sftp), Vec::<String>::new());
        }
    }
}

/// A server that never answers the first piece in time copies nothing for this job: the file is
/// streamed over the connection opened again.
#[tokio::test]
async fn a_server_that_hangs_at_the_first_piece_is_not_asked_again() {
    let limits = SftpLimits {
        request_timeout: Duration::from_secs(1),
        ..SftpLimits::default()
    };
    let (harness, sftp) = start(limits, 2).await;
    sftp.faults.slow_copies(Duration::from_secs(4));
    let done = harness.run(copy()).await;
    arrived(&done, &sftp);
    assert_eq!(sftp.faults.pieces().len(), 1);
    assert_eq!(sftp.faults.contents().1, SIZE as u64, "streamed");
}
