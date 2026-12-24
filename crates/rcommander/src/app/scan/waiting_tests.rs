//! A finished check's results are not lost to a dialog, to other results or to missed events.

use std::path::Path;

use rc_engine::{
    Command, Failure, JobId, JobKind, JobOptions, JobReport, JobSnapshot, JobState, Outcome,
    PanelId, ReasonCount, ScanReason, ScanReport, TransferRequest,
};
use rc_ops::WrittenFiles;
use rc_vfs::VfsPath;

use super::super::{ScanMsg, results_tests::report, texts, wrap};
use crate::app::harness::Harness;

/// The finished job `id` of a check of `root` with `report`, by a person or an agent: the snapshot
/// of a real copy made into one, as no scanner is asked here.
async fn ended(
    harness: &Harness,
    root: &Path,
    id: JobId,
    report: ScanReport,
    agent: bool,
) -> JobSnapshot {
    let name = format!("copied{id}.txt");
    std::fs::write(root.join(&name), b"abc").expect("write");
    let copy = Command::OpsCopy(TransferRequest {
        panel: Some(PanelId::Left),
        sources: vec![name],
        target: Some(root.join("out").to_string_lossy().into_owned()),
        options: JobOptions::default(),
        rename_mask: None,
    });
    let engine = harness.app.engine().clone();
    let Ok(Outcome::Job(job)) = engine.dispatch(copy).await else {
        panic!("a job");
    };
    let mut job = engine.ops().wait(job.id).await.expect("known");
    job.id = id;
    job.state = JobState::Completed;
    job.kind = JobKind::Scan {
        sources: vec![VfsPath::local(root)],
        archives: false,
        written: None,
    };
    job.options.read_guarded = agent;
    job.report = Some(JobReport::Scanned {
        report: Box::new(report),
    });
    job
}

fn shown(harness: &Harness) -> Option<(JobId, usize)> {
    let open = harness.app.tools.scan.results.as_ref()?;
    Some((open.job, open.more))
}

/// Over an open dialog the status line has the counts and no window takes the keys; the report
/// waits and opens once the dialog closes.
#[tokio::test]
async fn results_wait_for_the_dialog_to_close() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::with_db(root.path()).await;
    harness.app.open_quick_connect();
    let _ = harness.app.show_scan_report(7, report(root.path(), 2, 1));
    harness.app.show_waiting_scan();
    assert_eq!(shown(&harness), None);
    let line = harness.app.info.clone().expect("a line");
    assert!(line.contains("2 findings"), "{line}");
    harness.press("Escape").await;
    assert!(harness.app.quick.is_none(), "the dialog closed");
    assert_eq!(shown(&harness), Some((7, 0)));
    harness.press("Escape").await;
    assert_eq!(shown(&harness), None, "shown once");
}

/// Several finished checks come one after the other, in the order they ended, and an open window
/// is not replaced: it says how many follow.
#[tokio::test]
async fn several_results_come_one_after_the_other() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::with_db(root.path()).await;
    let _ = harness.app.show_scan_report(1, report(root.path(), 1, 0));
    let _ = harness.app.show_scan_report(2, report(root.path(), 2, 0));
    let _ = harness.app.show_scan_report(3, report(root.path(), 3, 0));
    for expected in [(1, 2), (2, 1), (3, 0)] {
        assert_eq!(shown(&harness), Some(expected));
        harness.send(wrap(ScanMsg::Close)).await;
    }
    assert_eq!(shown(&harness), None);
}

/// A check cancelled before its first answer opens no window, now or later; one with an answer
/// does.
#[tokio::test]
async fn a_check_cancelled_at_once_only_fills_the_line() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::with_db(root.path()).await;
    for (clear, opens) in [(0, false), (1, true)] {
        let mut cancelled = report(root.path(), 0, clear);
        cancelled.stopped = Some(ScanReason::Cancelled);
        harness.app.info = None;
        let _ = harness.app.show_scan_report(7, cancelled);
        harness.app.show_waiting_scan();
        assert_eq!(shown(&harness).is_some(), opens);
        assert_eq!(harness.app.info.is_some(), !opens);
    }
}

/// An agent's check opens nothing, whatever it found; the status line has its counts.
#[tokio::test]
async fn an_agents_check_only_fills_the_line() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::with_db(root.path()).await;
    let job = ended(&harness, root.path(), 901, report(root.path(), 2, 0), true).await;
    let _ = harness.app.check_ended(job);
    harness.app.show_waiting_scan();
    assert_eq!(shown(&harness), None);
    let line = harness.app.info.clone().expect("a line");
    assert!(line.contains("2 findings"), "{line}");
}

