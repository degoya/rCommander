//! The words of the virus check: a line's result and its detail, the scanner and its signatures,
//! the trial. Every reason and state has its own; none calls a file clean or safe
//! (`scan_tests.rs` holds the four catalogues to it).

use std::time::SystemTime;

use jiff::Timestamp;
use rc_engine::{
    Failure, FoundBy, ScanCounts, ScanLine, ScanReason, ScanReport, ScanResult, ScannerInfo,
};

use rc_vfs::BackendId;

use super::{Fate, Trial};
use crate::{
    format,
    i18n::{counted::Counted, error_text, t},
};

/// "2 findings, 1 file not checked, 97 files without a finding".
pub fn summary(counts: &ScanCounts) -> String {
    Counted::now().scan_summary(counts.found, counts.unchecked, counts.clear)
}

/// A line's result in a word or two.
pub fn result(result: &ScanResult) -> &'static str {
    match result {
        ScanResult::Found { .. } => t!("scan.result.found"),
        ScanResult::Clear => t!("scan.result.clear"),
        ScanResult::Unchecked { .. } => t!("scan.result.unchecked"),
    }
}

/// What there is to say of a result: the finding's name or who reported it, why nobody looked.
pub fn detail(result: &ScanResult) -> String {
    match result {
        ScanResult::Found { name, by } => match (by, name) {
            (FoundBy::Scanner, Some(name)) => name.clone(),
            (FoundBy::Scanner, None) => t!("scan.found.unnamed").to_owned(),
            (FoundBy::Policy, _) => t!("scan.found.policy").to_owned(),
            (FoundBy::ReadBlocked, _) => t!("scan.found.read_blocked").to_owned(),
            (FoundBy::Removed, _) => t!("scan.found.removed").to_owned(),
        },
        ScanResult::Clear => String::new(),
        ScanResult::Unchecked { reason: why } => reason(*why).to_owned(),
    }
}

/// A line's detail; one at an archive's root stands for the entries no listing shows.
pub fn line(line: &ScanLine) -> String {
    let unlisted = matches!(line.path.backend, BackendId::Archive { .. })
        && line.path.path.file_name().is_none();
    let detail = detail(&line.result);
    if unlisted {
        t!("scan.unlisted", reason = detail)
    } else {
        detail
    }
}

/// What became of the file since.
pub fn fate(fate: &Fate) -> String {
    match fate {
        Fate::Trashed => t!("scan.fate.trashed").to_owned(),
        Fate::Changed => t!("scan.fate.changed").to_owned(),
        Fate::Gone => t!("scan.fate.gone").to_owned(),
        Fate::Failed(error) => t!("scan.fate.failed", error = error),
    }
}

/// Why a file was not checked.
pub fn reason(reason: ScanReason) -> &'static str {
    match reason {
        ScanReason::NoScanner => t!("scan.reason.no_scanner"),
        ScanReason::ScannerRefused => t!("scan.reason.scanner_refused"),
        ScanReason::ScannerTimeout => t!("scan.reason.scanner_timeout"),
        ScanReason::ScannerAnswer => t!("scan.reason.scanner_answer"),
        ScanReason::ScannerLimit => t!("scan.reason.scanner_limit"),
        ScanReason::TooLarge => t!("scan.reason.too_large"),
        ScanReason::TooSmall => t!("scan.reason.too_small"),
        ScanReason::Encrypted => t!("scan.reason.encrypted"),
        ScanReason::NotLookedInto => t!("scan.reason.not_looked_into"),
        ScanReason::Changed => t!("scan.reason.changed"),
        ScanReason::Vanished => t!("scan.reason.vanished"),
        ScanReason::Locked => t!("scan.reason.locked"),
        ScanReason::Unreadable => t!("scan.reason.unreadable"),
        ScanReason::Link => t!("scan.reason.link"),
        ScanReason::NotAFile => t!("scan.reason.not_a_file"),
        ScanReason::CloudOnly => t!("scan.reason.cloud_only"),
        ScanReason::KeptFromAgents => t!("scan.reason.kept_from_agents"),
        ScanReason::Cancelled => t!("scan.reason.cancelled"),
        ScanReason::SwitchedOff => t!("scan.reason.switched_off"),
    }
}

