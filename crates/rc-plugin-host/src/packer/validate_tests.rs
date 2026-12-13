//! A packer's listing held to the host's rules.

use rc_plugin_api::packer::{EntryKind, MAX_LIST_BATCH};

use super::{MAX_FOLDER_BYTES, MAX_NAME_BYTES, batch, info};
use crate::{
    bindings::{
        packer_world::exports::rcommander::plugin::packer as wit, rcommander::plugin::types,
    },
    failure::codes,
};

fn file(folder: &str, name: &str, size: Option<u64>) -> wit::ArchiveEntry {
    wit::ArchiveEntry {
        folder: folder.to_owned(),
        entry: types::Entry {
            name: name.to_owned(),
            kind: types::EntryKind::File,
            size,
            modified: Some("2025-11-19T10:00:00+00:00".to_owned()),
            attributes: 0xFFFF_FFFF,
        },
        packed: Some(1),
        encrypted: false,
    }
}

fn what(failure: &rc_plugin_types::Failure) -> Option<&str> {
    failure.params.get("what").map(String::as_str)
}

#[test]
fn an_archive_announcing_ten_million_entries_is_refused_before_it_lists() {
    let announced = wit::ArchiveInfo {
        entries: Some(10_000_000),
        sequential: false,
        encrypted: false,
    };
    let refused = info(announced, 1_000_000).expect_err("refused");
    assert_eq!(refused.code(), Some(codes::PLUGIN_ARCHIVE_TOO_LARGE));
}

#[test]
fn an_archive_within_the_limit_keeps_what_it_says() {
    let said = wit::ArchiveInfo {
        entries: Some(3),
        sequential: true,
        encrypted: true,
    };
    let kept = info(said, 1_000_000).expect("within the limit");
    assert_eq!(kept.entries, Some(3));
    assert!(kept.sequential && kept.encrypted);
}

#[test]
fn a_batch_over_the_cap_is_refused_as_a_whole() {
    let entries = vec![file("", "a", Some(1)); MAX_LIST_BATCH + 1];
    let refused = batch(entries, 0, u64::MAX).expect_err("refused");
    assert_eq!(what(&refused), Some("list_batch"));
}

#[test]
fn a_listing_that_runs_past_the_entry_limit_is_refused() {
    let entries = vec![file("", "a", Some(1)); 10];
    let refused = batch(entries, 95, 100).expect_err("refused");
    assert_eq!(refused.code(), Some(codes::PLUGIN_ARCHIVE_TOO_LARGE));
}

#[test]
fn a_name_with_a_control_character_refuses_the_batch() {
    for (folder, name) in [
        ("", "a\0b"),
        ("", "line\nbreak"),
        ("", "del\u{7f}"),
        ("", "c1\u{85}"),
        ("fol\tder", "a"),
        ("", ""),
    ] {
        let refused = batch(vec![file(folder, name, Some(1))], 0, 100).expect_err("refused");
        assert_eq!(what(&refused), Some("entry_name"), "{folder:?} {name:?}");
    }
}

#[test]
fn a_name_or_folder_longer_than_the_cap_refuses_the_batch() {
    let long_name = "n".repeat(MAX_NAME_BYTES + 1);
    assert!(batch(vec![file("", &long_name, Some(1))], 0, 100).is_err());
    let long_folder = "f".repeat(MAX_FOLDER_BYTES + 1);
    assert!(batch(vec![file(&long_folder, "a", Some(1))], 0, 100).is_err());
}

#[test]
fn a_size_past_two_to_the_sixty_three_is_refused() {
    let refused = batch(vec![file("", "a", Some(u64::MAX))], 0, 100).expect_err("refused");
    assert_eq!(what(&refused), Some("entry_size"));
    let mut packed = file("", "a", Some(1));
    packed.packed = Some(u64::MAX);
    assert!(batch(vec![packed], 0, 100).is_err());
}

#[test]
fn the_attribute_bits_outside_the_contract_are_cleared() {
    let kept = batch(vec![file("docs", "a.txt", Some(5))], 0, 100).expect("a valid batch");
    assert_eq!(kept[0].entry.attributes, 0x27);
    assert_eq!(kept[0].folder, "docs");
    assert_eq!(kept[0].entry.size, Some(5));
}

#[test]
fn a_folder_or_link_has_no_size_and_an_overlong_time_is_dropped() {
    let mut folder = file("", "dir", Some(9));
    folder.entry.kind = types::EntryKind::Folder;
    folder.entry.modified = Some("x".repeat(64));
    let kept = batch(vec![folder], 0, 100).expect("a valid batch");
    assert_eq!(kept[0].entry.kind, EntryKind::Folder);
    assert_eq!(kept[0].entry.size, None);
    assert_eq!(kept[0].entry.modified, None);
}

#[test]
fn a_climbing_name_is_left_to_the_archive_views_cleaning() {
    // `..`, an absolute path, a drive: shaped like any name here; `rc_vfs::archive` cleans and
    // marks them with the code zip and 7z go through.
    let kept = batch(
        vec![
            file("../..", "evil", Some(1)),
            file("/etc", "passwd", Some(1)),
            file("C:\\Windows", "x", Some(1)),
        ],
        0,
        100,
    )
    .expect("shaped like names");
    assert_eq!(kept.len(), 3);
}
