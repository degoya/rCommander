use std::time::{Duration, UNIX_EPOCH};

use rc_ops::{ReasonCount, ScanCounts, ScannerTrial};
use rc_scan::{Info, Reason, Signatures};
use rc_vfs::VfsPath;

use super::*;

fn line(name: &str, result: ScanResult) -> ScanLine {
    ScanLine {
        path: VfsPath::local(name),
        size: 12,
        modified: Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000)),
        result,
    }
}

#[test]
fn it_holds_the_scanner_the_counts_and_every_line_with_its_reason() {
    let report = ScanReport {
        scanner: Some(Info {
            name: "ClamAV".into(),
            version: Some("1.4.2".into()),
            signatures: Some(Signatures {
                number: "27500".into(),
                built: Some(1_700_000_000),
            }),
            limit: 104_857_600,
            silent_limits: true,
        }),
        trial: Some(ScannerTrial {
            at: 1_700_000_000,
            detects: false,
        }),
        counts: ScanCounts {
            found: 1,
            clear: 1,
            unchecked: 3,
            reasons: vec![ReasonCount {
                reason: Reason::TooLarge,
                files: 3,
            }],
        },
        lines: vec![
            line(
                "/a/bad.exe",
                ScanResult::Found {
                    name: Some("Win.Test".into()),
                    by: FoundBy::Scanner,
                },
            ),
            line("/a/big.iso", Reason::TooLarge.into()),
            line("/a/fine.txt", ScanResult::Clear),
        ],
        omitted: 2,
        size_only: true,
        stopped: Some(Reason::Cancelled),
    };
    let text = report_text(&report);
    for part in [
        "Scanner: ClamAV, 1.4.2\n",
        "Signatures: 27500, 2023-11-1",
        "Largest file checked: 104857600 bytes\n",
        "without saying so\n",
        "does not tell the test file from a harmless text (2023-11-1",
        "Files: 5\n",
        "Findings: 1\n",
        "No finding: 1 (",
        "Not checked: 3\n  too_large: 3\n",
        "Ended before the last file: cancelled\n",
        "FINDING Win.Test\t",
        "not checked: too_large\t",
        "no finding\t",
        "2 more files have no line here\n",
    ] {
        assert!(text.contains(part), "{part:?} in\n{text}");
    }
    assert!(!text.contains("clean") && !text.contains("safe"), "{text}");
}

#[test]
fn a_check_that_asked_nobody_says_so() {
    let text = report_text(&ScanReport::default());
    assert!(text.contains("Scanner: none was asked\nScanner tried: no\n"));
    assert!(text.contains("Files: 0\n"));
}

/// A file's name writes no line of its own into the report and turns no text around.
#[test]
fn a_name_stays_on_its_line() {
    let report = ScanReport {
        lines: vec![line("/a/x\nno finding\t\u{202e}y", ScanResult::Clear)],
        ..ScanReport::default()
    };
    let text = report_text(&report);
    let last = text.lines().last().expect("a line");
    assert!(
        last.contains("x\u{fffd}no finding\u{fffd}\u{fffd}y"),
        "{last:?}"
    );
}
