//! How a virus check stops (RC-130-62): cancelled, switched off, paused - at once, with a report that
//! keeps what was done and counts the rest as not checked.

use std::{
    io,
    path::Path,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};

use async_trait::async_trait;
use rc_ops::{AT_ONCE, Backend, JobChange, JobKind, JobOptions, JobSpec, JobState};
use rc_scan::{Reason, Scanner, testing::FakeScanner};
use rc_vfs::{BackendId, MemoryFs};
use tokio::io::{AsyncRead, ReadBuf};

use crate::support::{
    Harness, mem,
    odd::Odd,
    scans::{Switch, asked_about, check, report, started, started_on},
    write,
};

#[tokio::test]
async fn cancelling_while_the_scanner_works_ends_at_once_and_keeps_what_is_done() {
    let odd = Odd::new(&[]);
    for name in ["1", "2", "3", "4"] {
        write(&odd.fs, &format!("/dir/{name}"), b"harmless").await;
    }
    let scanner = Arc::new(FakeScanner::default().silent("2"));
    let (harness, _switch) = started(&scanner, &odd);
    let id = harness.queue.submit(check(&["/dir"])).expect("accepted").id;
    asked_about(&scanner, "2").await;
    harness.queue.cancel(id).expect("runs");
    let job = harness.finish(id).await;
    assert_eq!(job.state, JobState::Cancelled);
    let report = report(&job);
    assert_eq!(report.stopped, Some(Reason::Cancelled));
    assert_eq!(report.counts.clear, 1);
    assert_eq!(report.counts.of(Reason::Cancelled), 3);
    assert_eq!((report.lines.len(), report.omitted), (1, 3));
    assert_eq!(odd.opened(), ["1", "2"]);
    assert_eq!(scanner.closes(), 1);
}

/// A pipe's reading never ends; here it stands for a file on a drive that does not answer.
#[tokio::test]
async fn cancelling_while_a_file_is_opened_ends_at_once() {
    /// Hides that the file is a pipe until it is opened.
    struct Hanging(MemoryFs, Arc<AtomicBool>);

    #[async_trait]
    impl rc_vfs::testing::Forward for Hanging {
        fn inner(&self) -> &dyn rc_vfs::Vfs {
            &self.0
        }
        async fn open_read(&self, _path: &Path) -> rc_vfs::Result<rc_vfs::ReadStream> {
            self.1.store(true, Ordering::SeqCst);
            std::future::pending().await
        }
    }

    let fs = MemoryFs::new();
    write(&fs, "/a.txt", b"harmless").await;
    let opened = Arc::new(AtomicBool::new(false));
    let harness = Harness::start();
    let hanging = Hanging(fs, Arc::clone(&opened));
    harness
        .queue
        .register(BackendId::Memory(1), Backend::new(Arc::new(hanging)));
    let scanner = Arc::new(FakeScanner::default());
    harness
        .queue
        .set_scans(Switch::on(Arc::clone(&scanner) as Arc<dyn Scanner>));
    let id = harness.queue.submit(check(&["/a.txt"])).expect("accepted");
    while !opened.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    harness.queue.cancel(id.id).expect("runs");
    let job = harness.finish(id.id).await;
    assert_eq!(report(&job).counts.of(Reason::Cancelled), 1);
    assert!(scanner.asked().is_empty());
}

/// Files whose content comes in parts, counted as they are read. `stalls`: a drive that hands out one
/// part and never the next.
struct InParts {
    fs: MemoryFs,
    stalls: bool,
    read: Arc<AtomicUsize>,
}

struct Parts {
    left: usize,
    stalls: bool,
    read: Arc<AtomicUsize>,
}

impl AsyncRead for Parts {
    fn poll_read(
        self: Pin<&mut Self>,
        _context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if this.stalls && this.read.load(Ordering::SeqCst) > 0 {
            return Poll::Pending;
        }
        let count = this.left.min(buffer.remaining());
        buffer.initialize_unfilled_to(count).fill(b'x');
        buffer.advance(count);
        this.left -= count;
        this.read.fetch_add(count, Ordering::SeqCst);
        Poll::Ready(Ok(()))
    }
}

/// The size of the files of [`InParts`]: many parts, and under the scanner's limit.
const IN_PARTS: usize = 512 * 1024;

#[async_trait]
impl rc_vfs::testing::Forward for InParts {
    fn inner(&self) -> &dyn rc_vfs::Vfs {
        &self.fs
    }
    async fn open_read(&self, _path: &Path) -> rc_vfs::Result<rc_vfs::ReadStream> {
        Ok(Box::new(Parts {
            left: IN_PARTS,
            stalls: self.stalls,
            read: Arc::clone(&self.read),
        }))
    }
}

