//! A file onto a drive that takes files whole, its connection lost on the way (RC-130-72): it is
//! tried again from its start, the job pauses when the tries are used up, and what the drive did
//! without saying so is neither repeated nor asked about - nor is another's file taken for it.

use std::{io, time::Duration};

use rc_ops::{
    Answer, Backend, ConflictChoice, ErrorPolicy, JobChange, JobId, JobKind, JobOptions,
    JobSnapshot, JobSpec, JobState, Question, RetryPolicy,
};
use rc_vfs::{ArchiveFormat, FILE_CHANGED, MemoryFs, VfsPath};

use crate::support::{
    Harness, exists,
    flaky::{Flaky, wait_until},
    jobs_on_tree::{self, codes, copying, in_tree, moving, overwrite_once, overwriting},
    lossy::{Drive, Fault, drive, on_drive},
    mem, payload, read, write,
};

const SIZE: usize = 64 * 1024;

/// `Memory(1)` with `/new.bin`, the drive with or without versions, and `attempts` retries.
async fn start(versions: bool, attempts: u32, delay: Duration) -> (Harness, MemoryFs, Drive) {
    let harness = Harness::start();
    harness.queue.set_retry(RetryPolicy { attempts, delay });
    let memory = harness.memory(1);
    write(&memory, "/new.bin", &payload(SIZE, 1)).await;
    let drive = drive(&harness, versions);
    (harness, memory, drive)
}

fn quick() -> Duration {
    Duration::from_millis(5)
}

fn copy() -> JobSpec {
    copying(mem(1, "/new.bin"), on_drive("/"))
}

/// [`copy`] that would ask, whatever it meets.
fn asking(kind: JobSpec) -> JobSpec {
    JobSpec {
        options: JobOptions::default(),
        ..kind
    }
}

fn questions(harness: &Harness, job: JobId) -> usize {
    let changes = harness.changes(job);
    let asked = |change: &&JobChange| matches!(change, JobChange::Question { .. });
    changes.iter().filter(asked).count()
}

async fn old(drive: &Drive) {
    let path = std::path::Path::new("/new.bin");
    drive.put(path, b"the old file").await.expect("put");
}

async fn paused(harness: &Harness, spec: JobSpec) -> JobSnapshot {
    let id = harness.queue.submit(spec).expect("accepted").id;
    let queue = harness.queue.clone();
    wait_until("the job pauses", || {
        queue.job(id).is_ok_and(|job| job.state == JobState::Paused)
    })
    .await;
    harness.queue.job(id).expect("known")
}

/// Acceptance: broken off in the middle or as the file is handed over, a new one and one that
/// replaces another. Nothing is counted twice.
#[tokio::test]
async fn a_file_whose_connection_breaks_is_sent_again_whole() {
    for versions in [true, false] {
        for over in [true, false] {
            for fault in [Fault::Midway, Fault::Lost(None)] {
                let (harness, memory, drive) = start(versions, 3, quick()).await;
                if over {
                    old(&drive).await;
                }
                drive.fail([fault.clone(), fault.clone()]);
                let what = format!("versions {versions}, over {over}, {fault:?}");
                let done = harness
                    .run(overwriting(copy(), ConflictChoice::Overwrite))
                    .await;
                assert_eq!(done.state, JobState::Completed, "{what}: {done:?}");
                assert!(done.failures.is_empty(), "{what}: {done:?}");
                assert!(drive.all_happened(), "{what}");
                assert_eq!(read(&drive.fs, "/new.bin").await, payload(SIZE, 1));
                assert_eq!(drive.writes(), 3, "{what}");
                let progress = &done.progress;
                assert_eq!(progress.bytes_done, SIZE as u64, "{what}");
                assert_eq!(progress.files_done, 1, "{what}");
                let changes = harness.changes(done.id);
                assert!(!changes.contains(&JobChange::Paused), "{what}");
                let most = changes.iter().filter_map(|change| match change {
                    JobChange::Progress { progress } => Some(progress.bytes_done),
                    _ => None,
                });
                assert_eq!(most.max(), Some(SIZE as u64), "{what}");
                assert!(exists(&memory, "/new.bin").await);
            }
        }
    }
}

/// Several files, each with a fault of its own: the counters are those of the files.
#[tokio::test]
async fn a_folder_goes_on_with_its_next_file() {
    let (harness, memory, drive) = start(true, 2, quick()).await;
    for name in ["/dir/a", "/dir/b", "/dir/c"] {
        write(&memory, name, &payload(SIZE, name.as_bytes()[5])).await;
    }
    drive.fail([
        Fault::Midway,
        Fault::Answer(None),
        Fault::Lost(None),
        Fault::Answer(None),
    ]);
    let done = harness
        .run(asking(copying(mem(1, "/dir"), on_drive("/"))))
        .await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert!(done.failures.is_empty(), "{done:?}");
    // Each file has its own tries.
    assert!(drive.all_happened());
    for name in ["/dir/a", "/dir/b", "/dir/c"] {
        assert_eq!(
            read(&drive.fs, name).await,
            payload(SIZE, name.as_bytes()[5])
        );
    }
    assert_eq!(done.progress.files_done, 3);
    assert_eq!(done.progress.bytes_done, 3 * SIZE as u64);
}

