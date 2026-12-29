//! Entries to remove belong to the archive they were chosen in (RC-130-19): one that changed since
//! loses nothing, and the job ends as failed instead of asking for another try. A temporary
//! archive a job still writes is no leftover.

use std::{fs, path::Path, sync::Arc};

use crate::{
    archive_update::{has_part, inside, slow_source, small_zip, update},
    support::{Harness, flaky::wait_until, packer},
};
use rc_ops::{
    AT_ONCE, Answer, ConflictChoice, ErrorChoice, ErrorPolicy, JobChange, JobKind, JobOptions,
    JobSpec, JobState, PackFormat, PackSettings, Question, UpdateSettings,
};
use rc_vfs::{ArchiveFs, ArchiveSettings, LocalFs, Vfs, VfsPath};

/// The archive as a panel reads it.
async fn opened(archive: &Path) -> ArchiveFs {
    let outer: Arc<dyn Vfs> = Arc::new(LocalFs::new());
    ArchiveFs::open(outer, archive, ArchiveSettings::default())
        .await
        .expect("open")
        .expect("an archive")
}

async fn names(archive: &Path) -> Vec<String> {
    let entries = opened(archive).await.list(Path::new("/")).await;
    let mut names: Vec<String> = entries
        .expect("list")
        .into_iter()
        .map(|entry| entry.name)
        .collect();
    names.sort();
    names
}

/// The deletion of `path` inside `archive`, chosen in its listing of now; it may ask.
async fn deletion(archive: &Path, path: &str) -> JobSpec {
    let fs = opened(archive).await;
    let (remove, stamp) = fs
        .entry_indices(&[Path::new(path)])
        .await
        .expect("an entry");
    JobSpec {
        kind: JobKind::ArchiveUpdate {
            archive: VfsPath::local(archive),
            add: Vec::new(),
            under: String::new(),
            remove,
            stamp: Some(stamp),
            settings: UpdateSettings::default(),
        },
        options: JobOptions::default(),
    }
}

/// `x.<format>` in `dir`, holding `a.txt` to `d.txt`.
async fn packed(harness: &Harness, dir: &Path, format: PackFormat) -> std::path::PathBuf {
    let sources = ["a", "b", "c", "d"].map(|name| {
        let path = dir.join(format!("{name}.txt"));
        fs::write(&path, format!("text of {name}")).expect("write");
        VfsPath::local(&path)
    });
    let archive = dir.join(format!("x.{}", format.extension()));
    let done = harness
        .run(JobSpec {
            kind: JobKind::Pack {
                sources: sources.to_vec(),
                target: VfsPath::local(&archive),
                settings: PackSettings {
                    format,
                    ..PackSettings::default()
                },
                there: Default::default(),
            },
            options: JobOptions::default(),
        })
        .await;
    assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    archive
}

fn asked_for_another_try(harness: &Harness) -> bool {
    harness.events().iter().any(|event| {
        matches!(
            event.change,
            JobChange::Question {
                question: Question::Error(_),
                ..
            }
        )
    })
}

const FORMATS: [PackFormat; 3] = [PackFormat::Zip, PackFormat::Tar, PackFormat::SevenZ];

/// Both deletions wait before the first runs: the second was chosen in an archive that is no
/// more, so it fails and every other entry stays.
#[tokio::test]
async fn a_deletion_chosen_before_another_one_ran_removes_nothing() {
    for format in FORMATS {
        let dir = tempfile::tempdir().expect("tempdir");
        let harness = Harness::start();
        harness.local();
        let archive = packed(&harness, dir.path(), format).await;
        let first = deletion(&archive, "/a.txt").await;
        let second = deletion(&archive, "/b.txt").await;
        let first = harness.queue.submit(first).expect("accepted").id;
        let second = harness.queue.submit(second).expect("accepted").id;
        let done = harness.finish(first).await;
        assert_eq!(done.state, JobState::Completed, "{format:?}");
        let done = harness.finish(second).await;
        assert_eq!(done.state, JobState::Failed, "{format:?}");
        assert_eq!(done.failures.len(), 1, "{format:?}");
        assert_eq!(done.failures[0].code, "archive_changed", "{format:?}");
        assert!(!asked_for_another_try(&harness), "{format:?}");
        assert_eq!(names(&archive).await, ["b.txt", "c.txt", "d.txt"]);
        assert_eq!(inside(&archive, "/c.txt").await, b"text of c");
        assert!(!has_part(dir.path()), "{format:?}");
    }
}

