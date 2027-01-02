use rc_engine::{Drive, DriveGroup, DriveKind, DriveState};

use super::{DriveAction, context_actions, menu_actions};

fn drive(id: &str, group: DriveGroup, kind: DriveKind) -> Drive {
    Drive {
        id: id.to_owned(),
        group,
        kind,
        label: id.to_owned(),
        root: None,
        state: DriveState::Unknown,
        volume: None,
        space: None,
        folder: Vec::new(),
        favourite: false,
        folder_buttons: Vec::new(),
        terminal: false,
        remote: (kind == DriveKind::Network).then(|| r"\\nas\media".to_owned()),
    }
}

#[test]
fn the_menu_offers_mapping_and_disconnecting_while_a_network_drive_is_there() {
    let local = [drive("C:", DriveGroup::Drives, DriveKind::Fixed)];
    assert_eq!(menu_actions(&local, true), [DriveAction::MapNetwork]);
    let mut both = local.to_vec();
    both.push(drive("Z:", DriveGroup::Drives, DriveKind::Network));
    assert_eq!(
        menu_actions(&both, true),
        [DriveAction::MapNetwork, DriveAction::UnmapNetwork]
    );
    assert!(
        menu_actions(&both, false).is_empty(),
        "not on this platform"
    );
}

#[test]
fn a_drive_s_context_menu_disconnects_only_a_network_drive() {
    let share = drive("Z:", DriveGroup::Drives, DriveKind::Network);
    assert_eq!(
        context_actions(&share, true),
        [DriveAction::MapNetwork, DriveAction::UnmapNetwork]
    );
    let fixed = drive("C:", DriveGroup::Drives, DriveKind::Fixed);
    assert_eq!(context_actions(&fixed, true), [DriveAction::MapNetwork]);
    let distro = drive("Ubuntu", DriveGroup::Wsl, DriveKind::Wsl);
    assert!(context_actions(&distro, true).is_empty());
    assert!(context_actions(&share, false).is_empty());
}
