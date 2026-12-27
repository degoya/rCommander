#[cfg(unix)]
use std::path::Path;
use std::{
    fs,
    sync::Arc,
    time::{Duration, Instant},
};

use tokio::sync::broadcast;

use super::{Seen, root_stands};
use crate::drives::{DriveKind, RawDrive, catalog::DriveCatalog, fake::FakeDrives};

const APART: Duration = Duration::from_secs(2);

fn drive(id: &str, kind: DriveKind) -> RawDrive {
    RawDrive {
        id: id.to_owned(),
        label: id.to_owned(),
        kind,
        root: format!("/{id}").into(),
        remote: None,
    }
}

/// Whether `id` counts as missing after `lists`: seconds since the start, and the kinds of the
/// drives `C:` and `E:` listed then, `None` for one that is not on the list.
fn missing(id: &str, lists: &[(u64, Option<DriveKind>, Option<DriveKind>)]) -> bool {
    let start = Instant::now();
    let mut seen = Seen::default();
    for (at, c, e) in lists {
        let drives: Vec<RawDrive> = [("C:", c), ("E:", e)]
            .into_iter()
            .filter_map(|(id, kind)| Some(drive(id, (*kind)?)))
            .collect();
        seen.listed(&drives, start + Duration::from_secs(*at));
    }
    seen.missing_for(id, APART).is_some()
}

const FIXED: Option<DriveKind> = Some(DriveKind::Fixed);
const STICK: Option<DriveKind> = Some(DriveKind::Removable);

#[test]
fn a_drive_is_missing_after_two_lists_apart_without_it() {
    assert!(!missing("E:", &[(0, FIXED, STICK)]));
    assert!(!missing("E:", &[(0, FIXED, STICK), (3, FIXED, None)]));
    let twice = [(0, FIXED, STICK), (3, FIXED, None), (6, FIXED, None)];
    assert!(missing("E:", &twice));
    assert!(!missing("C:", &twice));
    // Two lists of one moment are one look.
    let burst = [(0, FIXED, STICK), (3, FIXED, None), (4, FIXED, None)];
    assert!(!missing("E:", &burst));
}

#[test]
fn a_drive_back_on_the_list_starts_over() {
    let flicker = [
        (0, FIXED, STICK),
        (3, FIXED, None),
        (6, FIXED, STICK),
        (9, FIXED, None),
    ];
    assert!(!missing("E:", &flicker));
}

#[test]
fn an_empty_list_is_no_evidence() {
    assert!(!missing(
        "E:",
        &[(0, FIXED, STICK), (3, None, None), (6, None, None)]
    ));
}

#[test]
fn a_network_drive_and_one_of_unknown_kind_are_never_missing() {
    for kind in [DriveKind::Network, DriveKind::Unknown] {
        let lists = [(0, FIXED, Some(kind)), (3, FIXED, None), (6, FIXED, None)];
        assert!(!missing("E:", &lists), "{kind:?}");
    }
    // A stick that told its kind before and no longer does is still the stick.
    let fading = [
        (0, FIXED, STICK),
        (3, FIXED, Some(DriveKind::Unknown)),
        (6, FIXED, None),
        (9, FIXED, None),
    ];
    assert!(missing("E:", &fading));
}

#[test]
fn a_root_stands_while_it_is_there_and_unlisted_only_while_mounted() {
    let root = tempfile::tempdir().expect("temp dir");
    assert!(root_stands(root.path(), true));
    // Unix leaves the folder a drive was mounted on.
    assert_eq!(root_stands(root.path(), false), !cfg!(unix));
    assert!(!root_stands(&root.path().join("none"), true));
    #[cfg(unix)]
    assert!(root_stands(Path::new("/"), false));
}

/// A root that has not answered is asked no second time, and its silence says nothing.
#[tokio::test]
async fn an_open_question_is_not_asked_twice() {
    let root = tempfile::tempdir().expect("temp dir");
    let stick = root.path().join("stick");
    let fake = FakeDrives::default().with("E:", DriveKind::Removable, &stick);
    let (events, _) = broadcast::channel(4);
    let catalog = DriveCatalog::new(Arc::new(fake), Duration::from_secs(5), events);
    catalog.list(false).await;
    assert_eq!(catalog.stands("E:").await, Some(false), "no such folder");
    fs::create_dir(&stick).expect("mkdir");
    assert_eq!(catalog.stands("E:").await, Some(true));
    super::lock(&catalog.known).standing.insert("E:".to_owned());
    assert_eq!(catalog.stands("E:").await, None);
    assert_eq!(catalog.stands("X:").await, None, "on no list");
}
