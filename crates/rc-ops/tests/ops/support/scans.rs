//! What the tests of the virus check share: a scanner behind a switch, a queue that asks it, and the
//! way to its report.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use rc_ops::{
    Answer, Backend, JobChange, JobKind, JobOptions, JobReport, JobSnapshot, JobSpec, Question,
    ScanReport, ScanResult, ScanVolume, Scans,
};
use rc_scan::{Scanner, testing::FakeScanner};
use rc_vfs::{BackendId, Vfs, VfsPath};

use super::{Harness, mem, odd::Odd};

/// The scanner of a test behind the switch.
pub struct Switch {
    pub on: AtomicBool,
    /// How often the switch was looked at before it turned itself off; `usize::MAX`: never.
    pub looks_left: AtomicUsize,
    scanner: Arc<dyn Scanner>,
}

impl Switch {
    pub fn on(scanner: Arc<dyn Scanner>) -> Arc<Self> {
        Arc::new(Self {
            on: AtomicBool::new(true),
            looks_left: AtomicUsize::new(usize::MAX),
            scanner,
        })
    }
}

#[async_trait]
impl Scans for Switch {
    async fn enabled(&self) -> bool {
        if self.looks_left.load(Ordering::SeqCst) == 0 {
            self.on.store(false, Ordering::SeqCst);
        } else {
            self.looks_left.fetch_sub(1, Ordering::SeqCst);
        }
        self.on.load(Ordering::SeqCst)
    }

    async fn scanner(&self) -> Arc<dyn Scanner> {
        Arc::clone(&self.scanner)
    }
}

/// A check of `paths` on `Memory(1)`.
pub fn check(paths: &[&str]) -> JobSpec {
    JobSpec {
        kind: JobKind::Scan {
            sources: paths.iter().map(|path| mem(1, path)).collect(),
            archives: false,
            written: None,
        },
        options: JobOptions::default(),
    }
}

/// [`check`] of `sources` wherever they lie; `archives`: their entries one by one too.
pub fn check_of(sources: Vec<VfsPath>, archives: bool) -> JobSpec {
    JobSpec {
        kind: JobKind::Scan {
            sources,
            archives,
            written: None,
        },
        options: JobOptions::default(),
    }
}

/// A queue that asks `scanner`; its files are `odd`'s.
pub fn started(scanner: &Arc<FakeScanner>, odd: &Odd) -> (Harness, Arc<Switch>) {
    started_on(BackendId::Memory(1), scanner, Arc::new(odd.clone()))
}

/// A queue that asks `scanner`, with `files` registered as `id`.
pub fn started_on(
    id: BackendId,
    scanner: &Arc<FakeScanner>,
    files: Arc<dyn Vfs>,
) -> (Harness, Arc<Switch>) {
    let harness = Harness::start();
    harness.queue.register(id, Backend::new(files));
    let switch = Switch::on(Arc::clone(scanner) as Arc<dyn Scanner>);
    harness
        .queue
        .set_scans(Arc::clone(&switch) as Arc<dyn Scans>);
    (harness, switch)
}

/// The report of a finished check.
pub fn report(job: &JobSnapshot) -> &ScanReport {
    match &job.report {
        Some(JobReport::Scanned { report }) => report,
        other => panic!("no report of a virus check: {other:?} of {job:?}"),
    }
}

/// The result of the file named `name`.
pub fn result<'a>(report: &'a ScanReport, name: &str) -> &'a ScanResult {
    let line = report
        .lines
        .iter()
        .find(|line| line.path.path.ends_with(name));
    &line.unwrap_or_else(|| panic!("no line for {name}")).result
}

/// Answers the question about the amount with `load`, and keeps what was asked.
pub fn answering(harness: &Harness, load: bool) -> Arc<Mutex<Vec<ScanVolume>>> {
    let asked: Arc<Mutex<Vec<ScanVolume>>> = Arc::default();
    let kept = Arc::clone(&asked);
    harness.on_event(move |queue, event| {
        if let JobChange::Question {
            question: Question::ScanVolume(volume),
            ..
        } = &event.change
        {
            kept.lock().expect("asked").push(volume.clone());
            let answer = Answer::ScanVolume { load };
            queue.answer(event.job, answer).expect("answered");
        }
    });
    asked
}

/// Waits until `scanner` was handed the content named `name`.
pub async fn asked_about(scanner: &FakeScanner, name: &str) {
    tokio::time::timeout(Duration::from_secs(20), async {
        while !scanner.asked().iter().any(|asked| asked.name == name) {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .expect("the scanner is asked in time");
}
