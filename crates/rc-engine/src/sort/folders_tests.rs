//! `sort.folders_by_name` (RC-130-70): the folders from A to Z whatever the key and its direction,
//! the files as chosen; off, every order is the one it was.

use std::time::{Duration, SystemTime};

use rc_vfs::{Entry, EntryKind, TargetKind};

use super::*;
use crate::columns::{FolderComments, PluginField};

const ON: Names = Names {
    folders_by_name: true,
    ..Names::WINDOWS
};

/// An entry whose size and times all are `rank`.
fn entry(name: &str, kind: EntryKind, rank: u64) -> Entry {
    let time = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(rank));
    Entry {
        size: rank,
        modified: time,
        created: time,
        accessed: time,
        ..Entry::new(name.to_owned(), kind)
    }
}

/// Three folders, one of them a link, and three files. By every key but the name both groups
/// have another order than by name.
fn listing() -> Vec<Entry> {
    let link = EntryKind::Symlink {
        target: "elsewhere".into(),
        target_kind: Some(TargetKind::Dir),
    };
    vec![
        entry("f2.b", EntryKind::File, 3),
        entry("d10", EntryKind::Dir, 1),
        entry("f1.c", EntryKind::File, 1),
        entry("d9", link, 3),
        entry("f3.a", EntryKind::File, 2),
        entry("D1", EntryKind::Dir, 2),
    ]
}

fn keys() -> [SortKey; 8] {
    let field = PluginField::new("0193d3a0-1111-7abc-8def-0123456789ab", "width", None);
    [
        SortKey::Name,
        SortKey::Ext,
        SortKey::Size,
        SortKey::Date,
        SortKey::Created,
        SortKey::Accessed,
        SortKey::Comment,
        SortKey::Plugin(field.expect("valid")),
    ]
}

fn names(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.name.as_str()).collect()
}

fn sorted_by(order: SortOrder, how: Names) -> Vec<Entry> {
    let mut entries = listing();
    sort_entries(&mut entries, order, how);
    entries
}

#[test]
fn folders_stay_from_a_to_z_by_every_key_and_the_files_follow_it() {
    for key in keys() {
        for descending in [false, true] {
            let order = SortOrder { key, descending };
            let (on, off) = (sorted_by(order, ON), sorted_by(order, Names::WINDOWS));
            assert_eq!(names(&on)[..3], ["D1", "d9", "d10"], "{order:?}");
            assert_eq!(
                names(&on)[3..],
                names(&off)[3..],
                "the files as without the switch, {order:?}"
            );
        }
    }
}

#[test]
fn off_the_folders_follow_the_key_as_before() {
    let folders = |key, descending| {
        let entries = sorted_by(SortOrder { key, descending }, Names::WINDOWS);
        names(&entries)[..3].join(" ")
    };
    assert_eq!(folders(SortKey::Name, true), "d10 d9 D1");
    assert_eq!(folders(SortKey::Size, true), "D1 d9 d10");
    for key in [SortKey::Date, SortKey::Created, SortKey::Accessed] {
        assert_eq!(folders(key, false), "d10 D1 d9", "{key:?}");
        assert_eq!(folders(key, true), "d9 D1 d10", "{key:?}");
    }
}

#[test]
fn the_folders_names_follow_the_name_order_chosen() {
    let linux = Names {
        linux: true,
        numbers: false,
        ..ON
    };
    let mut entries = listing();
    entries.push(entry("a", EntryKind::Dir, 9));
    let order = SortOrder::default().choose(SortKey::Date);
    sort_entries(&mut entries, order, linux);
    assert_eq!(names(&entries)[..4], ["D1", "a", "d10", "d9"]);
}

#[test]
fn comments_order_the_files_and_no_folder() {
    let comments: FolderComments = [
        ("D1", "z"),
        ("d9", "y"),
        ("d10", "x"),
        ("f1.c", "c"),
        ("f2.b", "a"),
        ("f3.a", "b"),
    ]
    .into_iter()
    .map(|(name, comment)| (name.to_owned(), comment.to_owned()))
    .collect();
    let by_comment = |descending, how| {
        let entries = sort_by_comments(listing(), descending, how, &comments);
        names(&entries).join(" ")
    };
    assert_eq!(by_comment(false, ON), "D1 d9 d10 f2.b f3.a f1.c");
    assert_eq!(by_comment(true, ON), "D1 d9 d10 f1.c f3.a f2.b");
    assert_eq!(
        by_comment(false, Names::WINDOWS),
        "d10 d9 D1 f2.b f3.a f1.c"
    );
}

/// What arrives in parts ends in the order of what arrives at once.
#[test]
fn merging_new_entries_is_sorting_the_whole() {
    for key in keys() {
        for descending in [false, true] {
            let order = SortOrder { key, descending };
            for split in 0..=listing().len() {
                let mut first = listing();
                let fresh = first.split_off(split);
                sort_entries(&mut first, order, ON);
                let merged = merge_sorted(first, fresh, order, ON);
                assert_eq!(
                    names(&merged),
                    names(&sorted_by(order, ON)),
                    "{order:?} split at {split}"
                );
            }
        }
    }
}
