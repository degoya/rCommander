//! The favorites column (RC-120-39, from public pull request degoya/rCommander#27 by
//! jheaton141): it stands while its switch is on and the window has room, and a click on an
//! entry shows it in the active panel. The harness has no layout: the row's width is handed
//! over as the window's sensor would.

use std::path::Path;

use rc_engine::{Command, Drive, DriveGroup, DriveKind, DriveState, PanelId, VfsPath};

use super::{column_items, dock, dock_pick};
use crate::app::drive_bar::{
    favorites::{FavoritesMessage, Wanted},
    places::Place,
};
use crate::app::{
    Effect, Message, drive_bar::DriveMessage, harness::Harness, viewer::ViewerMessage,
};

fn entry(id: &str, root: &Path) -> Drive {
    Drive {
        id: id.to_owned(),
        group: DriveGroup::Drives,
        kind: DriveKind::Fixed,
        label: id.to_owned(),
        root: Some(VfsPath::local(root)),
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

/// A harness listing the drive `B:`, its row `width` wide, the favorites column switched on
/// (`on`) by its command's event.
async fn harness(root: &Path, width: f32, on: bool) -> Harness {
    let mut harness = Harness::headless(root).await;
    let drives = vec![entry("B:", Path::new("/elsewhere"))];
    harness
        .send(Message::Drive(DriveMessage::Listed(Ok(drives))))
        .await;
    harness
        .send(Message::Viewer(ViewerMessage::DockWidth(width)))
        .await;
    harness
        .send(Message::Engine(rc_engine::EngineEvent::DockColumn {
            column: rc_engine::DockColumn::Favorites,
            shown: Some(on),
        }))
        .await;
    harness
}

#[tokio::test]
async fn the_column_stands_while_it_is_on_and_has_room() {
    let root = tempfile::tempdir().expect("temp dir");
    let tokens = crate::theme::tokens(false);
    let off = harness(root.path(), 1600.0, false).await;
    assert!(dock(&off.app, tokens).is_none(), "off: no column");
    let narrow = harness(root.path(), 624.0, true).await;
    assert!(
        dock(&narrow.app, tokens).is_none(),
        "the least window: no room"
    );
    let on = harness(root.path(), 1600.0, true).await;
    assert!(dock(&on.app, tokens).is_some());
}

#[tokio::test]
async fn a_click_in_the_column_shows_the_entry_in_the_active_panel() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = harness(root.path(), 1600.0, true).await;
    harness.press("Tab").await;
    assert_eq!(harness.app.active, PanelId::Right);
    let drive = harness.app.drive_bar.drives[0].clone();
    let effects = harness.app.apply(dock_pick(harness.app.active, &drive));
    let mut dispatched = effects.into_iter().filter_map(|effect| match effect {
        Effect::Dispatch(panel, commands) => Some((panel, commands)),
        _ => None,
    });
    let (panel, commands) = dispatched.next().expect("a dispatch");
    assert_eq!(panel, PanelId::Right);
    assert!(commands.contains(&Command::ChangeDrive {
        panel: Some(PanelId::Right),
        drive: "B:".into()
    }));
}

/// A share of the server `nas`, listed after the fixed drive `B:`.
fn nas_share() -> Drive {
    let mut share = entry("/Volumes/Media", Path::new("/Volumes/Media"));
    share.kind = DriveKind::Network;
    share.remote = Some("smb://nas/Media".to_owned());
    share
}

#[tokio::test]
async fn the_sections_setting_picks_the_sections_over_the_groups() {
    let root = tempfile::tempdir().expect("temp dir");
    let tokens = crate::theme::tokens(false);
    let mut harness = harness(root.path(), 1600.0, true).await;
    let drives = vec![entry("B:", Path::new("/b")), nas_share()];
    harness
        .send(Message::Drive(DriveMessage::Listed(Ok(drives))))
        .await;
    let rows = |harness: &Harness| column_items(&harness.app, PanelId::Left, tokens).len();
    assert_eq!(
        rows(&harness),
        3,
        "the drives group: heading, B:, the share"
    );
    harness.app.on_favorites(FavoritesMessage::Read(Wanted {
        sections: true,
        ..Wanted::default()
    }));
    assert_eq!(
        rows(&harness),
        5,
        "Devices heading and B:, Shares heading, the server and its share"
    );
    harness
        .app
        .on_favorites(FavoritesMessage::Read(Wanted::default()));
    assert_eq!(rows(&harness), 3, "off again: the groups");
}

#[tokio::test]
async fn the_standard_folders_head_the_sections_when_both_settings_are_on() {
    let root = tempfile::tempdir().expect("temp dir");
    let tokens = crate::theme::tokens(false);
    let mut harness = harness(root.path(), 1600.0, true).await;
    harness.app.on_favorites(FavoritesMessage::Read(Wanted {
        places: true,
        sections: true,
    }));
    let before = column_items(&harness.app, PanelId::Left, tokens).len();
    harness
        .app
        .on_favorites(FavoritesMessage::Places(vec![Place {
            name: "Documents".to_owned(),
            path: "/home/ann/Documents".into(),
            symbol: "x",
        }]));
    let after = column_items(&harness.app, PanelId::Left, tokens).len();
    assert_eq!(after, before + 2, "a Favorites heading and the folder");
}

#[tokio::test]
async fn a_folded_section_keeps_its_heading_and_hides_its_rows() {
    let root = tempfile::tempdir().expect("temp dir");
    let tokens = crate::theme::tokens(false);
    let mut harness = harness(root.path(), 1600.0, true).await;
    let drives = vec![entry("B:", Path::new("/b")), nas_share()];
    harness
        .send(Message::Drive(DriveMessage::Listed(Ok(drives))))
        .await;
    harness.app.on_favorites(FavoritesMessage::Read(Wanted {
        sections: true,
        ..Wanted::default()
    }));
    let rows = |harness: &Harness| column_items(&harness.app, PanelId::Left, tokens).len();
    assert_eq!(rows(&harness), 5);
    harness
        .app
        .apply(Message::Engine(rc_engine::EngineEvent::FavoritesFold {
            section: rc_engine::FavoritesSection::Shares,
            folded: Some(true),
        }));
    assert_eq!(
        rows(&harness),
        3,
        "the Shares heading stays, its two rows go"
    );
    harness
        .app
        .apply(Message::Engine(rc_engine::EngineEvent::FavoritesMove {
            section: rc_engine::FavoritesSection::Shares,
            before: Some(rc_engine::FavoritesSection::Devices),
        }));
    assert_eq!(rows(&harness), 3, "moving a section changes no count");
}
