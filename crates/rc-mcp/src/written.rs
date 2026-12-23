//! A written `file://` location read as the command reads it (RC-120-51).
//!
//! `Engine::locate` takes `file:///<absolute path>` as a place on this machine, its `%XX`
//! escapes undone; a command that resolves its argument without schemes (`resolve_path`) takes
//! the same text as a relative path below the panel's folder. A guard that judged the written
//! text alone would judge the second place while the command reads the first. Both readings come
//! from the engine (`rc_engine::file_url`, the one `locate` uses), never from a parser of this
//! crate's own:
//!
//! - A guard that can only refuse or ask - the network gate (`unc.rs`), the panel gate
//!   (`roots.rs`), the read guard (`guard.rs`) - judges **every** reading ([`readings`],
//!   [`url_path`]), whatever its tool does with the argument: a tool that starts locating one
//!   day is covered without a line here.
//! - Where the local reading is the lenient one - no question about a server
//!   (`remote_ask.rs`), the place a question shows ([`as_read`]) - only the arguments in
//!   [`LOCATED`] are read as a location, so no call is judged or shown as local that its
//!   command reads below a server's or a panel's folder.
//!
//! A location the engine refuses (another host, a relative path, a raw `?` or `#`, an escape
//! that is no text) has no local reading: the command answers `invalid_params` and opens
//! nothing.

use rc_engine::{Engine, PanelId, VfsPath, file_url, shown_path};
use serde_json::{Map, Value};

/// The arguments the engine locates (`Engine::locate`), by tool: each a path or a location
/// (`sftp://`, `ftp://`, `device://`, `file://`, `<scheme>:///` of a plugin's tree).
/// `written_tests.rs` holds every row to a tool that takes the argument and that reads a `file://` location in it.
pub(crate) const LOCATED: &[(&str, &[&str])] = &[
    ("files_read_hex", &["path"]),
    ("files_read_text", &["path"]),
    ("files_stat", &["path"]),
    ("list_dir", &["path"]),
    ("navigate", &["path"]),
    ("ops_copy", &["sources", "target"]),
    ("ops_delete", &["sources"]),
    ("ops_mkdir", &["path"]),
    ("ops_move", &["sources", "target"]),
];

/// Whether `tool` reads its `argument` as a location.
pub(crate) fn locates(tool: &str, argument: &str) -> bool {
    LOCATED
        .iter()
        .any(|(name, arguments)| *name == tool && arguments.contains(&argument))
}

/// The local path a `file://` location names, as text, its escapes undone; `None` for a path,
/// another scheme and a location the engine refuses.
pub(crate) fn url_path(written: &str) -> Option<String> {
    file_url::local_path(written)?.ok()
}

/// The place a `file://` location names; `None` as [`url_path`].
pub(crate) fn url_place(written: &str) -> Option<VfsPath> {
    file_url::place(written)?.ok()
}

/// Every place a command can read `target` as: resolved against `panel`'s folder, and for a
/// `file://` location the local place as well.
pub(crate) fn readings(engine: &Engine, panel: Option<PanelId>, target: &str) -> Vec<VfsPath> {
    let mut places = vec![engine.resolve_target(panel, target)];
    places.extend(url_place(target));
    places
}

/// `arguments` of `tool` as a question shows them: a `file://` location in a located argument
/// by the place it names - escapes undone, `.` and `..` folded - still under its scheme, so
/// `/home/me` on this machine does not read like `/home/me` on the server a panel shows.
pub(crate) fn as_read(tool: &str, arguments: &mut Map<String, Value>) {
    for (name, value) in arguments.iter_mut() {
        if locates(tool, name) {
            show_place(value);
        }
    }
}

fn show_place(value: &mut Value) {
    match value {
        Value::String(text) => {
            if let Some(place) = url_place(text) {
                let path = shown_path(&place).display().to_string();
                let root = if path.starts_with('/') { "" } else { "/" };
                *text = format!("{}{root}{path}", file_url::SCHEME);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(show_place),
        _ => {}
    }
}

#[cfg(test)]
#[path = "written_tests.rs"]
mod tests;
