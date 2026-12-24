//! The coverage rows of the `plugin_connections` group (`rc-engine`'s
//! `registry/plugin_connections.rs`), sorted by id.

use super::Coverage;

pub(super) const ROWS: &[(&str, Coverage)] = &[
    (
        "plugin_connections.delete",
        Coverage::Omitted("GUI only: human decision"),
    ),
    (
        "plugin_connections.list",
        Coverage::Covered("plugin_connections_list"),
    ),
    (
        "plugin_connections.place",
        Coverage::Omitted("GUI only: human decision"),
    ),
    (
        "plugin_connections.save",
        Coverage::Omitted("GUI only: human decision"),
    ),
];