/// One deletion after the other, each chosen in the archive as it is by then.
#[tokio::test]
async fn deletions_chosen_one_after_the_other_all_work() {
    for format in FORMATS {
        let dir = tempfile::tempdir().expect("tempdir");
        let harness = Harness::start();
        harness.local();
        let archive = packed(&harness, dir.path(), format).await;
        for name in ["/a.txt", "/c.txt"] {
            let done = harness.run(deletion(&archive, name).await).await;
            assert_eq!(done.state, JobState::Completed, "{format:?} {name}");
        }
        assert_eq!(names(&archive).await, ["b.txt", "d.txt"], "{format:?}");
        assert_eq!(inside(&archive, "/d.txt").await, b"text of d");
    }
}

/// The first try fails on something that can be tried again; by then another archive lies there.
#[tokio::test]
async fn another_try_finds_the_archive_changed_and_removes_nothing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let archive = dir.path().join("a.zip");
    let locked = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../rc-vfs/tests/fixtures/archives/encrypted-zipcrypto.zip");
    fs::copy(locked, &archive).expect("copy");
    let harness = Harness::start();
    harness.local();
    let changed = archive.clone();
    harness.on_event(move |queue, event| {
        if let JobChange::Question { question, .. } = &event.change {
            assert!(
                matches!(question, Question::Error(failure) if failure.code == "archive_encrypted"),
                "{question:?}"
            );
            small_zip(&changed);
            let choice = ErrorChoice::Retry;
            queue
                .answer(event.job, Answer::Error { choice })
                .expect("answered");
        }
    });
    let mut spec = update(&archive, Vec::new(), "", &[0]);
    spec.options.on_error = ErrorPolicy::Ask;
    let done = harness.run(spec).await;
    assert_eq!(done.state, JobState::Failed);
    assert_eq!(done.failures[0].code, "archive_changed");
    assert_eq!(names(&archive).await, ["a.txt", "b.txt"]);
}

/// The archive changes while the job is at work: nothing is replaced, and no try is offered.
#[tokio::test]
async fn a_change_while_the_deletion_runs_ends_the_job() {
    let dir = tempfile::tempdir().expect("tempdir");
    let archive = dir.path().join("a.zip");
    small_zip(&archive);
    let source = dir.path().join("b.txt");
    fs::write(&source, b"newer").expect("write");
    let harness = Harness::start();
    harness.local();
    let changed = archive.clone();
    harness.on_event(move |queue, event| {
        if let JobChange::Question {
            question: Question::Conflict { .. },
            ..
        } = &event.change
        {
            fs::remove_file(&changed).expect("removed");
            let mut other = zip::ZipWriter::new(fs::File::create(&changed).expect("create"));
            other
                .start_file("other.txt", zip::write::SimpleFileOptions::default())
                .expect("start");
            other.finish().expect("finish");
            let answer = Answer::Conflict {
                choice: ConflictChoice::Overwrite,
                for_all: false,
            };
            queue.answer(event.job, answer).expect("answered");
        }
    });
    let mut spec = update(&archive, vec![VfsPath::local(&source)], "", &[0]);
    spec.options.on_error = ErrorPolicy::Ask;
    let done = harness.run(spec).await;
    assert_eq!(done.state, JobState::Failed);
    assert_eq!(done.failures[0].code, "archive_changed");
    assert!(!asked_for_another_try(&harness));
    assert_eq!(names(&archive).await, ["other.txt"]);
    assert!(!has_part(dir.path()));
}

