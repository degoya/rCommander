//! The coverage rows of the `viewer` group (`rc-engine`'s `registry/viewer.rs`), sorted by id.

use super::Coverage;

pub(super) const ROWS: &[(&str, Coverage)] = &[
    ("files.read_hex", Coverage::Covered("files_read_hex")),
    ("files.read_text", Coverage::Covered("files_read_text")),
    (
        "panel.toggle_quick_view",
        Coverage::Omitted("purely visual; files_read_text and files_read_hex read what it shows"),
    ),
    (
        "view.favorites_fold",
        Coverage::Covered("view_favorites_fold"),
    ),
    (
        "view.favorites_move",
        Coverage::Covered("view_favorites_move"),
    ),
    (
        "view.fold_preview_inspector",
        Coverage::Covered("view_fold_preview_inspector"),
    ),
    (
        "view.open",
        Coverage::Omitted("purely visual; files_read_text and files_read_hex read what it shows"),
    ),
    (
        "view.toggle_favorites_column",
        Coverage::Covered("view_favorites_column"),
    ),
    (
        "view.toggle_preview_column",
        Coverage::Covered("view_preview_column"),
    ),
    (
        "view.toggle_preview_inspector",
        Coverage::Covered("view_preview_inspector"),
    ),
];
