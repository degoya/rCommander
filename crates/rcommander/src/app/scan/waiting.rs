//! The results that wait their turn (RC-130-64). Results open no window over a dialog and replace
//! no window that is open: until then the status line has the counts, and the report waits here
//! and is shown once nothing is in its way - several one after the other, in the order the checks
//! ended. So no finding goes unseen because something else was open.

use std::collections::{BTreeSet, VecDeque};

use rc_engine::{JobId, JobKind, JobReport, JobSnapshot, ScanReason, ScanReport};

use super::{ResultsWindow, texts};
use crate::{
    app::{App, Effect, dialog_windows::DialogWindow},
    i18n::t,
};

/// How many ended checks are remembered as told; the queue keeps fewer finished jobs.
const TOLD: usize = 512;

/// The finished checks the window has not shown yet, and those it has heard of.
#[derive(Debug, Default)]
pub struct Waiting {
    reports: VecDeque<(JobId, ScanReport)>,
    told: BTreeSet<JobId>,
    /// The rows the closed window had room for: the next results come into the same window, which
    /// says its height only when that changes.
    page: Option<usize>,
}

impl Waiting {
    /// The results window closed with `page` rows.
    pub(super) fn closed(&mut self, page: usize) {
        self.page = Some(page);
    }

    /// Whether the end of the check `job` is news: `false` for an event that comes after
    /// [`App::resync_scans`] told it.
    fn tell(&mut self, job: JobId) -> bool {
        let news = self.told.insert(job);
        if self.told.len() > TOLD {
            self.told.pop_first();
        }
        news
    }
}

/// Whether a check nobody asked for has to show its list: a finding, or a file nobody looked at -
/// but not those left out because the check was ended, and not the empty and tiny ones every
/// second archive holds.
fn tells(report: &ScanReport) -> bool {
    let counts = &report.counts;
    let unchecked = counts.unchecked > counts.of(ScanReason::TooSmall);
    counts.found > 0 || (unchecked && report.stopped.is_none())
}

impl App {
    /// A check has ended. One a person started shows its results, one after unpacking or copying
    /// (RC-130-66) only where there is something to look at, and after an agent's copy only for a
    /// finding. A check an agent asked for answers the agent and opens no window under a person's
    /// hands; the status line has its counts.
    pub(super) fn check_ended(&mut self, job: JobSnapshot) -> Vec<Effect> {
        if !self.tools.scan.waiting.tell(job.id) {
            return Vec::new();
        }
        let after = matches!(
            job.kind,
            JobKind::Scan {
                written: Some(_),
                ..
            }
        );
        let Some(JobReport::Scanned { report }) = job.report else {
            // Nobody waits for a check that began by itself: the line alone says that it did not.
            if let (true, Some(failure)) = (after, job.failures.last()) {
                self.info = Some(texts::new_files_unchecked(failure));
            }
            return Vec::new();
        };
        let agents = job.options.read_guarded;
        let opens = match (after, agents) {
            (true, true) => report.counts.found > 0,
            (true, false) => tells(&report),
            (false, _) => !agents,
        };
        if !opens {
            self.say_scan_counts(&report);
            return Vec::new();
        }
        self.show_scan_report(job.id, *report)
    }

    /// The results of the check `job`: in the window, or in the status line while the report
    /// waits for an open dialog or an earlier check's results. A check cancelled before its first
    /// answer has the line alone.
    pub(in crate::app) fn show_scan_report(
        &mut self,
        job: JobId,
        report: ScanReport,
    ) -> Vec<Effect> {
        // Cancelled before the first answer: a list of what nobody looked at tells nothing more.
        let nothing = report.stopped == Some(ScanReason::Cancelled)
            && report.counts.found + report.counts.clear == 0;
        if nothing {
            self.say_scan_counts(&report);
            return Vec::new();
        }
        let covered = self.dialog_open();
        if !covered && self.tools.scan.results.is_none() {
            self.tools.scan.results = Some(ResultsWindow::new(job, report));
            return Vec::new();
        }
        self.say_scan_counts(&report);
        self.tools.scan.waiting.reports.push_back((job, report));
        self.count_waiting_scans();
        if covered {
            return Vec::new();
        }
        // An earlier check's results are open behind the main window: they say that more follow.
        self.dialog_window_front(DialogWindow::Scan)
    }

    /// The next waiting results, once no dialog and no results are open. Asked after every
    /// message, so it does nothing else while none wait.
    pub(in crate::app) fn show_waiting_scan(&mut self) {
        if self.tools.scan.waiting.reports.is_empty()
            || self.tools.scan.results.is_some()
            || self.dialog_open()
        {
            return;
        }
        if let Some((job, report)) = self.tools.scan.waiting.reports.pop_front() {
            let page = self.tools.scan.waiting.page;
            let mut next = ResultsWindow::new(job, report);
            if let Some(page) = page {
                let rows = next.rows();
                next.list.set_page(page, rows);
            }
            self.tools.scan.results = Some(next);
            self.count_waiting_scans();
        }
    }

    /// The counts of a finished check in the status line.
    fn say_scan_counts(&mut self, report: &ScanReport) {
        self.info = Some(t!("scan.finished", result = texts::summary(&report.counts)));
    }

    fn count_waiting_scans(&mut self) {
        let more = self.tools.scan.waiting.reports.len();
        if let Some(open) = self.tools.scan.results.as_mut() {
            open.more = more;
        }
    }

    /// After missed events: the checks that ended unheard, those the window does not follow in a
    /// progress window too.
    pub(in crate::app) fn resync_scans(&mut self) -> Vec<Effect> {
        let jobs = self.engine.ops().jobs();
        self.catch_up_checks(jobs)
    }

    /// The ends of the checks among `jobs` that nobody has told yet.
    fn catch_up_checks(&mut self, jobs: Vec<JobSnapshot>) -> Vec<Effect> {
        jobs.into_iter()
            .filter(|job| job.state.is_finished() && matches!(job.kind, JobKind::Scan { .. }))
            .flat_map(|job| self.check_ended(job))
            .collect()
    }
}

#[cfg(test)]
#[path = "waiting_tests.rs"]
mod tests;
