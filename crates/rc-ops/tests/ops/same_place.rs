//! A move whose source and target are one file (RC-120-87): two backends, or two paths of one,
//! that lead to the same folder. The file stays, untouched, and the job says so - and a move
//! between two folders that only look alike replaces and removes as ever.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use crate::support::Harness;
use rc_ops::{
    Backend, ConflictChoice, ErrorPolicy, JobKind, JobOptions, JobServers, JobSnapshot, JobSpec,
    JobState, SavedJob,
};
use rc_vfs::{BackendId, LocalFs, VfsPath};

const HERE: BackendId = BackendId::Local;
const ONE: BackendId = BackendId::sftp(1);
const TWO: BackendId = BackendId::sftp(2);

/// This machine's disk under three ids: itself, and two servers that serve it.
fn harness() -> Harness {
    let harness = Harness::start();
    harness.local();
    for id in [ONE, TWO] {
        harness
            .queue
            .register(id, Backend::new(Arc::new(LocalFs::new())));
    }
    harness
}

fn on(backend: &BackendId, path: &Path) -> VfsPath {
    VfsPath {
        backend: backend.clone(),
        path: path.to_path_buf(),
    }
}

fn overwriting(kind: JobKind) -> JobSpec {
    JobSpec {
        kind,
        options: JobOptions {
            on_conflict: Some(ConflictChoice::Overwrite),
            on_error: ErrorPolicy::Skip,
            ..JobOptions::default()
        },
    }
}

fn moving(source: VfsPath, target: VfsPath) -> JobSpec {
    overwriting(JobKind::Move {
        sources: vec![source],
        target,
    })
}

/// A file of `text` at `path`, all of them modified at the same time.
fn file(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a folder")).expect("mkdir");
    fs::write(path, text).expect("write");
    fs::File::options()
        .write(true)
        .open(path)
        .and_then(|file| {
            file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000))
        })
        .expect("mtime");
}

fn text(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("listable")
        .map(|entry| {
            let name = entry.expect("entry").file_name();
            name.to_string_lossy().into_owned()
        })
        .collect();
    names.sort();
    names
}

/// The job ended with the one failure that source and target are the same.
fn refused(done: &JobSnapshot) {
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    let codes: Vec<&str> = done.failures.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(codes, ["same_location"], "{done:?}");
}

fn went_well(done: &JobSnapshot) {
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert!(done.failures.is_empty(), "{done:?}");
}

#[tokio::test]
async fn a_file_moved_onto_itself_over_a_second_backend_stays() {
    for (from, to) in [(HERE, ONE), (ONE, HERE), (ONE, TWO)] {
        let harness = harness();
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("a.txt");
        file(&path, "alpha");
        #[cfg(unix)]
        let before = std::os::unix::fs::MetadataExt::ino(&fs::metadata(&path).expect("there"));
        let done = harness
            .run(moving(on(&from, &path), on(&to, dir.path())))
            .await;
        refused(&done);
        assert_eq!(text(&path), "alpha");
        assert_eq!(names(dir.path()), ["a.txt"], "nothing left beside it");
        #[cfg(unix)]
        assert_eq!(
            std::os::unix::fs::MetadataExt::ino(&fs::metadata(&path).expect("there")),
            before,
            "refused before anything was replaced"
        );
    }
}

/// The folder is refused as one: merged into itself, its empty folders would go as emptied
/// sources.
#[tokio::test]
async fn a_folder_moved_onto_itself_over_a_second_backend_stays() {
    let harness = harness();
    let dir = tempfile::tempdir().expect("temp dir");
    let tree = dir.path().join("tree");
    file(&tree.join("a.txt"), "alpha");
    file(&tree.join("sub/b.txt"), "bravo");
    fs::create_dir(tree.join("empty")).expect("mkdir");
    let done = harness
        .run(moving(on(&HERE, &tree), on(&ONE, dir.path())))
        .await;
    refused(&done);
    assert_eq!(names(&tree), ["a.txt", "empty", "sub"]);
    assert_eq!(text(&tree.join("a.txt")), "alpha");
    assert_eq!(text(&tree.join("sub/b.txt")), "bravo");
}

/// Two files of one size and one time are still two files.
#[tokio::test]
async fn a_move_over_a_file_that_looks_alike_replaces_it() {
    for (from, to) in [(HERE, ONE), (ONE, HERE), (ONE, TWO)] {
        let harness = harness();
        let dir = tempfile::tempdir().expect("temp dir");
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        file(&src.join("a.txt"), "one");
        file(&dst.join("a.txt"), "two");
        file(&src.join("tree/b.txt"), "one");
        file(&dst.join("tree/b.txt"), "two");
        let done = harness
            .run(overwriting(JobKind::Move {
                sources: vec![on(&from, &src.join("a.txt")), on(&from, &src.join("tree"))],
                target: on(&to, &dst),
            }))
            .await;
        went_well(&done);
        assert_eq!(text(&dst.join("a.txt")), "one");
        assert_eq!(text(&dst.join("tree/b.txt")), "one");
        assert!(names(&src).is_empty(), "the sources went");
        assert_eq!(names(&dst), ["a.txt", "tree"], "nothing left beside them");
        assert_eq!(names(&dst.join("tree")), ["b.txt"]);
    }
}

