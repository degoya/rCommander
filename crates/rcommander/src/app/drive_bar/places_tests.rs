use std::path::{Path, PathBuf};

use rc_engine::{Command, Drive, DriveGroup, DriveKind, DriveState, PanelId, VfsPath};

use super::{Place, build, show};

fn none(_: &str) -> Option<PathBuf> {
    None
}

fn all(_: &Path) -> bool {
    true
}

fn names(places: &[Place]) -> Vec<&str> {
    places.iter().map(|place| place.name.as_str()).collect()
}

fn drive(id: &str, group: DriveGroup) -> Drive {
    Drive {
        id: id.to_owned(),
        group,
        kind: DriveKind::Fixed,
        label: id.to_owned(),
        root: Some(VfsPath::local(id)),
        state: DriveState::Ready,
        volume: None,
        space: None,
        folder: Vec::new(),
        favourite: false,
        folder_buttons: Vec::new(),
        terminal: false,
        remote: None,
    }
}

#[test]
fn macos_lists_home_the_three_folders_and_applications() {
    let places = build(Path::new("/Users/ann"), true, none, all);
    assert_eq!(
        names(&places),
        ["ann", "Desktop", "Documents", "Downloads", "Applications"]
    );
}

#[test]
fn other_systems_list_pictures_music_and_videos_instead() {
    let places = build(Path::new("/home/ann"), false, none, all);
    assert_eq!(
        names(&places),
        [
            "ann",
            "Desktop",
            "Documents",
            "Downloads",
            "Pictures",
            "Music",
            "Videos"
        ]
    );
}

#[test]
fn a_folder_that_does_not_exist_is_left_out() {
    let places = build(Path::new("/home/ann"), false, none, |path| {
        !path.ends_with("Music")
    });
    assert!(!names(&places).contains(&"Music"));
    assert!(names(&places).contains(&"Videos"));
}

#[test]
fn a_localized_or_moved_folder_is_where_the_system_keeps_it() {
    let located = |name: &str| (name == "Pictures").then(|| PathBuf::from("/data/Bilder"));
    let places = build(Path::new("/home/ann"), false, located, all);
    let pictures = places
        .iter()
        .find(|place| place.path == Path::new("/data/Bilder"))
        .expect("the moved folder");
    assert_eq!(pictures.name, "Bilder");
}

#[test]
fn a_folder_that_is_one_listed_before_stands_once() {
    let located = |name: &str| (name == "Desktop").then(|| PathBuf::from("/home/ann"));
    let places = build(Path::new("/home/ann"), false, located, all);
    assert_eq!(places.iter().filter(|place| place.name == "ann").count(), 1);
    assert!(!names(&places).contains(&"Desktop"));
}

#[test]
fn a_local_panel_just_shows_the_folder() {
    let commands = show(
        PanelId::Left,
        PanelId::Left,
        Path::new("/Users/ann/Documents"),
        true,
        &[drive("/", DriveGroup::Drives)],
    );
    assert_eq!(
        commands,
        [Command::Navigate {
            panel: Some(PanelId::Left),
            path: "/Users/ann/Documents".into()
        }]
    );
}

#[test]
fn the_other_panel_becomes_active_first() {
    let commands = show(
        PanelId::Right,
        PanelId::Left,
        Path::new("/Users/ann"),
        true,
        &[],
    );
    assert_eq!(
        commands[0],
        Command::SwitchActivePanel {
            panel: Some(PanelId::Right)
        }
    );
    assert_eq!(commands.len(), 2);
}

#[cfg(not(windows))]
#[test]
fn from_an_archive_or_a_server_the_drive_holding_the_folder_is_changed_to_first() {
    let drives = [
        drive("/", DriveGroup::Drives),
        drive("/Users/ann", DriveGroup::Drives),
        drive("/Volumes/Backup", DriveGroup::Drives),
        drive("wsl:Ubuntu", DriveGroup::Wsl),
    ];
    let commands = show(
        PanelId::Left,
        PanelId::Left,
        Path::new("/Users/ann/Documents"),
        false,
        &drives,
    );
    assert_eq!(
        commands,
        [
            Command::ChangeDrive {
                panel: Some(PanelId::Left),
                drive: "/Users/ann".into()
            },
            Command::Navigate {
                panel: Some(PanelId::Left),
                path: "/Users/ann/Documents".into()
            }
        ],
        "the longest mount point that holds the folder, not `/` or a drive of another group"
    );
}

#[cfg(not(windows))]
#[test]
fn away_from_the_disks_a_folder_no_drive_holds_is_not_shown() {
    let away = show(
        PanelId::Right,
        PanelId::Left,
        Path::new("/Applications"),
        false,
        &[drive("wsl:Ubuntu", DriveGroup::Wsl)],
    );
    assert!(away.is_empty(), "it would name a place of the server");
    let drives = [drive("/Users/ann", DriveGroup::Drives)];
    let neighbour = show(
        PanelId::Left,
        PanelId::Left,
        Path::new("/Users/annabel/Documents"),
        false,
        &drives,
    );
    assert!(
        neighbour.is_empty(),
        "/Users/ann does not hold /Users/annabel"
    );
}

#[test]
fn a_local_panel_shows_a_folder_whatever_the_drives_are() {
    let commands = show(
        PanelId::Left,
        PanelId::Left,
        Path::new("/Applications"),
        true,
        &[],
    );
    assert_eq!(commands.len(), 1);
}