/// Acceptance: the tries used up, the job waits with the reason among its failures and is done once
/// it is resumed; a move has its source until then.
#[tokio::test]
async fn spent_tries_pause_the_job_until_it_is_resumed() {
    for versions in [true, false] {
        let (harness, memory, drive) = start(versions, 1, quick()).await;
        old(&drive).await;
        drive.fail([Fault::Midway, Fault::Lost(None)]);
        let spec = moving(mem(1, "/new.bin"), on_drive("/"));
        let waiting = paused(&harness, overwriting(spec, ConflictChoice::Overwrite)).await;
        assert!(waiting.resumable, "{waiting:?}");
        let [why] = waiting.failures.as_slice() else {
            panic!("one reason while it waits: {waiting:?}");
        };
        assert_eq!(why.path, mem(1, "/new.bin"));
        assert_eq!(why.target, Some(Box::new(on_drive("/new.bin"))));
        assert!(!why.message.is_empty());
        assert_eq!(read(&drive.fs, "/new.bin").await, b"the old file");
        assert!(exists(&memory, "/new.bin").await, "not moved yet");

        harness.queue.resume(waiting.id).expect("resume");
        let done = harness.finish(waiting.id).await;
        assert_eq!(done.state, JobState::Completed, "{done:?}");
        assert!(done.failures.is_empty() && !done.resumable, "{done:?}");
        assert_eq!(read(&drive.fs, "/new.bin").await, payload(SIZE, 1));
        assert!(!exists(&memory, "/new.bin").await, "moved");
    }
}

/// Acceptance: a cancel does not wait for the next try, and the old target is as it was.
#[tokio::test]
async fn a_cancel_while_it_waits_ends_the_job_at_once() {
    for attempts in [3, 0] {
        let (harness, memory, drive) = start(true, attempts, Duration::from_secs(3600)).await;
        old(&drive).await;
        drive.fail([Fault::Lost(None)]);
        let spec = overwriting(copy(), ConflictChoice::Overwrite);
        let id = harness.queue.submit(spec).expect("accepted").id;
        let seen = drive.clone();
        wait_until("the connection broke", || seen.all_happened()).await;
        harness.queue.cancel(id).expect("cancel");
        let done = harness.finish(id).await;
        assert_eq!(done.state, JobState::Cancelled, "{done:?}");
        assert_eq!(read(&drive.fs, "/new.bin").await, b"the old file");
        assert!(exists(&memory, "/new.bin").await);
        assert_eq!(drive.writes(), 1);
    }
}

/// Acceptance: a refusal is no lost connection, nor is a source that changed.
#[tokio::test]
async fn other_failures_are_not_repeated() {
    for (kind, code) in [
        (io::ErrorKind::PermissionDenied, "permission_denied"),
        (io::ErrorKind::StorageFull, "disk_full"),
    ] {
        let (harness, _memory, drive) = start(true, 3, quick()).await;
        drive.fail([Fault::Refused(kind)]);
        let done = harness.run(copy()).await;
        assert_eq!(codes(&done), [code], "{done:?}");
        assert_eq!(drive.writes(), 1, "{code}");
        assert!(!exists(&drive.fs, "/new.bin").await);
    }

    let (harness, _memory, drive) = start(true, 3, quick()).await;
    let files = jobs_on_tree::serve(&harness, jobs_on_tree::whole());
    write(&files.fs, "/big.bin", &payload(SIZE, 1)).await;
    files.meanwhile("half", "/big.bin", None);
    let done = harness
        .run(copying(in_tree("/big.bin"), on_drive("/")))
        .await;
    assert_eq!(codes(&done), [FILE_CHANGED], "{done:?}");
    assert_eq!(drive.writes(), 1);
    assert!(!exists(&drive.fs, "/big.bin").await);
}

/// Acceptance: the file arrived and only the answer did not. It is not sent again, nobody is asked,
/// and a move removes its source - also when the first look finds the connection still gone.
#[tokio::test]
async fn a_lost_answer_is_no_question() {
    for versions in [true, false] {
        for over in [true, false] {
            for away in [0, 1] {
                let (harness, memory, drive) = start(versions, 3, quick()).await;
                let asked = overwrite_once(&harness);
                if over {
                    old(&drive).await;
                }
                drive.fail([Fault::Answer(None)]);
                let what = format!("versions {versions}, over {over}, away {away}");
                drive.stay_away(away);
                let spec = asking(moving(mem(1, "/new.bin"), on_drive("/")));
                let done = harness.run(spec).await;
                assert!(drive.all_happened(), "{what}");
                assert_eq!(done.state, JobState::Completed, "{what}: {done:?}");
                assert!(done.failures.is_empty(), "{what}: {done:?}");
                assert_eq!(*asked.lock().expect("asked"), usize::from(over), "{what}");
                assert_eq!(questions(&harness, done.id), usize::from(over), "{what}");
                assert_eq!(drive.writes(), 1, "{what}: sent once");
                assert_eq!(read(&drive.fs, "/new.bin").await, payload(SIZE, 1));
                assert!(!exists(&memory, "/new.bin").await, "{what}: moved");
                assert_eq!(done.progress.bytes_done, SIZE as u64, "{what}");
            }
        }
    }
}

