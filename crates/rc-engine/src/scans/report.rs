//! The report of a virus check as a text file.

use std::{fmt::Write as _, time::SystemTime};

use jiff::{Timestamp, tz::TimeZone};
use rc_ops::{FoundBy, ScanLine, ScanReport, ScanResult};

use crate::archives::shown_path;

/// `report` as text: the scanner with its signatures and the trial, the counts, then a line for
/// every file kept in it. In English with the fixed codes of the reasons, as `ops.list` has them,
/// so that two reports compare whatever language the window shows. Never a file's content.
pub(crate) fn report_text(report: &ScanReport) -> String {
    let mut text = String::from("rCommander virus check\n\n");
    head(&mut text, report);
    text.push('\n');
    counts(&mut text, report);
    if !report.lines.is_empty() {
        text.push('\n');
    }
    for line in &report.lines {
        file(&mut text, line);
    }
    if report.omitted > 0 {
        put(
            &mut text,
            format_args!("\n{} more files have no line here", report.omitted),
        );
    }
    text
}

/// Writing to a `String` does not fail.
fn put(text: &mut String, line: std::fmt::Arguments<'_>) {
    let _ = writeln!(text, "{line}");
}

fn head(text: &mut String, report: &ScanReport) {
    match &report.scanner {
        Some(scanner) => {
            let version = scanner.version.as_deref().unwrap_or("version not known");
            put(
                text,
                format_args!("Scanner: {}, {}", plain(&scanner.name), plain(version)),
            );
            match &scanner.signatures {
                Some(signatures) => {
                    let built = signatures
                        .built
                        .and_then(|built| Timestamp::from_second(built).ok())
                        .map_or_else(|| "date not known".to_owned(), date);
                    put(
                        text,
                        format_args!("Signatures: {}, {built}", plain(&signatures.number)),
                    );
                }
                None => put(text, format_args!("Signatures: not known")),
            }
            put(
                text,
                format_args!("Largest file checked: {} bytes", scanner.limit),
            );
            if scanner.silent_limits {
                put(
                    text,
                    format_args!(
                        "The scanner may leave out parts of large files or archives without saying so"
                    ),
                );
            }
        }
        None => put(text, format_args!("Scanner: none was asked")),
    }
    match report.trial {
        Some(trial) => {
            let at = i64::try_from(trial.at)
                .ok()
                .and_then(|at| Timestamp::from_second(at).ok())
                .map_or_else(String::new, |at| format!(" ({})", date(at)));
            let shown = if trial.detects {
                "reports the test file"
            } else {
                "does not tell the test file from a harmless text"
            };
            put(text, format_args!("Scanner tried: {shown}{at}"));
        }
        None => put(text, format_args!("Scanner tried: no")),
    }
}

fn counts(text: &mut String, report: &ScanReport) {
    let counts = &report.counts;
    put(text, format_args!("Files: {}", counts.total()));
    put(text, format_args!("Findings: {}", counts.found));
    put(
        text,
        format_args!(
            "No finding: {} (the scanner reported nothing; no promise that a file is harmless)",
            counts.clear
        ),
    );
    put(text, format_args!("Not checked: {}", counts.unchecked));
    for count in &counts.reasons {
        put(
            text,
            format_args!("  {}: {}", count.reason.code(), count.files),
        );
    }
    if let Some(reason) = report.stopped {
        put(
            text,
            format_args!("Ended before the last file: {}", reason.code()),
        );
    }
    if report.size_only {
        put(
            text,
            format_args!("Some files have no modification time; only their size was compared"),
        );
    }
}

fn file(text: &mut String, line: &ScanLine) {
    let result = match &line.result {
        ScanResult::Found { name, by } => {
            let by = match by {
                FoundBy::Scanner => "",
                FoundBy::Policy => " (blocked by the administrator)",
                FoundBy::ReadBlocked => " (the virus protection refused the reading)",
                FoundBy::Removed => " (the virus protection removed the file)",
            };
            let name = name.as_deref().unwrap_or("no name given");
            format!("FINDING {}{by}", plain(name))
        }
        ScanResult::Clear => "no finding".to_owned(),
        ScanResult::Unchecked { reason } => format!("not checked: {}", reason.code()),
    };
    let modified = line
        .modified
        .and_then(|time: SystemTime| Timestamp::try_from(time).ok())
        .map_or_else(|| "-".to_owned(), date);
    put(
        text,
        format_args!(
            "{result}\t{}\t{} bytes\t{modified}",
            plain(&shown_path(&line.path).display().to_string()),
            line.size
        ),
    );
}

fn date(at: Timestamp) -> String {
    TimeZone::system()
        .to_datetime(at)
        .strftime("%Y-%m-%d %H:%M:%S")
        .to_string()
}

/// A file's name is a foreign text: a line break in it makes no line of its own, and a character
/// that turns the reading direction hides nothing.
fn plain(text: &str) -> String {
    text.chars()
        .map(|c| {
            let turns = matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
            if c.is_control() || turns || matches!(c, '\u{2028}' | '\u{2029}') {
                '\u{fffd}'
            } else {
                c
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "report_tests.rs"]
mod tests;
