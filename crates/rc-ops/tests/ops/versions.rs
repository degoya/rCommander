//! Files of a tree that tells versions apart (RC-130-13): a file replaced meanwhile by one of the
//! same size and time costs neither the old one nor the new one, whichever step it falls into.

use rc_ops::{ErrorPolicy, JobKind, JobOptions, JobSpec, JobState, PackSettings};
use rc_vfs::{FILE_CHANGED, VfsPath};

use crate::support::{
    Harness, exists,
    jobs_on_tree::{
        codes, copying, in_tree, moving, overwrite_once, serve, server_like, tree_id, whole,
    },
    mem, payload, read, write,
};

const SIZE: usize = 64 * 1024;

/// Acceptance: replaced in the middle of its copy by a file of the same size and time. Into
/// memory in place, onto a disk through a part.
#[tokio::test]
async fn a_file_replaced_while_it_is_moved_fails_and_stays() {
    let folder = tempfile::tempdir().expect("temp dir");
    for target in [mem(1, "/"), VfsPath::local(folder.path())] {
        let harness = Harness::start();
        harness.local();
        let memory = harness.memory(1);
        let files = serve(&harness, whole());
        write(&files.fs, "/big.bin", &payload(SIZE, 1)).await;
        files.meanwhile("half", "/big.bin", None);
        let done = harness.run(moving(in_tree("/big.bin"), target)).await;
        assert_eq!(codes(&done), [FILE_CHANGED], "{done:?}");
        assert!(exists(&files.fs, "/big.bin").await, "the original stays");
        assert!(!exists(&memory, "/big.bin").await);
        let left = std::fs::read_dir(folder.path()).expect("folder").count();
        assert_eq!(left, 0, "no copy put together of two files");
    }
}

/// Acceptance: replaced after the last read, before the removal. The copy is whole, and the new
/// file stays where it is.
#[tokio::test]
async fn a_file_replaced_before_its_removal_stays() {
    let folder = tempfile::tempdir().expect("temp dir");
    for target in [mem(1, "/"), VfsPath::local(folder.path())] {
        let harness = Harness::start();
        harness.local();
        harness.memory(1);
        let files = serve(&harness, whole());
        let (old, new) = (payload(SIZE, 1), payload(SIZE, 2));
        write(&files.fs, "/big.bin", &old).await;
        files.meanwhile("remove_version", "/big.bin", Some(new.clone()));
        let done = harness.run(moving(in_tree("/big.bin"), target)).await;
        assert_eq!(codes(&done), [FILE_CHANGED], "{done:?}");
        assert_eq!(read(&files.fs, "/big.bin").await, new);
        assert_eq!(files.called("remove"), 0, "never without its version");
    }
    let copy = std::fs::read(folder.path().join("big.bin")).expect("the copy");
    assert_eq!(copy, payload(SIZE, 1));
}

#[tokio::test]
async fn an_unchanged_file_is_moved_by_its_version() {
    let harness = Harness::start();
    let memory = harness.memory(1);
    let files = serve(&harness, whole());
    write(&files.fs, "/big.bin", &payload(SIZE, 1)).await;
    let done = harness.run(moving(in_tree("/big.bin"), mem(1, "/"))).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert!(done.failures.is_empty(), "{done:?}");
    assert_eq!(read(&memory, "/big.bin").await, payload(SIZE, 1));
    assert!(!exists(&files.fs, "/big.bin").await);
    assert_eq!((files.called("read"), files.called("remove")), (0, 0));
}

/// "Move to archive" removes what went into the archive, not what is there by then.
#[tokio::test]
async fn a_packed_file_replaced_before_its_removal_stays() {
    let folder = tempfile::tempdir().expect("temp dir");
    let harness = Harness::start();
    harness.local();
    let files = serve(&harness, whole());
    write(&files.fs, "/a.bin", &payload(SIZE, 1)).await;
    write(&files.fs, "/b.bin", &payload(SIZE, 1)).await;
    files.meanwhile("remove_version", "/a.bin", Some(payload(SIZE, 2)));
    let done = harness
        .run(JobSpec {
            kind: JobKind::Pack {
                sources: vec![in_tree("/a.bin"), in_tree("/b.bin")],
                target: VfsPath::local(folder.path().join("moved.zip")),
                settings: PackSettings {
                    delete_sources: true,
                    ..PackSettings::default()
                },
                there: Default::default(),
            },
            options: JobOptions {
                on_error: ErrorPolicy::Skip,
                ..JobOptions::default()
            },
        })
        .await;
    assert_eq!(codes(&done), [FILE_CHANGED], "{done:?}");
    assert_eq!(read(&files.fs, "/a.bin").await, payload(SIZE, 2));
    assert!(!exists(&files.fs, "/b.bin").await, "as it was packed");
}

/// The person agreed to replace the file they were shown. Another one there by the time the new
/// file takes the name is asked about: written whole, through a part, and renamed within the tree.
#[tokio::test]
async fn a_target_replaced_since_the_question_is_asked_about_again() {
    for (features, call, source) in [
        (whole(), "write_version", mem(1, "/new.bin")),
        (server_like(), "rename_version", mem(1, "/new.bin")),
        (whole(), "rename_version", in_tree("/from/new.bin")),
    ] {
        let harness = Harness::start();
        let memory = harness.memory(1);
        let files = serve(&harness, features);
        write(&memory, "/new.bin", &payload(SIZE, 1)).await;
        write(&files.fs, "/from/new.bin", &payload(SIZE, 1)).await;
        write(&files.fs, "/new.bin", &payload(SIZE, 2)).await;
        files.meanwhile(call, "/new.bin", Some(payload(SIZE, 3)));
        let asked = overwrite_once(&harness);
        let within = source.backend == tree_id();
        let spec = match within {
            true => moving(source, in_tree("/")),
            false => copying(source, in_tree("/")),
        };
        let done = harness.run(spec).await;
        assert_eq!(done.state, JobState::Completed, "{call}: {done:?}");
        assert!(done.failures.is_empty(), "{call}: {done:?}");
        assert_eq!((*asked.lock().expect("asked"), done.skipped), (2, 1));
        assert_eq!(read(&files.fs, "/new.bin").await, payload(SIZE, 3));
        assert!(exists(&files.fs, "/from/new.bin").await);
        assert!(!exists(&files.fs, "/new.bin.rcpart").await);
    }
}

/// A file that is gone by then is no conflict: the name is free.
#[tokio::test]
async fn a_target_gone_since_the_question_is_a_free_name() {
    for (features, call) in [
        (whole(), "write_version"),
        (server_like(), "rename_version"),
        (whole(), "version"),
    ] {
        let harness = Harness::start();
        let memory = harness.memory(1);
        let files = serve(&harness, features);
        write(&memory, "/new.bin", &payload(SIZE, 1)).await;
        write(&files.fs, "/new.bin", &payload(SIZE, 2)).await;
        files.meanwhile(call, "/new.bin", None);
        let asked = overwrite_once(&harness);
        let done = harness.run(copying(mem(1, "/new.bin"), in_tree("/"))).await;
        assert!(done.failures.is_empty(), "{call}: {done:?}");
        assert_eq!(*asked.lock().expect("asked"), 1, "{call}");
        assert!(files.all_happened(), "{call}: gone before the write ended");
        assert_eq!(files.called(call), 1, "written as that version first");
        assert_eq!(read(&files.fs, "/new.bin").await, payload(SIZE, 1));
    }
}
