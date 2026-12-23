//! What a failed or interrupted copy leaves on a tree that tells versions apart, and how often it asks
//! (RC-130-13): another program's file is never removed for ours, and no copy is put together of two
//! versions.

use std::{path::Path, sync::atomic::Ordering, time::Duration};

use rc_ops::{
    ConflictChoice, ErrorPolicy, ExtractSettings, JobChange, JobKind, JobOptions, JobSpec,
    JobState, RetryPolicy,
};
use rc_vfs::{FILE_CHANGED, VfsPath};

use crate::support::{
    Harness, exists,
    jobs_on_tree::{
        codes, copying, in_place, in_tree, moving, overwrite_once, overwriting, serve, server_like,
        whole,
    },
    mem, payload, read, write,
};

const SIZE: usize = 64 * 1024;
/// Half of it, which is where a reading is disturbed, is more than the end of a part that is compared.
const BIG: usize = 512 * 1024;

/// Another program's file under the name of the one just written: the check of a move fails, by its
/// size or its contents, and neither the source nor that file goes.
#[tokio::test]
async fn a_file_put_over_the_new_one_before_its_check_stays() {
    for features in [whole(), in_place()] {
        for (theirs, verify) in [(b"theirs".to_vec(), false), (payload(SIZE, 9), true)] {
            let harness = Harness::start();
            let memory = harness.memory(1);
            let files = serve(&harness, features);
            write(&memory, "/new.bin", &payload(SIZE, 1)).await;
            // The checksum is read back before the size is looked at.
            let check = if verify { "read" } else { "landed" };
            files.meanwhile(check, "/new.bin", Some(theirs.clone()));
            let mut spec = moving(mem(1, "/new.bin"), in_tree("/"));
            spec.options.verify = verify;
            let done = harness.run(spec).await;
            assert_eq!(codes(&done), ["verify_failed"], "{done:?}");
            assert!(files.all_happened());
            assert_eq!(read(&files.fs, "/new.bin").await, theirs);
            assert!(exists(&memory, "/new.bin").await, "the source stays");
        }
    }
}

/// Cancelled, the target's refusal is only known as the file is closed: what is there is another
/// program's.
#[tokio::test]
async fn a_refusal_behind_a_cancel_keeps_the_other_file() {
    let harness = Harness::start();
    let memory = harness.memory(1);
    let files = serve(&harness, in_place());
    write(&memory, "/new.bin", &payload(SIZE, 1)).await;
    write(&files.fs, "/new.bin", b"old").await;
    files.meanwhile("write_version", "/new.bin", Some(b"theirs".to_vec()));
    harness.on_event(|queue, event| {
        if let JobChange::Progress { progress } = &event.change
            && progress.bytes_done > 0
            && progress.bytes_done < SIZE as u64
        {
            // Cancelled already, the second time.
            let _ = queue.cancel(event.job);
        }
    });
    let spec = overwriting(
        copying(mem(1, "/new.bin"), in_tree("/")),
        ConflictChoice::Overwrite,
    );
    let done = harness.run(spec).await;
    assert_eq!(done.state, JobState::Cancelled, "{done:?}");
    assert!(files.all_happened(), "the target was asked");
    assert_eq!(read(&files.fs, "/new.bin").await, b"theirs");
}

/// Within a tree nobody tells the size first, so the target keeps the file until it is closed. One
/// whose source changed is not handed over: the old target stays.
#[tokio::test]
async fn a_file_that_breaks_off_is_not_handed_over() {
    let harness = Harness::start();
    let files = serve(&harness, in_place());
    write(&files.fs, "/from/new.bin", &payload(SIZE, 1)).await;
    write(&files.fs, "/to/new.bin", b"old").await;
    files.meanwhile("half", "/from/new.bin", None);
    let spec = overwriting(
        copying(in_tree("/from/new.bin"), in_tree("/to")),
        ConflictChoice::Overwrite,
    );
    let done = harness.run(spec).await;
    assert_eq!(codes(&done), [FILE_CHANGED], "{done:?}");
    assert_eq!(files.called("write_version"), 0);
    assert_eq!(read(&files.fs, "/to/new.bin").await, b"old");
}

/// The part of a source that changed goes with the failure, so the next copy starts over and never
/// goes on from another version's head. The tail alone would not tell: the files differ at the start.
#[tokio::test]
async fn the_part_of_a_changed_source_is_not_continued() {
    let harness = Harness::start();
    let files = serve(&harness, server_like());
    let old = payload(BIG, 1);
    let mut new = old.clone();
    new[0] ^= 0xff;
    write(&files.fs, "/from/big.bin", &old).await;
    files.meanwhile("half", "/from/big.bin", None);
    let spec = || copying(in_tree("/from/big.bin"), in_tree("/to"));
    let done = harness.run(spec()).await;
    assert_eq!(codes(&done), [FILE_CHANGED], "{done:?}");
    assert!(!exists(&files.fs, "/to/big.bin.rcpart").await);

    write(&files.fs, "/from/big.bin", &new).await;
    let done = harness
        .run(overwriting(spec(), ConflictChoice::Resume))
        .await;
    assert!(done.failures.is_empty(), "{done:?}");
    assert!(read(&files.fs, "/to/big.bin").await == new);
}

