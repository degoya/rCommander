//! An export of Devolutions Remote Desktop Manager as the connection import reads it
//! (`rc_engine::import::rdm::parse`): the XML of a `.rdm` file. It is an error or the entries,
//! never a panic, and what the import relies on holds: at most `MAX_ENTRIES` entries, no `ID` on
//! two that are imported and none without one, and every key path kept is a plain local one.

#![no_main]

use std::collections::HashSet;

use libfuzzer_sys::fuzz_target;
use rc_engine::import::rdm::{MAX_ENTRIES, key_path_allowed, parse};

fuzz_target!(|data: &[u8]| {
    let Ok(export) = parse(data) else {
        return;
    };
    assert!(
        export.entries.len() <= MAX_ENTRIES,
        "{} entries",
        export.entries.len()
    );
    let mut ids = HashSet::new();
    for entry in &export.entries {
        if let Some(path) = &entry.key_path {
            assert!(key_path_allowed(path), "the key path {path:?} is kept");
        }
        if entry.kind.is_ok() {
            let id = entry.id.as_ref().expect("an imported entry has an ID");
            assert!(ids.insert(id), "the ID {id:?} twice");
        }
    }
});
