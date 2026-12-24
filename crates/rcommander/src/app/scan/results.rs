//! The results window of the virus check: what a finished check found out and its keys; its
//! actions are `actions.rs`. It is modeless like the disk-usage window and stays with all of them
//! when the check is switched off meanwhile.
//!
//! The report's lines come sorted - findings, not checked, no finding -, so the filter that hides
//! the last kind is a shorter list and no copy; only the rows in sight are drawn. The recycle bin
//! takes the marked rows: each file is looked at again first, and one whose size or time is not
//! what it was in the check stays.

use std::collections::{BTreeSet, HashMap};

use rc_engine::{Chord, DeleteMode, JobId, JobKind, JobState, ScanLine, ScanReport, ScanResult};
use rc_vfs::VfsPath;

use super::ScanMsg;
use crate::{
    app::{App, Effect, Message, field_walk, list_window::ListWindow},
    i18n::{error_text, t},
};

/// The rows the list shows until it knows its height.
const ROWS: usize = 12;
/// The path field of "Save report...".
pub const PATH_FIELD: &str = "rcommander.scan.report";

/// What became of a file since the check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fate {
    Trashed,
    /// It is not the file that was checked: it stays.
    Changed,
    Gone,
    /// The recycle bin did not take it, with the error's text.
    Failed(String),
}

/// How a marked file compares with its line, looked at right before it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    Same,
    Changed,
    Gone,
    Failed(&'static str),
}

/// What the window asks under its list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// Whether the marked files go into the recycle bin.
    Trash,
    /// Where the report goes: the path typed.
    Save(String),
}

/// The open window.
#[derive(Debug)]
pub struct ResultsWindow {
    pub job: JobId,
    pub report: ScanReport,
    pub list: ListWindow,
    pub hide_clear: bool,
    /// The marked lines, by their place in the report.
    pub marked: BTreeSet<usize>,
    pub fates: HashMap<usize, Fate>,
    pub ask: Option<Ask>,
    /// The marked files are being looked at again.
    pub looking: bool,
    /// The last action's line, and whether it is an error.
    pub note: Option<(String, bool)>,
    /// How many finished checks wait until this window closes (`waiting.rs`).
    pub more: usize,
    /// The lines before the first one without a finding.
    telling: usize,
    by_path: HashMap<VfsPath, usize>,
    /// A marked file has no recycle bin: on a server, in an archive, on a drive without one.
    pub binless: bool,
    /// The folders asked for theirs, so that a mark asks a drive once.
    pub(super) bins: HashMap<Option<VfsPath>, bool>,
}

impl ResultsWindow {
    pub fn new(job: JobId, report: ScanReport) -> Self {
        let telling = report
            .lines
            .iter()
            .position(|line| line.result == ScanResult::Clear)
            .unwrap_or(report.lines.len());
        let by_path = report
            .lines
            .iter()
            .enumerate()
            .map(|(at, line)| (line.path.clone(), at))
            .collect();
        Self {
            job,
            report,
            list: ListWindow::new(ROWS),
            hide_clear: false,
            marked: BTreeSet::new(),
            fates: HashMap::new(),
            ask: None,
            looking: false,
            note: None,
            more: 0,
            telling,
            by_path,
            binless: false,
            bins: HashMap::new(),
        }
    }

    /// How many rows the list has with its filter.
    pub fn rows(&self) -> usize {
        if self.hide_clear {
            self.telling
        } else {
            self.report.lines.len()
        }
    }

    /// The line under the cursor.
    pub fn current(&self) -> Option<&ScanLine> {
        let at = self.list.cursor();
        self.report.lines.get(at).filter(|_| at < self.rows())
    }

    /// A row marked or no longer; one whose file is in the recycle bin or gone takes no mark.
    fn mark(&mut self, at: usize) {
        if at >= self.rows() || matches!(self.fates.get(&at), Some(Fate::Trashed | Fate::Gone)) {
            return;
        }
        if !self.marked.remove(&at) {
            self.marked.insert(at);
        }
    }

    /// Whether the recycle bin takes what is marked.
    pub fn trash_ready(&self) -> bool {
        !self.marked.is_empty() && !self.looking && !self.binless
    }

    pub(super) fn marked_lines(&self) -> impl Iterator<Item = (usize, &ScanLine)> {
        self.marked
            .iter()
            .filter_map(|at| Some((*at, self.report.lines.get(*at)?)))
    }
}

