//! "Retry" while packing (RC-130-28): a file that got shorter since it was counted fits at the next
//! try, for every writer.

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use crate::support::{
    Harness, exists, mem,
    packer::{Fake, encode, format},
    write,
};
use rc_ops::{
    Answer, Backend, ErrorChoice, ErrorPolicy, JobChange, JobKind, JobOptions, JobSpec, JobState,
    PackFormat, PackSettings, Question, UpdateSettings,
};
use rc_vfs::{BackendId, MemoryFs, ReadStream, Vfs, VfsPath};

/// A backend on which another program cuts `/log.txt` as it is first opened.
struct Shrinking {
    fs: MemoryFs,
    cut: AtomicBool,
}

#[async_trait::async_trait]
impl rc_vfs::testing::Forward for Shrinking {
    fn inner(&self) -> &dyn Vfs {
        &self.fs
    }
    async fn open_read(&self, path: &Path) -> rc_vfs::Result<ReadStream> {
        if path == Path::new("/log.txt") && !self.cut.swap(true, Ordering::SeqCst) {
            write(&self.fs, "/log.txt", b"short").await;
        }
        Vfs::open_read(&self.fs, path).await
    }
}

/// `/log.txt` and `/other.txt` behind a [`Shrinking`], as `Memory(1)`.
async fn sources(harness: &Harness) -> (MemoryFs, Vec<VfsPath>) {
    let fs = MemoryFs::new();
    write(&fs, "/log.txt", b"as long as it was counted").await;
    write(&fs, "/other.txt", b"other").await;
    let backend = Shrinking {
        fs: fs.clone(),
        cut: AtomicBool::new(false),
    };
    let backend = Backend::new(Arc::new(backend));
    harness.queue.register(BackendId::Memory(1), backend);
    (fs, vec![mem(1, "/log.txt"), mem(1, "/other.txt")])
}

/// Answers the first error with "retry" and any further one with "cancel"; how many there were.
fn retry_once(harness: &Harness) -> Arc<AtomicUsize> {
    let asked = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&asked);
    harness.on_event(move |queue, event| {
        if let JobChange::Question {
            question: Question::Error(_),
            ..
        } = &event.change
        {
            let choice = match count.fetch_add(1, Ordering::SeqCst) {
                0 => ErrorChoice::Retry,
                _ => ErrorChoice::Cancel,
            };
            let answer = Answer::Error { choice };
            queue.answer(event.job, answer).expect("answered");
        }
    });
    asked
}

/// Runs `kind` with one retry; the shorter file went in and, as the job moves, out of its folder.
async fn fits_at_the_second_try(harness: &Harness, fs: &MemoryFs, kind: JobKind) {
    let asked = retry_once(harness);
    let options = JobOptions {
        on_error: ErrorPolicy::Ask,
        ..JobOptions::default()
    };
    let done = harness.run(JobSpec { kind, options }).await;
    assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    assert!(done.failures.is_empty(), "{:?}", done.failures);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    // "short" and "other": what is counted now.
    assert_eq!(done.progress.bytes_total, 10);
    assert_eq!(done.progress.bytes_done, 10);
    assert!(!exists(fs, "/log.txt").await, "moved as it is now");
    assert!(!exists(fs, "/other.txt").await, "moved");
}

fn formats() -> [PackFormat; 4] {
    [
        PackFormat::Zip,
        PackFormat::Tar,
        PackFormat::SevenZ,
        PackFormat::Plugin { format: format() },
    ]
}

#[tokio::test]
async fn a_file_that_got_shorter_is_packed_at_the_next_try() {
    for format in formats() {
        let dir = tempfile::tempdir().expect("tempdir");
        let harness = Harness::start();
        harness.local();
        Fake::default().install(&harness);
        let (fs, sources) = sources(&harness).await;
        let kind = JobKind::Pack {
            sources,
            target: VfsPath::local(dir.path().join("new.any")),
            settings: PackSettings {
                format,
                delete_sources: true,
                ..PackSettings::default()
            },
            there: Default::default(),
        };
        fits_at_the_second_try(&harness, &fs, kind).await;
    }
}

#[tokio::test]
async fn a_file_that_got_shorter_is_added_at_the_next_try() {
    for format in formats() {
        let dir = tempfile::tempdir().expect("tempdir");
        let harness = Harness::start();
        harness.local();
        Fake::default().install(&harness);
        let archive = dir.path().join("a.any");
        if matches!(format, PackFormat::Plugin { .. }) {
            std::fs::write(&archive, encode(&[])).expect("write");
        } else {
            write(&harness.memory(2), "/seed.txt", b"seed").await;
            let kind = JobKind::Pack {
                sources: vec![mem(2, "/seed.txt")],
                target: VfsPath::local(&archive),
                settings: PackSettings {
                    format,
                    ..PackSettings::default()
                },
                there: Default::default(),
            };
            let options = JobOptions::default();
            let seeded = harness.run(JobSpec { kind, options }).await;
            assert_eq!(seeded.state, JobState::Completed, "{format:?}");
        }
        let (fs, sources) = sources(&harness).await;
        let kind = JobKind::ArchiveUpdate {
            archive: VfsPath::local(&archive),
            add: sources,
            under: String::new(),
            remove: Vec::new(),
            stamp: None,
            settings: UpdateSettings {
                delete_sources: true,
                ..UpdateSettings::default()
            },
        };
        fits_at_the_second_try(&harness, &fs, kind).await;
    }
}
