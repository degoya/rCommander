//! A permanent delete on an SFTP server removes a folder's files several at once (RC-120-27),
//! and ends as one at a time does: the same failures in the same order, the same counts, the
//! same folders left standing. Any other backend goes one at a time.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use crate::support::{Harness, exists, write};
use async_trait::async_trait;
use rc_ops::{
    Backend, DeleteMode, ErrorPolicy, JobKind, JobOptions, JobSnapshot, JobSpec, JobState,
};
use rc_vfs::{BackendId, MemoryFs, Vfs, VfsError, VfsPath};

/// A disk in memory whose removals take a moment, counting how many are under way at once; a
/// file whose name starts with `refused` is refused.
#[derive(Default)]
struct Slow {
    inner: MemoryFs,
    removing: AtomicUsize,
    most: AtomicUsize,
}

#[async_trait]
impl rc_vfs::testing::Forward for Slow {
    fn inner(&self) -> &dyn Vfs {
        &self.inner
    }

    async fn remove_file(&self, path: &Path) -> rc_vfs::Result<()> {
        let now = self.removing.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(now, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(5)).await;
        self.removing.fetch_sub(1, Ordering::SeqCst);
        let refused = path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("refused"));
        if refused {
            return Err(VfsError::PermissionDenied {
                path: path.to_path_buf(),
            });
        }
        self.inner.remove_file(path).await
    }
}

/// The tree: 31 files and a refused one in `a`, a refused one and 10 files in `b`, one on top.
fn tree() -> Vec<String> {
    let mut files: Vec<String> = (0..31)
        .map(|index| format!("/tree/a/f{index:02}"))
        .collect();
    files.push("/tree/a/refused-1".to_owned());
    files.push("/tree/b/refused-2".to_owned());
    files.extend((0..10).map(|index| format!("/tree/b/g{index}")));
    files.push("/tree/top.txt".to_owned());
    files
}

/// The tree on a [`Slow`] disk registered as `backend`, deleted permanently, failures skipped.
async fn delete_on(backend: BackendId) -> (JobSnapshot, Arc<Slow>) {
    let harness = Harness::start();
    let slow = Arc::new(Slow::default());
    for path in tree() {
        write(&slow.inner, &path, b"x").await;
    }
    let vfs = Arc::clone(&slow) as Arc<dyn Vfs>;
    harness.queue.register(backend.clone(), Backend::new(vfs));
    let done = harness
        .run(JobSpec {
            kind: JobKind::Delete {
                sources: vec![VfsPath {
                    backend,
                    path: PathBuf::from("/tree"),
                }],
                mode: DeleteMode::Permanent,
            },
            options: JobOptions {
                on_error: ErrorPolicy::Skip,
                ..JobOptions::default()
            },
        })
        .await;
    (done, slow)
}

fn failed(done: &JobSnapshot) -> Vec<(PathBuf, String)> {
    done.failures
        .iter()
        .map(|failure| (failure.path.path.clone(), failure.code.clone()))
        .collect()
}

#[tokio::test]
async fn a_server_deletes_several_files_at_once_and_ends_as_one_at_a_time() {
    let (serial, one) = delete_on(BackendId::Memory(1)).await;
    let (parallel, many) = delete_on(BackendId::Sftp { connection_id: 1 }).await;
    assert_eq!(serial.state, JobState::Completed, "{serial:?}");
    assert_eq!(parallel.state, JobState::Completed, "{parallel:?}");

    assert_eq!(one.most.load(Ordering::SeqCst), 1, "a disk one at a time");
    let most = many.most.load(Ordering::SeqCst);
    assert!(
        (2..=16).contains(&most),
        "several at once, 16 at most: {most}"
    );

    assert_eq!(
        failed(&parallel),
        failed(&serial),
        "the same failures in order"
    );
    assert_eq!(failed(&parallel).len(), 2);
    let total = tree().len() as u64;
    assert_eq!(serial.progress.files_done, total);
    assert_eq!(
        parallel.progress.files_done, total,
        "every file counted once"
    );
    for slow in [&one, &many] {
        assert!(exists(&slow.inner, "/tree/a/refused-1").await);
        assert!(exists(&slow.inner, "/tree/b/refused-2").await);
        assert!(!exists(&slow.inner, "/tree/a/f00").await);
        assert!(!exists(&slow.inner, "/tree/b/g9").await);
        assert!(!exists(&slow.inner, "/tree/top.txt").await);
    }
}