/// The connection breaks in the middle and the file is another one once it is back: the copy starts
/// over, though size, time and the part's tail are the same.
#[tokio::test]
async fn a_file_replaced_while_the_connection_was_gone_is_copied_anew() {
    let folder = tempfile::tempdir().expect("temp dir");
    let harness = Harness::start();
    harness.local();
    harness.queue.set_retry(RetryPolicy {
        attempts: 3,
        delay: Duration::from_millis(5),
    });
    let files = serve(&harness, whole());
    let old = payload(BIG, 1);
    let mut new = old.clone();
    new[0] ^= 0xff;
    write(&files.fs, "/big.bin", &old).await;
    // The first question is the copy's own, before the connection breaks.
    files.meanwhile("lost", "/big.bin", None);
    files.meanwhile("version", "/big.bin", Some(new.clone()));
    let target = VfsPath::local(folder.path());
    let done = harness.run(moving(in_tree("/big.bin"), target)).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert!(done.failures.is_empty(), "{done:?}");
    assert!(files.all_happened());
    let copy = std::fs::read(folder.path().join("big.bin")).expect("the copy");
    assert!(copy == new, "no head of the first version");
    assert!(!exists(&files.fs, "/big.bin").await, "moved");
}

/// A plugin that lists a file and has no version of it because there were no such file.
#[tokio::test]
async fn a_tree_that_contradicts_itself_is_not_asked_for_ever() {
    let harness = Harness::start();
    let memory = harness.memory(1);
    let files = serve(&harness, whole());
    write(&memory, "/new.bin", b"new").await;
    write(&files.fs, "/new.bin", b"old").await;
    files.denies.store(true, Ordering::SeqCst);
    let spec = overwriting(
        copying(mem(1, "/new.bin"), in_tree("/")),
        ConflictChoice::Overwrite,
    );
    let done = harness.run(spec).await;
    assert_eq!(codes(&done), ["already_exists"], "{done:?}");
    assert_eq!(files.called("version"), 3);
    assert_eq!(read(&files.fs, "/new.bin").await, b"old");
}

#[tokio::test]
async fn a_skipped_target_is_not_asked_for_its_version() {
    let harness = Harness::start();
    let memory = harness.memory(1);
    let files = serve(&harness, whole());
    write(&memory, "/new.bin", b"new").await;
    write(&files.fs, "/new.bin", b"old").await;
    for (choice, asked) in [(ConflictChoice::Skip, 0), (ConflictChoice::Overwrite, 1)] {
        let spec = overwriting(copying(mem(1, "/new.bin"), in_tree("/")), choice);
        let done = harness.run(spec).await;
        assert!(done.failures.is_empty(), "{done:?}");
        assert_eq!(files.called("version"), asked, "{choice:?}");
    }
    assert_eq!(read(&files.fs, "/new.bin").await, b"new");
}

/// Replaced after the look that was decided about and before the version is asked for: its time or
/// size tells, and it is asked about.
#[tokio::test]
async fn a_target_replaced_before_its_version_is_known_is_asked_about() {
    let harness = Harness::start();
    let memory = harness.memory(1);
    let files = serve(&harness, whole());
    write(&memory, "/new.bin", b"new").await;
    write(&files.fs, "/new.bin", b"old").await;
    files.meanwhile("version", "/new.bin", Some(b"theirs".to_vec()));
    let asked = overwrite_once(&harness);
    let done = harness.run(copying(mem(1, "/new.bin"), in_tree("/"))).await;
    assert_eq!((*asked.lock().expect("asked"), done.skipped), (2, 1));
    assert_eq!(read(&files.fs, "/new.bin").await, b"theirs");
}

/// Unpacking meets a target that changes as a copy does: gone, its name is free; another file is
/// asked about.
#[tokio::test]
async fn unpacking_asks_again_when_the_target_changed() {
    let archive = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../rc-vfs/tests/fixtures/archives")
        .join("tree.zip");
    for (features, call) in [
        (whole(), "write_version"),
        (server_like(), "rename_version"),
    ] {
        for (theirs, questions) in [(None, 1), (Some(b"theirs".to_vec()), 2)] {
            let harness = Harness::start();
            harness.local();
            let files = serve(&harness, features);
            write(&files.fs, "/hello.txt", b"old").await;
            files.meanwhile(call, "/hello.txt", theirs.clone());
            let asked = overwrite_once(&harness);
            let done = harness
                .run(JobSpec {
                    kind: JobKind::Extract {
                        archives: vec![VfsPath::local(&archive)],
                        target: in_tree("/"),
                        settings: ExtractSettings {
                            mask: "hello.txt".to_owned(),
                            ..ExtractSettings::default()
                        },
                    },
                    options: JobOptions {
                        on_error: ErrorPolicy::Skip,
                        ..JobOptions::default()
                    },
                })
                .await;
            assert_eq!(codes(&done), Vec::<&str>::new(), "{call}: {done:?}");
            assert!(files.all_happened(), "{call}");
            assert_eq!(*asked.lock().expect("asked"), questions, "{call}");
            let there = read(&files.fs, "/hello.txt").await;
            match theirs {
                Some(theirs) => assert_eq!(there, theirs, "{call}"),
                None => assert!(there != b"old" && !there.is_empty(), "{call}"),
            }
        }
    }
}
