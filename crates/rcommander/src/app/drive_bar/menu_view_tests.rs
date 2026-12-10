//! The favorites column (RC-120-39, from public pull request degoya/rCommander#27 by
//! jheaton141): it stands while its switch is on and the window has room, and a click on an
//! entry shows it in the active panel. The harness has no layout: the row's width is handed
//! over as the window's sensor would.

use std::path::Path;

use rc_engine::{Command, Drive, DriveGroup, DriveKind, DriveState, PanelId, VfsPath};

use super::{dock, dock_pick};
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
