//! A pack that may overwrite replaces the archive it was submitted for, however long it waited
//! (RC-130-28).

use std::{fs, path::Path};

use crate::{
    archive_update::{has_part, inside, small_zip, update},
    support::Harness,
};
use rc_ops::{DEFAULT_LIST, JobKind, JobOptions, JobSpec, JobState, PackSettings, PackTargets};
use rc_vfs::VfsPath;

const OVER: PackSettings = PackSettings {
    format: rc_ops::PackFormat::Zip,
    level: 6,
    solid: true,
    recurse: true,
    keep_paths: true,
    each_own_archive: false,
    delete_sources: false,
    store_links: false,
    overwrite: true,
};

fn pack(sources: Vec<VfsPath>, target: VfsPath, there: PackTargets) -> JobSpec {
    JobSpec {
        kind: JobKind::Pack {
            sources,
            target,
            settings: OVER,
            there,
        },
        options: JobOptions::default(),
    }
}

/// `name` in `dir`, holding `text`.
fn file(dir: &Path, name: &str, text: &str) -> VfsPath {
    let path = dir.join(name);
    fs::write(&path, text).expect("write");
    VfsPath::local(&path)
}

/// A pack that waits behind a job that moves a file into the archive it would replace: with the
/// state it was submitted for the archive stays; without one, as in a job read from elsewhere,
/// the archive there when it begins is replaced.
#[tokio::test]
async fn a_waiting_pack_replaces_only_the_archive_it_was_submitted_for() {
    for known in [true, false] {
        let dir = tempfile::tempdir().expect("tempdir");
        let archive = dir.path().join("a.zip");
        small_zip(&archive);
        let moved = file(dir.path(), "moved.txt", "the only copy");
        let source = file(dir.path(), "new.txt", "new");
        let harness = Harness::start();
        harness.local();
        harness.queue.pause_list(DEFAULT_LIST).expect("stopped");

        let mut moving = update(&archive, vec![moved.clone()], "", &[]);
        if let JobKind::ArchiveUpdate { settings, .. } = &mut moving.kind {
            settings.delete_sources = true;
        }
        let moving = harness.queue.submit(moving).expect("accepted").id;
        let target = VfsPath::local(&archive);
        let sources = vec![source];
        let there = if known {
            PackTargets::now(&sources, &target, &OVER, "zip").await
        } else {
            PackTargets::default()
        };
        let packing = harness.queue.submit(pack(sources, target, there));
        let packing = packing.expect("accepted").id;
        harness.queue.start_list(DEFAULT_LIST).expect("started");

        let done = harness.finish(moving).await;
        assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
        assert!(!moved.path.exists(), "moved");
        let done = harness.finish(packing).await;
        if known {
            assert_eq!(done.state, JobState::Failed);
            assert_eq!(done.failures[0].code, "archive_changed");
            assert_eq!(inside(&archive, "/moved.txt").await, b"the only copy");
        } else {
            assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
            assert_eq!(inside(&archive, "/new.txt").await, b"new");
        }
        assert!(!has_part(dir.path()));
    }
}

/// Each source into its own archive: every one of these archives is held to its own state.
#[tokio::test]
async fn each_own_archive_is_held_to_its_own_state() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sources = vec![
        file(dir.path(), "a.txt", "new a"),
        file(dir.path(), "b.txt", "new b"),
    ];
    let out = dir.path().join("out");
    fs::create_dir(&out).expect("a folder");
    let (first, second) = (out.join("a.txt.zip"), out.join("b.txt.zip"));
    small_zip(&first);
    let settings = PackSettings {
        each_own_archive: true,
        ..OVER
    };
    let target = VfsPath::local(&out);
    let there = PackTargets::now(&sources, &target, &settings, "zip").await;
    // Not there when the job was submitted.
    small_zip(&second);
    let harness = Harness::start();
    harness.local();
    let kind = JobKind::Pack {
        sources,
        target,
        settings,
        there,
    };
    let options = JobOptions::default();
    let done = harness.run(JobSpec { kind, options }).await;
    assert_eq!(done.state, JobState::Failed);
    assert_eq!(done.failures.len(), 1, "{:?}", done.failures);
    assert_eq!(done.failures[0].code, "archive_changed");
    assert_eq!(inside(&first, "/a.txt").await, b"new a");
    assert_eq!(inside(&second, "/a.txt").await, b"alpha");
}

/// The noted state is no part of a job's written form: read again, the job has none.
#[tokio::test]
async fn a_pack_read_again_names_no_state() {
    let dir = tempfile::tempdir().expect("tempdir");
    let archive = dir.path().join("a.zip");
    small_zip(&archive);
    let sources = vec![file(dir.path(), "a.txt", "a")];
    let target = VfsPath::local(&archive);
    let there = PackTargets::now(&sources, &target, &OVER, "zip").await;
    assert_ne!(there, PackTargets::default());
    let spec = pack(sources.clone(), target.clone(), there);
    let written = serde_json::to_string(&spec).expect("written");
    let read: JobSpec = serde_json::from_str(&written).expect("read");
    assert_eq!(read, pack(sources, target, PackTargets::default()));
}