/// Indices that say nothing about the archive they belong to remove nothing.
#[tokio::test]
async fn a_deletion_without_the_archives_state_removes_nothing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let archive = dir.path().join("a.zip");
    small_zip(&archive);
    let harness = Harness::start();
    harness.local();
    let mut spec = deletion(&archive, "/a.txt").await;
    if let JobKind::ArchiveUpdate { stamp, .. } = &mut spec.kind {
        *stamp = None;
    }
    let done = harness.run(spec).await;
    assert_eq!(done.state, JobState::Failed);
    assert_eq!(done.failures[0].code, "archive_changed");
    assert_eq!(names(&archive).await, ["a.txt", "b.txt"]);
}

/// An archive reached by a link: its listing and the job see the same state.
#[cfg(unix)]
#[tokio::test]
async fn a_deletion_through_a_link_works() {
    let dir = tempfile::tempdir().expect("tempdir");
    let archive = dir.path().join("a.zip");
    small_zip(&archive);
    let link = dir.path().join("link.zip");
    std::os::unix::fs::symlink(&archive, &link).expect("link");
    let harness = Harness::start();
    harness.local();
    let done = harness.run(deletion(&link, "/a.txt").await).await;
    assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    assert_eq!(names(&archive).await, ["b.txt"]);
}

/// RC-130-28: another program writes the archive between the last look and the replacement, as when
/// it was open there: its archive stays.
#[tokio::test]
async fn a_change_right_before_the_replacement_is_kept() {
    struct Writes(std::path::PathBuf);
    impl rc_ops::ArchiveRelease for Writes {
        fn release(&self, _archive: &VfsPath) {
            fs::write(&self.0, b"another program's").expect("write");
        }
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let archive = dir.path().join("a.zip");
    small_zip(&archive);
    let harness = Harness::start();
    harness.local();
    let hook = Arc::new(Writes(archive.clone()));
    harness.queue.set_archive_release(hook);
    let done = harness.run(update(&archive, Vec::new(), "", &[0])).await;
    assert_eq!(done.state, JobState::Failed);
    assert_eq!(done.failures[0].code, "archive_changed");
    let now = fs::read(&archive).expect("read");
    assert_eq!(now, b"another program's");
    assert!(!has_part(dir.path()));
}

/// RC-130-28: two jobs that run side by side add to one archive: the second waits for the first, and
/// both files are in it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_jobs_at_one_archive_run_one_after_the_other() {
    let dir = tempfile::tempdir().expect("tempdir");
    let archive = dir.path().join("a.zip");
    small_zip(&archive);
    let harness = Harness::start();
    harness.local();
    let slow = slow_source(&harness, 256 * 1024).await;
    let quick = dir.path().join("quick.txt");
    fs::write(&quick, b"quick").expect("write");
    let submit = |source| {
        let spec = update(&archive, vec![source], "", &[]);
        let job = harness.queue.submit_into(spec, None, AT_ONCE);
        job.expect("accepted").id
    };
    let first = submit(slow);
    wait_until("the first writes", || has_part(dir.path())).await;
    let second = submit(VfsPath::local(&quick));
    for job in [first, second] {
        let done = harness.finish(job).await;
        assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    }
    let all = ["a.txt", "b.txt", "big.bin", "quick.txt"];
    assert_eq!(names(&archive).await, all);
    assert!(!has_part(dir.path()));
}

