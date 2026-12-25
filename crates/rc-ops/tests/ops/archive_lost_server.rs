//! A copy out of an archive on a server to another server, whose archive's server is lost on the
//! way (RC-130-79): the job waits for it, has the archive opened again on the new connection and
//! writes the file anew - never on in an archive on another server.

use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use rc_ops::{
    Backend, JobKind, JobOptions, JobSnapshot, JobSpec, JobState, OpsError, Reconnect, RetryPolicy,
};
use rc_vfs::{
    ArchiveFormat, ArchiveFs, ArchiveSettings, BackendId, Compression, MemoryFs, Vfs, VfsPath,
};

use crate::support::{Harness, exists, flaky::Flaky, read, write};

const SOURCE: BackendId = BackendId::sftp(1);
const TARGET: BackendId = BackendId::sftp(2);
const FORMAT: ArchiveFormat = ArchiveFormat::Tar {
    compression: Some(Compression::Gzip),
};
const FILE: &str = "/tree.tar.gz";

/// Opens the archive again on `server`, called `name`, and notes what it was asked for.
struct Opener {
    server: Flaky,
    name: &'static str,
    asked: Mutex<Vec<BackendId>>,
}

#[async_trait]
impl Reconnect for Opener {
    async fn reconnect(&self, backend: &BackendId) -> Result<Arc<dyn Vfs>, OpsError> {
        self.asked.lock().expect("asked").push(backend.clone());
        if matches!(backend, BackendId::Archive { .. }) {
            return Ok(Arc::new(archive_on(&self.server)));
        }
        Err(OpsError::BackendUnavailable)
    }

    fn server(&self, backend: &BackendId) -> Option<String> {
        matches!(backend, BackendId::Archive { .. }).then(|| self.name.to_owned())
    }
}

fn archive_on(server: &Flaky) -> ArchiveFs {
    ArchiveFs::new(
        Arc::new(server.clone()),
        FILE,
        FORMAT,
        ArchiveSettings::default(),
    )
}

/// A server in memory with the archive on it.
async fn server() -> Flaky {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../rc-vfs/tests/fixtures/archives")
        .join("tree.tar.gz");
    let bytes = std::fs::read(fixture).expect("the fixture");
    let server = Flaky::new(MemoryFs::new());
    write(&server.fs, FILE, &bytes).await;
    server
}

/// Copies `/hello.txt` out of the archive on the server `one`, whose connection is lost for good
/// once the archive is listed; it opens again as the server `name`. The job, the target and what
/// was asked for.
async fn copied(name: &'static str) -> (JobSnapshot, MemoryFs, Vec<BackendId>) {
    let harness = Harness::start();
    harness.queue.set_retry(RetryPolicy {
        attempts: 3,
        delay: Duration::from_millis(5),
    });
    let target = harness.memory_as(TARGET);
    let one = server().await;
    let archive = archive_on(&one);
    archive.list(Path::new("/")).await.expect("listed");
    {
        let mut link = one.link();
        link.break_reads_after = Some(0);
        link.read_breaks = u32::MAX;
    }
    let outer = VfsPath {
        backend: SOURCE,
        path: FILE.into(),
    };
    let source = VfsPath::archive(outer, FORMAT, "/hello.txt");
    harness.queue.register(
        source.backend.clone(),
        Backend::new(Arc::new(archive)).on_server(Some("one".to_owned())),
    );
    let opener = Arc::new(Opener {
        server: server().await,
        name,
        asked: Mutex::default(),
    });
    harness
        .queue
        .set_reconnect(Arc::clone(&opener) as Arc<dyn Reconnect>);
    let job = harness
        .run(JobSpec {
            kind: JobKind::Copy {
                sources: vec![source],
                target: VfsPath {
                    backend: TARGET,
                    path: "/up".into(),
                },
            },
            options: JobOptions::default(),
        })
        .await;
    let asked = opener.asked.lock().expect("asked").clone();
    (job, target, asked)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_copy_out_of_an_archive_goes_on_once_its_server_is_back() {
    let (job, target, asked) = copied("one").await;
    assert_eq!(job.state, JobState::Completed, "{:?}", job.failures);
    assert_eq!(read(&target, "/up/hello.txt").await, b"hello archive\n");
    assert!(
        asked
            .iter()
            .any(|id| matches!(id, BackendId::Archive { .. })),
        "{asked:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_copy_out_of_an_archive_does_not_go_on_on_another_server() {
    let (job, target, _asked) = copied("two").await;
    assert_eq!(job.state, JobState::Failed);
    assert_eq!(job.failures[0].code, "server_moved");
    assert!(!exists(&target, "/up/hello.txt").await);
}
