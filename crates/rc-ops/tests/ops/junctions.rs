//! Windows' junctions in a permanent delete and a move (RC-120-87), and one folder of a share
//! under two names: a junction goes itself, what it leads to stays. The same for Unix' symbolic
//! links is `links.rs`'. These run on Windows only, on the public CI's runner.
#![cfg(windows)]

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::support::Harness;
use rc_ops::{
    Backend, ConflictChoice, DeleteMode, ErrorPolicy, JobKind, JobOptions, JobSnapshot, JobSpec,
    JobState,
};
use rc_vfs::{BackendId, LinkKind, LocalFs, Vfs, VfsPath};

/// The local disk once more under another id, so a move there copies instead of renaming.
const OTHER: BackendId = BackendId::Memory(7);

/// `root/outside/keep.txt`, and `root/tree` with `a.txt` and the junction `link` to `outside`.
async fn tree() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let root = tempfile::tempdir().expect("temp dir");
    let (outside, tree) = (root.path().join("outside"), root.path().join("tree"));
    fs::create_dir(&outside).expect("mkdir");
    fs::write(outside.join("keep.txt"), b"keep").expect("write");
    fs::create_dir(&tree).expect("mkdir");
    fs::write(tree.join("a.txt"), b"alpha").expect("write");
    let link = tree.join("link");
    LocalFs::new()
        .create_link(&link, &outside, LinkKind::Junction)
        .await
        .expect("junction");
    (root, outside, tree)
}

fn harness() -> Harness {
    let harness = Harness::start();
    harness.local();
    harness
        .queue
        .register(OTHER, Backend::new(Arc::new(LocalFs::new())));
    harness
}

async fn run(harness: &Harness, kind: JobKind) -> JobSnapshot {
    harness
        .run(JobSpec {
            kind,
            options: JobOptions {
                on_conflict: Some(ConflictChoice::Overwrite),
                on_error: ErrorPolicy::Skip,
                ..JobOptions::default()
            },
        })
        .await
}

fn went_well(done: &JobSnapshot) {
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert!(done.failures.is_empty(), "{done:?}");
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

fn gone(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err()
}

fn untouched(outside: &Path) {
    assert_eq!(fs::read(outside.join("keep.txt")).expect("kept"), b"keep");
}

#[tokio::test]
async fn a_permanent_delete_removes_the_junction_and_not_its_target() {
    let harness = harness();
    let (_root, outside, tree) = tree().await;
    let done = run(
        &harness,
        JobKind::Delete {
            sources: vec![VfsPath::local(&tree)],
            mode: DeleteMode::Permanent,
        },
    )
    .await;
    went_well(&done);
    assert!(gone(&tree), "the tree is gone");
    untouched(&outside);
}

/// Into a folder that has a `tree` of its own, so the junction is renamed on its own.
#[tokio::test]
async fn a_move_on_one_drive_renames_the_junction() {
    let harness = harness();
    let (root, outside, tree) = tree().await;
    let target = root.path().join("target");
    fs::create_dir_all(target.join("tree")).expect("mkdir");
    let done = run(
        &harness,
        JobKind::Move {
            sources: vec![VfsPath::local(&tree)],
            target: VfsPath::local(&target),
        },
    )
    .await;
    went_well(&done);
    assert!(gone(&tree), "moved");
    let moved = target.join("tree/link");
    assert!(is_link(&moved), "still a junction");
    assert_eq!(fs::read(moved.join("keep.txt")).expect("read"), b"keep");
    untouched(&outside);
}

#[tokio::test]
async fn a_move_to_another_drive_copies_the_contents_and_removes_only_the_junction() {
    let harness = harness();
    let (root, outside, tree) = tree().await;
    let target = root.path().join("target");
    fs::create_dir(&target).expect("mkdir");
    let done = run(
        &harness,
        JobKind::Move {
            sources: vec![VfsPath::local(&tree)],
            target: VfsPath {
                backend: OTHER,
                path: target.clone(),
            },
        },
    )
    .await;
    went_well(&done);
    assert!(gone(&tree), "moved");
    let copied = target.join("tree/link");
    assert!(!is_link(&copied), "a plain folder");
    assert_eq!(fs::read(copied.join("keep.txt")).expect("read"), b"keep");
    untouched(&outside);
}

/// `C:\dir` and `\\localhost\C$\dir` are one folder, as `Z:` and the UNC path of its share are:
/// a file moved from one to the other stays, and the job says that it did not move.
#[tokio::test]
async fn a_file_moved_between_a_drive_and_its_unc_path_stays() {
    let root = tempfile::tempdir().expect("temp dir");
    let path = root.path().join("a.txt");
    fs::write(&path, b"alpha").expect("write");
    let shown = root.path().to_string_lossy().into_owned();
    let Some((drive, rest)) = shown.split_once(":\\") else {
        eprintln!("skipped: {shown} is on no drive");
        return;
    };
    let unc = PathBuf::from(format!("\\\\localhost\\{drive}$\\{rest}"));
    if fs::metadata(&unc).is_err() {
        eprintln!("skipped: {} cannot be reached", unc.display());
        return;
    }
    let harness = harness();
    for (from, to) in [(root.path(), unc.as_path()), (unc.as_path(), root.path())] {
        let done = run(
            &harness,
            JobKind::Move {
                sources: vec![VfsPath::local(from.join("a.txt"))],
                target: VfsPath::local(to),
            },
        )
        .await;
        assert_eq!(done.failures.len(), 1, "{done:?}");
        assert_eq!(fs::read(&path).expect("still there"), b"alpha");
    }
}
