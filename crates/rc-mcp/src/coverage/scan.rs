//! The coverage rows of the `scan` group (`rc-engine`'s `registry/scan.rs`), sorted by id.

use super::Coverage;

pub(super) const ROWS: &[(&str, Coverage)] = &[
    ("scan.files", Coverage::Covered("files_scan")),
    (
        "scan.save_report",
        Coverage::Omitted("GUI only: human decision"),
    ),
    (
        "scan.test_scanner",
        Coverage::Omitted("GUI only: human decision"),
    ),
];
