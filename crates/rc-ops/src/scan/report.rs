//! What a virus check found out: the counts over every file and the lines that are kept.

use std::time::SystemTime;

use rc_scan::{Info, Reason, Scanned};
use rc_vfs::{BackendId, VfsPath};
use serde::{Deserialize, Serialize};

use crate::MAX_REPORT_LINES;

/// The result of a virus check ([`crate::JobKind::Scan`]), also of one that was cancelled: what was
/// done stays, the rest is counted as not checked.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanReport {
    /// The scanner that was asked, with the state of its signatures and what is known of its
    /// limits; `None` where the check ended before one was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scanner: Option<Info>,
    /// What the scanner made of the test pattern when a person last tried it; `None`: not tried
    /// since the program started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trial: Option<ScannerTrial>,
    /// Over every file, those without a line too.
    pub counts: ScanCounts,
    /// At most [`MAX_REPORT_LINES`]: the findings, then what was not checked, then the rest, each
    /// in the order of the check.
    pub lines: Vec<ScanLine>,
    /// Files that were counted but have no line.
    #[serde(default)]
    pub omitted: u64,
    /// The file system tells no modification time of some file: that it did not change while it
    /// was checked is known by its size alone.
    #[serde(default)]
    pub size_only: bool,
    /// Why the check ended before its last file: `cancelled` or `switched_off`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<Reason>,
}

/// How many files have which result.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanCounts {
    pub found: u64,
    /// The scanner reported nothing. No promise that these files are harmless.
    pub clear: u64,
    /// The sum of `reasons`.
    pub unchecked: u64,
    /// Why files were not checked, each reason once, in the order they came up.
    pub reasons: Vec<ReasonCount>,
}

/// How many files were not checked for one reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReasonCount {
    pub reason: Reason,
    pub files: u64,
}

impl ScanCounts {
    /// Every file counted.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.found + self.clear + self.unchecked
    }

    /// The files not checked for `reason`.
    #[must_use]
    pub fn of(&self, reason: Reason) -> u64 {
        self.reasons
            .iter()
            .find(|count| count.reason == reason)
            .map_or(0, |count| count.files)
    }

    fn unchecked(&mut self, reason: Reason, files: u64) {
        if files == 0 {
            return;
        }
        self.unchecked += files;
        match self.reasons.iter_mut().find(|had| had.reason == reason) {
            Some(had) => had.files += files,
            None => self.reasons.push(ReasonCount { reason, files }),
        }
    }
}

/// One file of the report, with the size and time it had when it was checked: whoever acts on the
/// line later compares them first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanLine {
    pub path: VfsPath,
    pub size: u64,
    pub modified: Option<SystemTime>,
    #[serde(flatten)]
    pub result: ScanResult,
}

/// What is known about one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum ScanResult {
    /// Something was reported.
    Found {
        /// What the scanner calls it; `None` where nobody names it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        by: FoundBy,
    },
    /// The scanner looked at the whole file and reported nothing. No promise that it is harmless.
    Clear,
    /// Nobody knows.
    Unchecked { reason: Reason },
}

/// Who reported a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FoundBy {
    /// The scanner, asked about the content.
    Scanner,
    /// A rule of the administrator, not a detection.
    Policy,
    /// The computer's virus protection refused to let the file be read.
    ReadBlocked,
    /// The computer's virus protection removed the file while it was read.
    Removed,
}

impl From<Scanned> for ScanResult {
    fn from(scanned: Scanned) -> Self {
        match scanned {
            Scanned::Clear => Self::Clear,
            Scanned::Found { name, policy } => Self::Found {
                name,
                by: if policy {
                    FoundBy::Policy
                } else {
                    FoundBy::Scanner
                },
            },
            Scanned::Unchecked(reason) => Self::Unchecked { reason },
        }
    }
}

impl From<Reason> for ScanResult {
    fn from(reason: Reason) -> Self {
        Self::Unchecked { reason }
    }
}

/// What a scanner made of the harmless test pattern and of a harmless text, when a person tried it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScannerTrial {
    /// In seconds since 1970.
    pub at: u64,
    /// It reported the pattern and not the text. Neither one that reports nothing nor one that
    /// reports everything detects anything.
    pub detects: bool,
}

/// The path as its own file system writes it. On Windows a name is joined with a backslash, also
/// under a folder of a server or of an archive, whose paths have slashes.
fn slashed(path: &mut VfsPath) {
    if !cfg!(windows) || path.backend == BackendId::Local {
        return;
    }
    path.path = path.path.to_string_lossy().replace('\\', "/").into();
    if let BackendId::Archive { outer, .. } = &mut path.backend {
        slashed(outer);
    }
}

/// A report while the check runs: each kind of line in a list of its own, so the findings are kept
/// whatever came before them.
#[derive(Default)]
pub(super) struct Tally {
    pub(super) scanner: Option<Info>,
    pub(super) trial: Option<ScannerTrial>,
    pub(super) size_only: bool,
    /// The files known so far, done or not.
    pub(super) known: u64,
    counts: ScanCounts,
    found: Vec<ScanLine>,
    unchecked: Vec<ScanLine>,
    clear: Vec<ScanLine>,
}

impl Tally {
    /// An empty one that names the last trial of the scanner.
    pub(super) fn new(trial: Option<ScannerTrial>) -> Self {
        Self {
            trial,
            ..Self::default()
        }
    }

    pub(super) fn add(&mut self, mut line: ScanLine) {
        slashed(&mut line.path);
        let list = match &line.result {
            ScanResult::Found { .. } => {
                self.counts.found += 1;
                &mut self.found
            }
            ScanResult::Clear => {
                self.counts.clear += 1;
                &mut self.clear
            }
            ScanResult::Unchecked { reason } => {
                self.counts.unchecked(*reason, 1);
                &mut self.unchecked
            }
        };
        if list.len() < MAX_REPORT_LINES {
            list.push(line);
        }
    }

    /// Counts `files` files as not checked, without a line for each.
    pub(super) fn count(&mut self, reason: Reason, files: u64) {
        self.counts.unchecked(reason, files);
    }

    /// The report; with `stopped` the files not done count as not checked for that reason.
    pub(super) fn finish(mut self, stopped: Option<Reason>) -> ScanReport {
        if let Some(reason) = stopped {
            let left = self.known.saturating_sub(self.counts.total());
            self.counts.unchecked(reason, left);
        }
        let mut lines = self.found;
        lines.append(&mut self.unchecked);
        lines.append(&mut self.clear);
        lines.truncate(MAX_REPORT_LINES);
        ScanReport {
            scanner: self.scanner,
            trial: self.trial,
            omitted: self.counts.total().saturating_sub(lines.len() as u64),
            counts: self.counts,
            lines,
            size_only: self.size_only,
            stopped,
        }
    }
}

#[cfg(test)]
#[path = "report_tests.rs"]
mod tests;