/// F5 onto itself lost nothing before and is not asked about.
#[tokio::test]
async fn a_file_copied_onto_itself_over_a_second_backend_stays() {
    let harness = harness();
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("a.txt");
    file(&path, "alpha");
    let done = harness
        .run(overwriting(JobKind::Copy {
            sources: vec![on(&HERE, &path)],
            target: on(&ONE, dir.path()),
        }))
        .await;
    went_well(&done);
    assert_eq!(text(&path), "alpha");
    assert_eq!(names(dir.path()), ["a.txt"]);
}

/// A move restored after a restart finds the file "complete at its target": it is the source.
#[tokio::test]
async fn a_restored_move_onto_itself_keeps_the_file() {
    let harness = harness();
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("a.txt");
    file(&path, "alpha");
    let restored = harness
        .queue
        .restore(SavedJob {
            servers: JobServers::default(),
            record: 1,
            spec: moving(on(&HERE, &path), on(&ONE, dir.path())),
            mark: None,
        })
        .expect("restored");
    harness.queue.resume(restored.id).expect("resume");
    refused(&harness.finish(restored.id).await);
    assert_eq!(text(&path), "alpha");
}

/// One connection as its login and as root is one server: refused before the job runs.
#[tokio::test]
async fn the_login_and_root_of_one_connection_are_one_place() {
    let harness = harness();
    let root = BackendId::Sftp {
        connection_id: 1,
        root: true,
    };
    harness
        .queue
        .register(root.clone(), Backend::new(Arc::new(LocalFs::new())));
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("a.txt");
    file(&path, "alpha");
    let error = harness
        .queue
        .submit(moving(on(&ONE, &path), on(&root, dir.path())))
        .expect_err("refused");
    assert_eq!(error.code(), "same_location");
    let below: PathBuf = dir.path().join("sub");
    let error = harness
        .queue
        .submit(moving(on(&root, dir.path()), on(&ONE, &below)))
        .expect_err("refused");
    assert_eq!(error.code(), "target_inside_source");
}

/// Two paths of one backend, over a linked folder.
#[cfg(unix)]
mod linked {
    use std::os::unix::fs::symlink;

    use async_trait::async_trait;
    use rc_vfs::{Vfs, VfsError};

    use super::*;

    /// `dir/a.txt`, `dir/tree/empty/`, and `link` leading to `dir`.
    fn linked() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let root = tempfile::tempdir().expect("temp dir");
        let (dir, link) = (root.path().join("dir"), root.path().join("link"));
        file(&dir.join("a.txt"), "alpha");
        fs::create_dir_all(dir.join("tree/empty")).expect("mkdir");
        symlink(&dir, &link).expect("link");
        (root, dir, link)
    }

    fn untouched(dir: &Path) {
        assert_eq!(names(dir), ["a.txt", "tree"]);
        assert_eq!(text(&dir.join("a.txt")), "alpha");
        assert_eq!(names(&dir.join("tree")), ["empty"]);
    }

    /// A rename onto itself succeeds and does nothing: said, not counted as moved.
    #[tokio::test]
    async fn a_move_on_one_disk_through_a_link_is_refused() {
        let harness = harness();
        let (_root, dir, link) = linked();
        for name in ["a.txt", "tree"] {
            let done = harness
                .run(moving(on(&HERE, &dir.join(name)), on(&HERE, &link)))
                .await;
            refused(&done);
            untouched(&dir);
        }
    }

    /// The local disk whose rename between two paths of folders says "another device", as over a
    /// bind mount, or a network drive and its UNC path.
    struct Mounted(LocalFs);

    #[async_trait]
    impl rc_vfs::testing::Forward for Mounted {
        fn inner(&self) -> &dyn Vfs {
            &self.0
        }
        async fn rename(&self, from: &Path, to: &Path) -> rc_vfs::Result<()> {
            if from.parent() != to.parent() {
                return Err(VfsError::Io {
                    path: from.to_path_buf(),
                    source: std::io::ErrorKind::CrossesDevices.into(),
                });
            }
            self.0.rename(from, to).await
        }
    }

    #[tokio::test]
    async fn a_move_over_a_second_mount_of_the_folder_is_refused() {
        let harness = harness();
        harness
            .queue
            .register(HERE, Backend::new(Arc::new(Mounted(LocalFs::new()))));
        let (_root, dir, link) = linked();
        for name in ["a.txt", "tree"] {
            let done = harness
                .run(moving(on(&HERE, &dir.join(name)), on(&HERE, &link)))
                .await;
            refused(&done);
            untouched(&dir);
        }
    }

    /// A link moved onto itself, copied as the folder it leads to: the link stays.
    #[tokio::test]
    async fn a_link_to_a_folder_moved_onto_itself_stays() {
        let harness = harness();
        let (root, dir, link) = linked();
        let done = harness
            .run(moving(on(&HERE, &link), on(&ONE, root.path())))
            .await;
        refused(&done);
        assert_eq!(fs::read_link(&link).expect("still a link"), dir);
        untouched(&dir);
    }
}