/// Acceptance: another program's file of the same size under the name, whether ours arrived before it
/// or never did. It is asked about, not replaced, and the source of a move stays.
#[tokio::test]
async fn another_file_of_the_same_size_is_asked_about() {
    let theirs = payload(SIZE, 9);
    for versions in [true, false] {
        for over in [true, false] {
            for fault in [
                Fault::Lost(Some(theirs.clone())),
                Fault::Answer(Some(theirs.clone())),
            ] {
                let (harness, memory, drive) = start(versions, 3, quick()).await;
                let mut first = over;
                if over {
                    old(&drive).await;
                }
                harness.on_event(move |queue, event| {
                    if let JobChange::Question {
                        question: Question::Conflict { .. },
                        ..
                    } = &event.change
                    {
                        let choice = match std::mem::take(&mut first) {
                            true => ConflictChoice::Overwrite,
                            false => ConflictChoice::Skip,
                        };
                        let answer = Answer::Conflict {
                            choice,
                            for_all: false,
                        };
                        queue.answer(event.job, answer).expect("answer");
                    }
                });
                drive.fail([fault]);
                let spec = asking(moving(mem(1, "/new.bin"), on_drive("/")));
                let done = harness.run(spec).await;
                let what = format!("versions {versions}, over {over}");
                assert_eq!(done.state, JobState::Completed, "{what}: {done:?}");
                assert_eq!(done.skipped, 1, "{what}: {done:?}");
                let asked = 1 + usize::from(over);
                assert_eq!(questions(&harness, done.id), asked, "{what}");
                assert_eq!(read(&drive.fs, "/new.bin").await, theirs, "{what}");
                assert!(exists(&memory, "/new.bin").await, "{what}: the source");
                assert_eq!(drive.writes(), 1, "{what}");
            }
        }
    }
}

/// The source is another one once the connection is back: the new one is copied, never a mixture.
#[tokio::test]
async fn a_source_that_changed_while_it_waited_is_copied_as_it_is_now() {
    let (harness, memory, drive) = start(true, 0, quick()).await;
    drive.fail([Fault::Midway]);
    let waiting = paused(&harness, copy()).await;
    write(&memory, "/new.bin", &payload(SIZE + 100, 5)).await;
    harness.queue.resume(waiting.id).expect("resume");
    let done = harness.finish(waiting.id).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert!(done.failures.is_empty(), "{done:?}");
    assert_eq!(read(&drive.fs, "/new.bin").await, payload(SIZE + 100, 5));
}

/// The check after the copy survives the broken try before it.
#[tokio::test]
async fn a_copy_that_verifies_is_checked_after_its_last_try() {
    let (harness, _memory, drive) = start(true, 3, quick()).await;
    drive.fail([Fault::Midway]);
    let mut spec = copy();
    spec.options.verify = true;
    let done = harness.run(spec).await;
    assert!(done.failures.is_empty(), "{done:?}");
    assert_eq!(read(&drive.fs, "/new.bin").await, payload(SIZE, 1));
}

/// An archive that ends early is damaged: that fails at once. The target's own connection is waited
/// for as in any copy.
#[tokio::test]
async fn an_archive_that_ends_early_is_not_waited_for() {
    let inside = |path: &str| {
        VfsPath::archive(
            VfsPath::local("/a.zip"),
            ArchiveFormat::Zip,
            path.to_owned(),
        )
    };
    let (harness, _memory, drive) = start(true, 3, quick()).await;
    let archive = Flaky::new(MemoryFs::new());
    write(&archive.fs, "/in.bin", &payload(SIZE, 1)).await;
    let backend = Backend::new(std::sync::Arc::new(archive.clone()));
    harness.queue.register(inside("/").backend, backend);
    let spec = || JobSpec {
        kind: JobKind::Copy {
            sources: vec![inside("/in.bin")],
            target: on_drive("/"),
        },
        options: JobOptions {
            on_error: ErrorPolicy::Skip,
            ..JobOptions::default()
        },
    };
    {
        let mut link = archive.link();
        link.break_reads_after = Some(4096);
        link.read_breaks = 1;
        link.fault = Some(io::ErrorKind::UnexpectedEof);
    }
    let done = harness.run(spec()).await;
    assert_eq!(done.failures.len(), 1, "{done:?}");
    assert_eq!(drive.writes(), 1);
    assert!(!exists(&drive.fs, "/in.bin").await);

    drive.fail([Fault::Lost(None)]);
    let done = harness.run(spec()).await;
    assert!(done.failures.is_empty(), "{done:?}");
    assert_eq!(drive.writes(), 3);
    assert_eq!(read(&drive.fs, "/in.bin").await, payload(SIZE, 1));
}
