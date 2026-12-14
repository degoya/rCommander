//! The eject button of a share's row (`panels.favorites_sections`): only where the platform maps
//! network drives.

use rc_engine::{Drive, DriveGroup, DriveKind, DriveState, VfsPath};

use super::{share_face, share_faces};
use crate::app::{
    drive_bar::sections::{Host, Named},
    harness::Harness,
};

fn share() -> Drive {
    Drive {
        id: "/Volumes/media".to_owned(),
        group: DriveGroup::Drives,
        kind: DriveKind::Network,
        label: "media".to_owned(),
        root: Some(VfsPath::local("/Volumes/media")),
        state: DriveState::Ready,
        volume: None,
        space: None,
        folder: Vec::new(),
        favourite: false,
        folder_buttons: Vec::new(),
        remote: Some("smb://nas/media".to_owned()),
        terminal: false,
    }
}

#[test]
fn a_share_carries_its_id_for_the_eject_where_network_drives_are_mapped() {
    let face = share_face(&share(), "media", 0.0, true);
    assert_eq!(face.eject.as_deref(), Some("/Volumes/media"));
}

#[test]
fn a_share_has_no_eject_where_the_platform_maps_no_network_drives() {
    assert_eq!(share_face(&share(), "media", 0.0, false).eject, None);
}

#[tokio::test]
async fn the_networks_flag_of_the_bar_decides_the_eject_of_every_share_face() {
    let (_root, mut harness) = Harness::temp().await;
    let drive = share();
    let host = Host {
        host: "nas".to_owned(),
        shares: vec![Named {
            drive: &drive,
            name: "media".to_owned(),
        }],
    };
    harness.app.drive_bar.network = true;
    let faces = share_faces(&harness.app, &host);
    assert_eq!(faces[0].1.eject.as_deref(), Some("/Volumes/media"));
    harness.app.drive_bar.network = false;
    assert_eq!(share_faces(&harness.app, &host)[0].1.eject, None);
}
