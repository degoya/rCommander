//! The rows the standard keymap has no key for (RC-130-64): the virus check. The person gives
//! such a row a key on the Shortcuts tab; until then it is no binding and no row of
//! [`Keymap::rows`], and the window says when it is offered at all.

use super::{Binding, Chord, KeyContext, KeymapRow};
use crate::Command;

/// The row that checks the marked files for viruses, named as its command.
pub const SCAN_ROW: &str = "scan.files";

/// The binding of `chord` to the row `name`; `None` when `name` is no row without a standard
/// key. It applies while the panel shows its files.
pub(super) fn keyless_binding(chord: Chord, name: &str) -> Option<Binding> {
    let command = keyless_command(name)?;
    Some(Binding {
        chord,
        when: KeyContext::Files,
        command,
        name: name.to_owned(),
    })
}

/// The command the row `name` without a standard key runs.
fn keyless_command(name: &str) -> Option<Command> {
    (name == SCAN_ROW).then(|| Command::ScanFiles {
        panel: None,
        paths: Vec::new(),
        archives: false,
    })
}

/// The row `name` as the Shortcuts tab shows it while it has no key.
#[must_use]
pub fn keyless_row(name: &str) -> Option<KeymapRow> {
    Some(KeymapRow {
        keys: String::new(),
        name: name.to_owned(),
        when: KeyContext::Files,
        command: Some(keyless_command(name)?),
        changed: false,
        locked: None,
    })
}

#[cfg(test)]
#[path = "keyless_tests.rs"]
mod tests;
