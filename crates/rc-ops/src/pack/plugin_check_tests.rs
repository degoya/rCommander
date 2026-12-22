use std::path::PathBuf;

use rc_vfs::{PluginEntryKind, PluginItem};

use super::Wanted;
use crate::pack::write::{Member, MemberKind};

fn item(index: u64, name: &str, size: u64) -> PluginItem {
    PluginItem {
        index,
        name: name.to_owned(),
        kind: PluginEntryKind::File,
        size: Some(size),
        packed: None,
        modified: None,
        encrypted: false,
    }
}

fn folder(index: u64, name: &str) -> PluginItem {
    PluginItem {
        kind: PluginEntryKind::Dir,
        size: None,
        ..item(index, name, 0)
    }
}

fn member(name: &str, size: Option<u64>) -> Member {
    Member {
        path: PathBuf::from("/src").join(name),
        name: name.to_owned(),
        kind: if size.is_some() {
            MemberKind::File
        } else {
            MemberKind::Dir
        },
        size: size.unwrap_or(0),
        modified: None,
        mode: None,
        readonly: false,
    }
}

fn holds(members: &[Member], found: &[PluginItem]) -> bool {
    Wanted::new(members).pairs(found).is_some()
}

#[test]
fn every_file_is_there_once_with_its_size() {
    let members = [member("a", Some(1)), member("d/b", Some(2))];
    assert!(holds(&members, &[item(0, "d/b", 2), item(1, "./a", 1)]));
    assert!(!holds(&members, &[item(0, "a", 1)]), "one is missing");
    assert!(!holds(&members, &[item(0, "a", 1), item(1, "d/b", 3)]));
    assert!(!holds(&members, &[item(0, "A", 1), item(1, "d/b", 2)]));
    let twice = [item(0, "a", 1), item(1, "d/b", 2), item(2, "a", 1)];
    assert!(!holds(&members, &twice), "one too many");
    let mut locked = item(1, "d/b", 2);
    locked.encrypted = true;
    assert!(!holds(&members, &[item(0, "a", 1), locked]));
}

#[test]
fn a_folder_may_be_implied_and_a_parent_may_be_stated() {
    let members = [member("d", None), member("d/b", Some(2))];
    assert!(holds(&members, &[item(0, "d/b", 2)]), "implied by d/b");
    assert!(holds(&members, &[folder(0, "d/"), item(1, "d/b", 2)]));
    let empty = [member("e", None)];
    assert!(!holds(&empty, &[]), "an empty folder is lost");
    assert!(holds(&empty, &[folder(0, "e")]));
    assert!(holds(
        &[member("x/y", Some(1))],
        &[folder(0, "x"), item(1, "x/y", 1)]
    ));
    assert!(!holds(&empty, &[folder(0, "e"), folder(1, "other")]));
    // The archive's own root is no entry.
    assert!(holds(&empty, &[folder(0, "./"), folder(1, "e")]));
}

#[test]
fn entries_of_one_name_keep_their_order() {
    let old = [item(0, "a", 1), item(1, "a", 1), item(2, "b", 1)];
    let kept = Wanted::kept(old.iter().filter(|item| item.index != 0));
    let found = [item(0, "a", 1), item(1, "b", 1)];
    let pairs = kept.pairs(&found).expect("held");
    let to: Vec<u64> = pairs.iter().map(|(_, item)| item.index).collect();
    assert_eq!(to, [0, 1]);
}