/// A check that did not start, and why the scanner could not be asked.
pub fn not_started(why: ScanReason) -> String {
    t!("scan.not_started", reason = reason(why))
}

/// The check after unpacking or copying did not take place, and why.
pub fn new_files_unchecked(failure: &Failure) -> String {
    let why = failure
        .reason
        .map_or_else(|| error_text(&failure.code), |why| reason(why).to_owned());
    t!("scan.new_files_unchecked", reason = why)
}

/// The scanner by its name, or as "the virus scanner".
fn name(scanner: Option<&ScannerInfo>) -> &str {
    scanner.map_or(t!("scan.the_scanner"), |scanner| scanner.name.as_str())
}

/// The scanner, its version and its signatures in one line; a second one when they are old.
pub fn scanner(scanner: Option<&ScannerInfo>, now: SystemTime) -> Vec<String> {
    let Some(info) = scanner else {
        return vec![t!("scan.scanner_none").to_owned()];
    };
    let named = match &info.version {
        Some(version) => format!("{} {version}", info.name),
        None => info.name.clone(),
    };
    let mut line = vec![t!("scan.scanner", scanner = named)];
    let mut old = false;
    match &info.signatures {
        Some(signatures) => {
            old = signatures.outdated(now);
            let number = &signatures.number;
            let built = signatures
                .built
                .and_then(|built| Timestamp::from_second(built).ok());
            line.push(match built {
                Some(built) => t!(
                    "scan.signatures_dated",
                    number = number,
                    date = format::day(built)
                ),
                None => t!("scan.signatures", number = number),
            });
        }
        None => line.push(t!("scan.signatures_unknown").to_owned()),
    }
    let mut lines = vec![line.join(" - ")];
    if old {
        lines.push(t!("scan.signatures_old").to_owned());
    }
    lines
}

/// What has to be said under the counts: why the check ended early, what "no finding" means,
/// where the scanner is silent, what is known by its size alone.
pub fn notes(report: &ScanReport) -> Vec<String> {
    let scanner = report.scanner.as_ref();
    let mut notes = Vec::new();
    if let Some(stopped) = report.stopped {
        notes.push(t!("scan.stopped", reason = reason(stopped)));
    }
    if report.counts.clear > 0 {
        notes.push(t!("scan.clear_means", scanner = name(scanner)));
    }
    if scanner.is_some_and(|scanner| scanner.silent_limits) {
        notes.push(t!("scan.silent_limits", scanner = name(scanner)));
    }
    if report.size_only {
        notes.push(t!("scan.size_only").to_owned());
    }
    if report.omitted > 0 {
        notes.push(t!("scan.omitted", count = format::count(report.omitted)));
    }
    notes
}

/// Where the trial of the scanner stands, and whether that is bad news.
pub fn trial(trial: &Trial) -> (String, bool) {
    let failed = |reason: String| (t!("scan.trial.failed", reason = reason), true);
    match trial {
        Trial::Untried => (t!("scan.trial.untried").to_owned(), false),
        Trial::Running => (t!("scan.trial.running").to_owned(), false),
        Trial::Refused(code) => failed(error_text(code)),
        Trial::Done(test) => match (test.trial, test.reason) {
            (Some(trial), _) => {
                let date = i64::try_from(trial.at)
                    .ok()
                    .and_then(|at| Timestamp::from_second(at).ok())
                    .map(format::instant)
                    .unwrap_or_default();
                if trial.detects {
                    (t!("scan.trial.detects", date = date), false)
                } else {
                    (t!("scan.trial.misses", date = date), true)
                }
            }
            (None, Some(why)) => failed(reason(why).to_owned()),
            (None, None) => (t!("scan.trial.untried").to_owned(), false),
        },
    }
}
