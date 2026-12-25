//! The coverage rows of the `sessions` group (`rc-engine`'s `registry/sessions.rs`), sorted by id.

use super::Coverage;

pub(super) const ROWS: &[(&str, Coverage)] = &[
    (
        "connections.connect",
        Coverage::Covered("connections_connect"),
    ),
    (
        "connections.disconnect",
        Coverage::Covered("connections_disconnect"),
    ),
    (
        "connections.key_setup",
        Coverage::Omitted("GUI only: human decision"),
    ),
    (
        "connections.key_setup_answer",
        Coverage::Omitted("GUI only: human decision"),
    ),
    (
        "connections.root_files",
        Coverage::Omitted("only says what connections.set_root_files, a human decision, set"),
    ),
    (
        "connections.session_prefs",
        Coverage::Covered("connections_session_prefs"),
    ),
    (
        "connections.set_root_files",
        Coverage::Omitted("GUI only: human decision"),
    ),
    (
        "connections.set_session_prefs",
        Coverage::Covered("connections_set_session_prefs"),
    ),
    ("connections.test", Coverage::Covered("connections_test")),
];
