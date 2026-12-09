//! A copy's part file and the name it takes at the end (RC-120-12, RC-120-13): a target whose
//! name leaves no room for `.rcpart` is still copied, and an FTP server's rename, which replaces
//! what it finds, never replaces a file that took the free name during the transfer.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::support::{Harness, mem, read, write};
use async_trait::async_trait;
use rc_ops::{Backend, ErrorPolicy, JobKind, JobOptions, JobSpec, JobState};
use rc_vfs::{BackendId, MemoryFs, Vfs, VfsPath, WriteMode, WriteStream};

const SERVER: BackendId = BackendId::Ftp { connection_id: 1 };

/// An FTP server on which another client writes `trap` while the part file is being written.
struct Busy {
    fs: MemoryFs,
    trap: PathBuf,
    sprung: AtomicBool,
}

#[async_trait]
impl rc_vfs::testing::Forward for Busy {
    fn inner(&self) -> &dyn Vfs {
        &self.fs
    }
    async fn open_write(&self, path: &Path, mode: WriteMode) -> rc_vfs::Result<WriteStream> {
        let stream = self.fs.open_write(path, mode).await?;
        if path.extension().is_some_and(|ext| ext == "rcpart")
            && !self.sprung.swap(true, Ordering::SeqCst)
        {
            write(&self.fs, &self.trap.to_string_lossy(), b"theirs").await;
        }
        Ok(stream)
    }
}

#[tokio::test]
async fn an_ftp_upload_does_not_replace_a_file_that_arrived_during_the_transfer() {
    let harness = Harness::start();
    let local = harness.memory(2);
    write(&local, "/home/a.bin", b"mine").await;
    let server = MemoryFs::new();
    server.mkdir(Path::new("/up"), false).await.expect("mkdir");
    harness.queue.register(
        SERVER,
        Backend::new(Arc::new(Busy {
            fs: server.clone(),
            trap: PathBuf::from("/up/a.bin"),
            sprung: AtomicBool::new(false),
        })),
    );
    let done = harness
        .run(JobSpec {
            kind: JobKind::Copy {
                sources: vec![mem(2, "/home/a.bin")],
                target: VfsPath {
                    backend: SERVER,
                    path: PathBuf::from("/up"),
                },
            },
            options: JobOptions {
                on_error: ErrorPolicy::Skip,
                ..JobOptions::default()
            },
        })
        .await;
    assert_eq!(done.failures.len(), 1, "{done:?}");
    assert_eq!(done.failures[0].code, "already_exists", "{done:?}");
    assert_eq!(read(&server, "/up/a.bin").await, b"theirs", "not replaced");
}

#[tokio::test]
async fn a_file_whose_name_leaves_no_room_for_the_part_suffix_is_copied() {
    let harness = Harness::start();
    harness.local();
    let dir = tempfile::tempdir().expect("tempdir");
    let name = format!("{}.bin", "n".repeat(250));
    let (from, into) = (dir.path().join("from"), dir.path().join("into"));
    std::fs::create_dir(&from).expect("mkdir");
    std::fs::create_dir(&into).expect("mkdir");
    std::fs::write(from.join(&name), b"long").expect("write");
    let done = harness
        .run(JobSpec {
            kind: JobKind::Copy {
                sources: vec![VfsPath {
                    backend: BackendId::Local,
                    path: from.join(&name),
                }],
                target: VfsPath {
                    backend: BackendId::Local,
                    path: into.clone(),
                },
            },
            options: JobOptions::default(),
        })
        .await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert!(done.failures.is_empty(), "{done:?}");
    assert_eq!(std::fs::read(into.join(&name)).expect("copied"), b"long");
    let left: Vec<_> = std::fs::read_dir(&into)
        .expect("list")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(left.len(), 1, "no part file left: {left:?}");
}