impl App {
    /// A job of the queue ended: a check a person started shows its results, and a delete says in
    /// the open window what became of its files. Called once the progress window has let go.
    pub(in crate::app) fn scan_job_ended(&mut self, job: JobId) -> Vec<Effect> {
        let Ok(snapshot) = self.engine.ops().job(job) else {
            return Vec::new();
        };
        match &snapshot.kind {
            JobKind::Scan { .. } => self.check_ended(snapshot),
            JobKind::Delete { sources, mode } => {
                let (sources, mode) = (sources.clone(), *mode);
                if let Some(open) = self.tools.scan.results.as_mut() {
                    let failed = |path: &VfsPath| {
                        let failure = snapshot.failures.iter().find(|each| each.path == *path);
                        failure.map(|failure| Fate::Failed(error_text(&failure.code)))
                    };
                    let done = snapshot.state == JobState::Completed && snapshot.skipped == 0;
                    let gone = match mode {
                        DeleteMode::Trash => Fate::Trashed,
                        DeleteMode::Permanent => Fate::Gone,
                    };
                    for source in &sources {
                        let Some(at) = open.by_path.get(source) else {
                            continue;
                        };
                        if let Some(fate) = failed(source).or_else(|| done.then(|| gone.clone())) {
                            open.marked.remove(at);
                            open.fates.insert(*at, fate);
                        }
                    }
                }
                self.scan_marks_changed();
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn on_scan_results(&mut self, message: ScanMsg) -> Vec<Effect> {
        let Some(open) = self.tools.scan.results.as_mut() else {
            return Vec::new();
        };
        let rows = open.rows();
        match message {
            ScanMsg::Click(at) => open.list.point_at(at, rows),
            ScanMsg::Mark(at) => {
                open.list.point_at(at, rows);
                open.mark(at);
                self.scan_marks_changed();
            }
            ScanMsg::Open(at) => {
                open.list.point_at(at, rows);
                return self.scan_goto();
            }
            ScanMsg::Scroll(by) => open.list.scroll(by, rows),
            ScanMsg::Viewport(page) => open.list.set_page(page, rows),
            ScanMsg::HideClear(on) => {
                open.hide_clear = on;
                // A mark nobody sees would go into the recycle bin unseen.
                let rows = open.rows();
                open.marked.retain(|at| *at < rows);
                open.list
                    .set_cursor(open.list.cursor().min(rows.saturating_sub(1)));
                open.list.fit(open.list.page(), rows);
                self.scan_marks_changed();
            }
            ScanMsg::GoTo => return self.scan_goto(),
            ScanMsg::AskTrash => {
                open.note = None;
                if open.trash_ready() {
                    open.ask = Some(Ask::Trash);
                }
            }
            ScanMsg::Trash => return self.look_again(),
            ScanMsg::Looked(job, looks) => return self.trash_the_same(job, looks),
            ScanMsg::AskSave => {
                open.note = None;
                open.ask = Some(Ask::Save(String::new()));
                return vec![Effect::FocusHere(PATH_FIELD)];
            }
            ScanMsg::SavePath(path) => {
                if let Some(Ask::Save(typed)) = &mut open.ask {
                    *typed = path;
                }
            }
            ScanMsg::Save => return self.save_scan_report(),
            ScanMsg::Saved(Ok(path)) => {
                open.ask = None;
                open.note = Some((t!("scan.saved", path = path), false));
            }
            ScanMsg::Saved(Err(code)) => open.note = Some((error_text(code), true)),
            ScanMsg::Dismiss => {
                open.ask = None;
                open.note = None;
            }
            ScanMsg::Close => {
                let page = open.list.page();
                self.tools.scan.results = None;
                self.tools.scan.waiting.closed(page);
            }
            // The switch, the trial and the start dialog: `mod.rs`, `start.rs`.
            _ => {}
        }
        Vec::new()
    }

    /// While the window has the keyboard it takes the keys and clicks that reach it.
    pub(in crate::app) fn scan_intercept(&mut self, message: &Message) -> Option<Vec<Effect>> {
        self.tools.scan.results.as_ref()?;
        match message {
            Message::Key(chord) => Some(self.scan_results_key(chord, false)),
            Message::KeyCaptured(chord) => Some(self.scan_results_key(chord, true)),
            Message::Press => Some(Vec::new()),
            _ => None,
        }
    }

    /// The arrows move in the list, Space marks, Enter goes to the file, Escape leaves the
    /// question or closes.
    fn scan_results_key(&mut self, chord: &Chord, captured: bool) -> Vec<Effect> {
        if !captured && let Some(effects) = field_walk::walk_key(chord) {
            return effects;
        }
        let Some(open) = self.tools.scan.results.as_mut() else {
            return Vec::new();
        };
        if !chord.is_plain() {
            return Vec::new();
        }
        let rows = open.rows();
        let page = open.list.page() as isize - 1;
        match chord.key.as_str() {
            "Escape" if open.ask.is_some() => return self.on_scan_results(ScanMsg::Dismiss),
            "Escape" => return self.on_scan_results(ScanMsg::Close),
            _ if captured => {}
            "Enter" => match open.ask {
                None => return self.scan_goto(),
                // The recycle bin waits for its button.
                Some(Ask::Trash) => {}
                Some(Ask::Save(_)) => return self.save_scan_report(),
            },
            "Space" => {
                let at = open.list.cursor();
                open.mark(at);
                open.list.step(1, rows);
                self.scan_marks_changed();
            }
            "ArrowUp" => open.list.step(-1, rows),
            "ArrowDown" => open.list.step(1, rows),
            "PageUp" => open.list.step(-page, rows),
            "PageDown" => open.list.step(page, rows),
            "Home" => open.list.step(isize::MIN, rows),
            "End" => open.list.step(isize::MAX, rows),
            _ => {}
        }
        Vec::new()
    }
}
