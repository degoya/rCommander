use std::time::Duration;

use rc_vfs::TargetKind;

use super::*;

fn at(millis: u64) -> Option<SystemTime> {
    Some(SystemTime::UNIX_EPOCH + Duration::from_millis(millis))
}

fn file(size: u64, modified: Option<SystemTime>) -> Entry {
    Entry {
        size,
        modified,
        ..Entry::new("a", EntryKind::File)
    }
}

fn link(target: &str, target_kind: Option<TargetKind>, size: u64) -> Entry {
    let target = PathBuf::from(target);
    Entry {
        size,
        ..Entry::new(
            "a",
            EntryKind::Symlink {
                target,
                target_kind,
            },
        )
    }
}

#[test]
fn a_file_is_held_to_its_size_and_time() {
    let packed = file(5, at(90_250));
    assert!(same(&packed, &file(5, at(90_250))));
    assert!(!same(&packed, &file(6, at(90_250))));
    assert!(!same(&packed, &file(5, at(90_750))), "within the second");
    assert!(same(&packed, &file(5, at(90_000))), "whole seconds");
    assert!(!same(&packed, &file(5, at(91_000))));
    assert!(!same(&packed, &Entry::new("a", EntryKind::Dir)));
}

#[test]
fn an_unknown_time_leaves_the_size() {
    for (packed, now) in [(None, at(1)), (at(1), None), (None, None)] {
        assert!(same(&file(5, packed), &file(5, now)));
        assert!(!same(&file(5, packed), &file(6, now)));
    }
}

#[test]
fn a_link_is_held_to_where_it_leads() {
    let packed = link("b", Some(TargetKind::File), 5);
    assert!(same(&packed, &link("b", None, 0)), "its target went first");
    assert!(!same(&packed, &link("c", Some(TargetKind::File), 5)));
    assert!(!same(&packed, &file(5, None)), "a file in its place");
}

#[test]
fn a_time_on_the_full_minute_may_be_a_listings() {
    assert!(coarse(&file(5, at(120_000))));
    assert!(!coarse(&file(5, at(121_000))));
    assert!(!coarse(&file(5, at(120_001))));
    assert!(!coarse(&file(5, None)));
    assert!(coarse(&link("b", None, 1)));
}
