use std::path::Path;

use rc_scan::{Reason, Scanned};
use rc_vfs::ArchiveFormat;

use super::*;

fn line(at: usize, result: ScanResult) -> ScanLine {
    ScanLine {
        path: VfsPath::local(format!("/dir/{at}")),
        size: 1,
        modified: None,
        result,
    }
}

#[test]
fn every_reason_counts_as_not_checked_and_never_as_no_finding() {
    let mut tally = Tally::default();
    for (at, reason) in Reason::ALL.into_iter().enumerate() {
        tally.add(line(at, Scanned::Unchecked(reason).into()));
    }
    let report = tally.finish(None);
    let every = Reason::ALL.len() as u64;
    assert_eq!((report.counts.found, report.counts.clear), (0, 0));
    assert_eq!(report.counts.unchecked, every);
    assert_eq!(report.lines.len() as u64, every);
    for reason in Reason::ALL {
        assert_eq!(report.counts.of(reason), 1, "{reason:?}");
    }
}

#[test]
fn a_finding_after_ten_thousand_other_lines_is_kept_and_comes_first() {
    let mut tally = Tally::default();
    for at in 0..MAX_REPORT_LINES + 5 {
        tally.add(line(at, ScanResult::Clear));
    }
    tally.add(line(0, Reason::Locked.into()));
    tally.add(line(1, Scanned::found("Test").into()));
    let report = tally.finish(None);
    assert_eq!(report.lines.len(), MAX_REPORT_LINES);
    assert!(matches!(report.lines[0].result, ScanResult::Found { .. }));
    assert_eq!(report.lines[1].result, Reason::Locked.into());
    assert_eq!(report.omitted, 7);
    assert_eq!(report.counts.total(), MAX_REPORT_LINES as u64 + 7);
}

#[test]
fn what_a_stopped_check_did_not_reach_is_counted_without_lines() {
    let mut tally = Tally {
        known: 10,
        ..Tally::default()
    };
    tally.add(line(0, ScanResult::Clear));
    let report = tally.finish(Some(Reason::Cancelled));
    assert_eq!(report.counts.of(Reason::Cancelled), 9);
    assert_eq!((report.lines.len(), report.omitted), (1, 9));
    assert_eq!(report.stopped, Some(Reason::Cancelled));
}

#[test]
fn a_report_reads_back_from_its_json() {
    let mut tally = Tally::default();
    tally.add(line(0, Scanned::found("Test").into()));
    tally.add(line(1, ScanResult::Clear));
    tally.add(line(2, Reason::TooLarge.into()));
    let report = tally.finish(None);
    let json = serde_json::to_value(&report).expect("json");
    assert_eq!(json["lines"][0]["result"], "found");
    assert_eq!(json["lines"][0]["by"], "scanner");
    assert_eq!(json["lines"][1]["reason"], "too_large");
    let back: ScanReport = serde_json::from_value(json).expect("reads back");
    assert_eq!(back, report);
}

/// Joined with what this system puts between names, read with what the server and the archive have.
#[test]
fn a_line_has_the_path_as_its_own_file_system_writes_it() {
    let server = VfsPath {
        backend: BackendId::sftp(7),
        path: Path::new("/srv/data").join("sub").join("a.zip"),
    };
    let inside = VfsPath::archive(
        server.clone(),
        ArchiveFormat::Zip,
        Path::new("/docs").join("b.txt"),
    );
    let here = VfsPath::local(Path::new("dir").join("c.txt"));
    let mut tally = Tally::default();
    for path in [server, inside, here.clone()] {
        tally.add(ScanLine {
            path,
            ..line(0, ScanResult::Clear)
        });
    }
    let report = tally.finish(None);
    let text = |path: &VfsPath| path.path.to_string_lossy().into_owned();
    assert_eq!(text(&report.lines[0].path), "/srv/data/sub/a.zip");
    assert_eq!(text(&report.lines[1].path), "/docs/b.txt");
    let BackendId::Archive { outer, .. } = &report.lines[1].path.backend else {
        panic!("in an archive");
    };
    assert_eq!(text(outer), "/srv/data/sub/a.zip");
    assert_eq!(text(&report.lines[2].path), text(&here));
}