/// Cancelled after a part of a file, whether the next one is there at once or never comes: the rest
/// of the file is not read, and the scanner gets no half of it.
#[tokio::test]
async fn cancelling_between_two_parts_of_a_file_ends_at_once() {
    for stalls in [false, true] {
        let fs = MemoryFs::new();
        for name in ["1", "2"] {
            write(&fs, &format!("/dir/{name}"), &[b'x'; IN_PARTS]).await;
        }
        let read = Arc::new(AtomicUsize::new(0));
        let files = InParts {
            fs,
            stalls,
            read: Arc::clone(&read),
        };
        let scanner = Arc::new(FakeScanner::default());
        let (harness, _switch) = started_on(BackendId::Memory(1), &scanner, Arc::new(files));
        harness.on_event(|queue, event| {
            if let JobChange::Progress { progress } = &event.change
                && progress.bytes_done > 0
            {
                let _ = queue.cancel(event.job);
            }
        });
        let job = harness.run(check(&["/dir"])).await;
        assert_eq!(job.state, JobState::Cancelled, "stalls: {stalls}");
        let read = read.load(Ordering::SeqCst);
        assert!(read > 0 && read < IN_PARTS, "{read} bytes were read");
        let report = report(&job);
        assert_eq!(report.stopped, Some(Reason::Cancelled));
        assert_eq!(report.counts.of(Reason::Cancelled), 2);
        assert_eq!(report.counts.total(), 2);
        assert!(scanner.asked().is_empty(), "half a file was shown");
        assert_eq!(scanner.closes(), 1);
    }
}

#[tokio::test]
async fn switching_off_ends_running_waiting_and_paused_checks_and_no_other_job() {
    let odd = Odd::new(&[]);
    for name in ["1", "2", "3"] {
        write(&odd.fs, &format!("/dir/{name}"), b"harmless").await;
    }
    let scanner = Arc::new(FakeScanner::default().silent("2"));
    let (harness, switch) = started(&scanner, &odd);
    harness.memory(2);
    let queue = &harness.queue;

    let running = queue.submit(check(&["/dir"])).expect("accepted").id;
    asked_about(&scanner, "2").await;
    let waiting = queue.submit(check(&["/dir"])).expect("accepted").id;
    let paused = queue.submit(check(&["/dir"])).expect("accepted").id;
    queue.pause(paused).expect("not over");
    // One in a stopped list never gets as far as its runner.
    let list = queue.create_list("Later").expect("a list").id;
    let held = queue
        .submit_into(check(&["/dir"]), None, list)
        .expect("accepted")
        .id;
    let copy = JobSpec {
        kind: JobKind::Copy {
            sources: vec![mem(1, "/dir")],
            target: mem(2, "/out"),
        },
        options: JobOptions::default(),
    };
    let copy = queue.submit_into(copy, None, AT_ONCE).expect("accepted").id;

    switch.on.store(false, Ordering::SeqCst);
    queue.stop_scans();

    for id in [running, waiting, paused, held] {
        let job = harness.finish(id).await;
        assert_eq!(job.state, JobState::Cancelled, "{job:?}");
        let report = report(&job);
        assert_eq!(report.stopped, Some(Reason::SwitchedOff), "{report:?}");
        assert_eq!(report.counts.of(Reason::Cancelled), 0);
    }
    let first = queue.job(running).expect("known");
    let first = report(&first);
    assert_eq!(first.counts.clear, 1, "what was done stays");
    assert_eq!(first.counts.of(Reason::SwitchedOff), 2);
    assert_eq!(scanner.asked().len(), 2, "no further file was asked about");
    assert_eq!(harness.finish(copy).await.state, JobState::Completed);
}

/// Switched off by somebody who does not tell the queue: another window of the same database.
#[tokio::test]
async fn the_switch_is_looked_at_before_every_file() {
    let odd = Odd::new(&[]);
    for name in ["1", "2", "3"] {
        write(&odd.fs, &format!("/dir/{name}"), b"harmless").await;
    }
    let scanner = Arc::new(FakeScanner::default());
    let (harness, switch) = started(&scanner, &odd);
    // At the beginning and before the first file.
    switch.looks_left.store(2, Ordering::SeqCst);
    let job = harness.run(check(&["/dir"])).await;
    assert_eq!(job.state, JobState::Cancelled);
    assert_eq!(odd.opened(), ["1"]);
    assert_eq!(report(&job).counts.of(Reason::SwitchedOff), 2);

    // Off before it begins: the scanner is not even looked for.
    let untouched = Arc::new(FakeScanner::default());
    let (harness, switch) = started(&untouched, &odd);
    switch.on.store(false, Ordering::SeqCst);
    let job = harness.run(check(&["/dir"])).await;
    assert_eq!(report(&job).stopped, Some(Reason::SwitchedOff));
    assert!(!untouched.touched());
}

#[tokio::test]
async fn a_pause_takes_hold_between_two_files_and_lets_another_check_go_ahead() {
    let odd = Odd::new(&[]);
    for name in ["dir/1", "dir/2", "other"] {
        write(&odd.fs, &format!("/{name}"), b"harmless").await;
    }
    let scanner = Arc::new(FakeScanner::default());
    let (harness, _switch) = started(&scanner, &odd);
    harness.on_event(|queue, event| {
        if let JobChange::Progress { progress } = &event.change
            && progress.files_done == 1
            && event.job == 1
        {
            let _ = queue.pause(event.job);
        }
    });
    let first = harness.queue.submit(check(&["/dir"])).expect("accepted").id;
    assert_eq!(first, 1);
    asked_about(&scanner, "1").await;
    let second = harness.run(check(&["/other"])).await;
    assert_eq!(second.state, JobState::Completed);
    assert_eq!(
        harness.queue.job(first).expect("known").state,
        JobState::Paused
    );
    harness.on_event(|_, _| {});
    harness.queue.resume(first).expect("paused");
    let done = harness.finish(first).await;
    assert_eq!(report(&done).counts.clear, 2);
}
