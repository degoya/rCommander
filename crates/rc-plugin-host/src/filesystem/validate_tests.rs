//! The host's rules over what a tree of files answers.

use rc_plugin_api::filesystem::EntryKind;

use super::{entry, listing, size};
use crate::{
    bindings::{
        filesystem_world::exports::rcommander::plugin::filesystem as wit, rcommander::plugin::types,
    },
    failure::codes,
};

fn file(name: &str) -> types::Entry {
    types::Entry {
        name: name.to_owned(),
        kind: types::EntryKind::File,
        size: Some(5),
        modified: None,
        attributes: 0,
    }
}

fn what(failure: &rc_plugin_types::Failure) -> &str {
    assert_eq!(failure.code(), Some(codes::PLUGIN_BAD_OUTPUT));
    failure.params.get("what").map_or("", String::as_str)
}

#[test]
fn a_size_of_2_to_the_63_or_more_is_unknown() {
    assert_eq!(size(Some((1 << 63) - 1)), Some((1 << 63) - 1));
    assert_eq!(size(Some(1 << 63)), None);
    let huge = types::Entry {
        size: Some(u64::MAX),
        ..file("a")
    };
    assert_eq!(entry(huge).expect("kept").size, None);
}

#[test]
fn a_folder_or_a_link_has_no_size() {
    for (raw, kind) in [
        (types::EntryKind::Folder, EntryKind::Folder),
        (types::EntryKind::Link, EntryKind::Link),
    ] {
        let checked = entry(types::Entry {
            kind: raw,
            ..file("a")
        })
        .expect("kept");
        assert_eq!(checked.kind, kind);
        assert_eq!(checked.size, None);
    }
}

#[test]
fn a_time_no_file_has_is_unknown() {
    for (given, kept) in [
        (
            "1601-01-01T00:00:00+00:00",
            Some("1601-01-01T00:00:00+00:00"),
        ),
        ("9999-12-31T23:59:59Z", Some("9999-12-31T23:59:59+00:00")),
        ("1600-12-31T23:59:59+00:00", None),
        ("10000-01-01T00:00:00+00:00", None),
        ("2025-02-30T00:00:00+00:00", None),
        ("2025-11-19T10:00:00+05:00", None),
        ("yesterday", None),
        ("", None),
    ] {
        let checked = entry(types::Entry {
            modified: Some(given.to_owned()),
            ..file("a")
        })
        .expect("kept");
        assert_eq!(checked.modified.as_deref(), kept, "{given}");
    }
}

#[test]
fn attribute_bits_beyond_the_contract_are_cleared() {
    let checked = entry(types::Entry {
        attributes: u32::MAX,
        ..file("a")
    })
    .expect("kept");
    assert_eq!(checked.attributes, 0x27);
}

/// What a name means is the engine's backend's: every one arrives as it was answered.
#[test]
fn names_are_handed_on_as_they_are_up_to_a_kibibyte() {
    for name in ["..", ".", "", "a/b", "a\\b", "a\nb", "a\u{202e}b"] {
        assert_eq!(entry(file(name)).expect("handed on").name, name);
    }
    assert!(entry(file(&"x".repeat(1024))).is_ok());
    let refused = entry(file(&"x".repeat(1025))).expect_err("too long");
    assert_eq!(what(&refused), "entry_name");
}

#[test]
fn a_cursor_is_short_and_moves_on() {
    let batch = |next: Option<String>| wit::Listing {
        entries: vec![file("a"), file("a")],
        next,
    };
    let kept = listing(batch(Some("x".repeat(1024))), Some("before")).expect("kept");
    assert_eq!(kept.entries.len(), 2, "duplicates are the engine's to drop");
    let refused = listing(batch(Some("x".repeat(1025))), None).expect_err("too long");
    assert_eq!(what(&refused), "cursor_length");
    let refused = listing(batch(Some("same".to_owned())), Some("same")).expect_err("unchanged");
    assert_eq!(what(&refused), "cursor_unchanged");
    assert!(listing(batch(None), Some("same")).is_ok());
}