/// After missed events the ends nobody heard are told from the queue, each once: the late event
/// opens nothing again.
#[tokio::test]
async fn an_unheard_end_is_caught_up_once() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::with_db(root.path()).await;
    let job = ended(&harness, root.path(), 901, report(root.path(), 1, 0), false).await;
    let mut running = job.clone();
    running.id = 902;
    running.state = JobState::Running;
    let _ = harness.app.catch_up_checks(vec![running, job.clone()]);
    assert_eq!(shown(&harness), Some((901, 0)));
    harness.press("Escape").await;
    let _ = harness.app.check_ended(job.clone());
    let _ = harness.app.catch_up_checks(vec![job]);
    harness.app.show_waiting_scan();
    assert_eq!(shown(&harness), None);
}

/// Makes `job` the check after unpacking or copying one file.
fn of_new_files(job: &mut JobSnapshot) {
    if let JobKind::Scan { written, .. } = &mut job.kind {
        *written = Some(WrittenFiles::default());
    }
}

/// The check after unpacking or copying shows its list for a finding and for a file nobody looked
/// at, waiting like any other; without either, or ended before, the status line has its counts.
#[tokio::test]
async fn a_check_of_new_files_shows_only_what_needs_a_look() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::with_db(root.path()).await;
    let all_clear = || {
        let mut clear = report(root.path(), 0, 3);
        clear.lines.remove(0);
        clear.counts.unchecked = 0;
        clear
    };
    let ended_early = || {
        let mut ended = report(root.path(), 0, 3);
        ended.stopped = Some(ScanReason::SwitchedOff);
        ended
    };
    // One tiny file, and `others` files nobody looked at for another reason.
    let tiny = |findings, others: u64| {
        let mut tiny = report(root.path(), findings, 3);
        tiny.counts.unchecked = 1 + others;
        tiny.counts.reasons = vec![ReasonCount {
            reason: ScanReason::TooSmall,
            files: 1,
        }];
        tiny
    };
    let reports = [
        (tiny(0, 0), false),
        (tiny(0, 1), true),
        (tiny(1, 0), true),
        (report(root.path(), 1, 0), true),
        (report(root.path(), 0, 3), true),
        (all_clear(), false),
        (ended_early(), false),
    ];
    for (id, (report, opens)) in (901..).zip(reports) {
        let mut job = ended(&harness, root.path(), id, report, false).await;
        of_new_files(&mut job);
        harness.app.info = None;
        let _ = harness.app.check_ended(job);
        assert_eq!(shown(&harness).is_some(), opens, "{id}");
        assert_eq!(harness.app.info.is_some(), !opens, "{id}");
        harness.send(wrap(ScanMsg::Close)).await;
    }
    // A person who asked for the check sees the tiny ones too.
    let by_hand = ended(&harness, root.path(), 950, tiny(0, 0), false).await;
    let _ = harness.app.check_ended(by_hand);
    assert_eq!(shown(&harness), Some((950, 0)));
}

/// After an agent's copy or unpacking only a finding opens the list, behind an open dialog like any
/// other; the check the agent asked for itself opens nothing.
#[tokio::test]
async fn a_finding_after_an_agents_copy_is_shown() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::with_db(root.path()).await;
    let mut unchecked = ended(&harness, root.path(), 901, report(root.path(), 0, 3), true).await;
    of_new_files(&mut unchecked);
    harness.app.info = None;
    let _ = harness.app.check_ended(unchecked);
    assert_eq!(shown(&harness), None, "nothing found");
    assert!(harness.app.info.is_some());

    let asked = ended(&harness, root.path(), 902, report(root.path(), 1, 0), true).await;
    let _ = harness.app.check_ended(asked);
    assert_eq!(shown(&harness), None, "the agent's own check");

    let mut found = ended(&harness, root.path(), 903, report(root.path(), 1, 0), true).await;
    of_new_files(&mut found);
    harness.app.open_quick_connect();
    let _ = harness.app.check_ended(found);
    assert_eq!(shown(&harness), None, "the dialog comes first");
    harness.press("Escape").await;
    harness.app.show_waiting_scan();
    assert_eq!(shown(&harness), Some((903, 0)));
}

/// Without a scanner the check after a copy leaves one line with the reason and no window.
#[tokio::test]
async fn new_files_without_a_scanner_leave_a_line() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = Harness::with_db(root.path()).await;
    let mut job = ended(&harness, root.path(), 901, report(root.path(), 0, 0), false).await;
    of_new_files(&mut job);
    job.state = JobState::Failed;
    job.report = None;
    job.failures.push(Failure {
        path: VfsPath::local(root.path()),
        code: "scan_no_scanner".into(),
        message: String::new(),
        target: None,
        said: None,
        reason: Some(ScanReason::NoScanner),
    });
    harness.app.info = None;
    let _ = harness.app.check_ended(job);
    assert_eq!(shown(&harness), None);
    let line = harness.app.info.clone().expect("a line");
    assert!(
        line.contains(texts::reason(ScanReason::NoScanner)),
        "{line}"
    );
}