/// An update clears away what earlier runs left beside the archive, not what a job of this
/// queue is writing there.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_update_leaves_a_running_jobs_temporary_archive() {
    let dir = tempfile::tempdir().expect("tempdir");
    let archive = dir.path().join("a.zip");
    small_zip(&archive);
    let harness = Harness::start();
    harness.local();
    let source = slow_source(&harness, 1 << 20).await;
    let pack = JobSpec {
        kind: JobKind::Pack {
            sources: vec![source],
            target: VfsPath::local(&archive),
            settings: PackSettings {
                overwrite: true,
                ..PackSettings::default()
            },
            there: Default::default(),
        },
        options: JobOptions {
            on_error: ErrorPolicy::Cancel,
            ..JobOptions::default()
        },
    };
    let packing = harness.queue.submit_into(pack, None, AT_ONCE);
    let packing = packing.expect("accepted").id;
    wait_until("the pack writes", || has_part(dir.path())).await;
    fs::write(dir.path().join(".a.zip.4711.rcpart"), b"left").expect("write");
    let done = harness.run(deletion(&archive, "/a.txt").await).await;
    assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    let part = |job: u64| dir.path().join(format!(".a.zip.{job}.rcpart"));
    assert!(part(packing).exists(), "the pack still writes it");
    assert!(!part(4711).exists(), "a leftover goes");
    // What it was told to replace is there no more.
    let done = harness.finish(packing).await;
    assert_eq!(done.state, JobState::Failed);
    assert_eq!(done.failures[0].code, "archive_changed");
    assert_eq!(names(&archive).await, ["b.txt"]);
}

/// A slow pack over `archive`, at once and with questions; its number once it writes.
async fn packing_over(harness: &Harness, archive: &Path, format: PackFormat) -> u64 {
    let source = slow_source(harness, 256 * 1024).await;
    let kind = JobKind::Pack {
        sources: vec![source],
        target: VfsPath::local(archive),
        settings: PackSettings {
            format,
            overwrite: true,
            ..PackSettings::default()
        },
        there: Default::default(),
    };
    let options = JobOptions::default();
    let spec = JobSpec { kind, options };
    let job = harness.queue.submit_into(spec, None, AT_ONCE);
    let dir = archive.parent().expect("a folder");
    wait_until("the pack writes", || has_part(dir)).await;
    job.expect("accepted").id
}

/// RC-130-28: files moved into an archive while a pack that may overwrite it runs: the pack fails,
/// and the archive that holds the only copy of them stays.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pack_replaces_no_archive_files_were_moved_into() {
    let plugin = PackFormat::Plugin {
        format: packer::format(),
    };
    for format in [PackFormat::Zip, plugin] {
        let dir = tempfile::tempdir().expect("tempdir");
        let archive = dir.path().join("a.zip");
        small_zip(&archive);
        let moved = dir.path().join("moved.txt");
        fs::write(&moved, b"the only copy").expect("write");
        let harness = Harness::start();
        harness.local();
        packer::Fake::default().install(&harness);
        let packing = packing_over(&harness, &archive, format).await;
        let mut spec = update(&archive, vec![VfsPath::local(&moved)], "", &[]);
        if let JobKind::ArchiveUpdate { settings, .. } = &mut spec.kind {
            settings.delete_sources = true;
        }
        let done = harness.run(spec).await;
        assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
        assert!(!moved.exists(), "moved");
        let done = harness.finish(packing).await;
        assert_eq!(done.state, JobState::Failed, "{format:?}");
        assert_eq!(done.failures[0].code, "archive_changed", "{format:?}");
        assert!(!asked_for_another_try(&harness), "{format:?}");
        assert_eq!(inside(&archive, "/moved.txt").await, b"the only copy");
        assert!(!has_part(dir.path()), "{format:?}");
    }
}

/// RC-130-28: the same for an archive that was not there when the pack began.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pack_replaces_no_archive_made_meanwhile() {
    let dir = tempfile::tempdir().expect("tempdir");
    let archive = dir.path().join("a.zip");
    let harness = Harness::start();
    harness.local();
    let packing = packing_over(&harness, &archive, PackFormat::Zip).await;
    small_zip(&archive);
    let done = harness.finish(packing).await;
    assert_eq!(done.state, JobState::Failed);
    assert_eq!(done.failures[0].code, "archive_changed");
    assert_eq!(names(&archive).await, ["a.txt", "b.txt"]);
    assert!(!has_part(dir.path()));
}
