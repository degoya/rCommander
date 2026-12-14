use rc_engine::{Drive, DriveGroup, DriveKind, DriveState, PanelId, VfsPath};

use super::Press;
use crate::app::{
    Effect, Message,
    drive_bar::{DriveMessage, favorites::FavoritesMessage, network::NetworkForm},
    harness::Harness,
};

fn share(id: &str) -> Drive {
    Drive {
        id: id.to_owned(),
        group: DriveGroup::Drives,
        kind: DriveKind::Network,
        label: id.to_owned(),
        root: Some(VfsPath::local(format!("{id}\\"))),
        state: DriveState::Ready,
        volume: None,
        space: None,
        folder: Vec::new(),
        favourite: false,
        folder_buttons: Vec::new(),
        terminal: false,
        remote: Some(format!(r"\\nas\{id}")),
    }
}

/// A window that lists the network drives `Y:` and `Z:`.
async fn harness() -> (tempfile::TempDir, Harness) {
    let (root, mut harness) = Harness::temp().await;
    harness.app.drive_bar.network = true;
    let drives = vec![share("Y:"), share("Z:")];
    harness
        .send(Message::Drive(DriveMessage::Listed(Ok(drives))))
        .await;
    (root, harness)
}

#[test]
fn windows_asks_in_the_dialog_and_every_other_platform_disconnects_at_once() {
    assert_eq!(Press::on(true), Press::Dialog);
    assert_eq!(Press::on(false), Press::Direct);
    assert_eq!(Press::here(), Press::on(cfg!(windows)));
}

#[tokio::test]
async fn on_windows_a_press_opens_the_disconnect_dialog_on_the_pressed_share() {
    let (_root, mut harness) = harness().await;
    harness.app.active = PanelId::Right;
    let effects = harness.app.share_pressed("Z:".to_owned(), Press::Dialog);
    assert!(effects.is_empty(), "nothing is sent before the dialog asks");
    let dialog = harness.app.drive_bar.dialog.as_ref().expect("the dialog");
    assert_eq!(dialog.panel, PanelId::Right);
    let NetworkForm::Unmap(form) = &dialog.form else {
        panic!("the disconnect dialog");
    };
    assert_eq!(
        form.chosen(),
        Some("Z:"),
        "the pressed share, not the first"
    );
    assert!(!form.in_use);
    let direct = harness.app.share_pressed("Z:".to_owned(), Press::Direct);
    assert_eq!(direct.len(), 1, "the press noted no disconnect on its way");
}

#[tokio::test]
async fn elsewhere_a_press_disconnects_without_a_dialog() {
    let (_root, mut harness) = harness().await;
    let effects = harness.app.share_pressed("Z:".to_owned(), Press::Direct);
    assert!(
        matches!(effects.as_slice(), [Effect::Task(_)]),
        "the command, as a task of its own"
    );
    assert!(harness.app.drive_bar.dialog.is_none());
    let again = harness.app.share_pressed("Z:".to_owned(), Press::Direct);
    assert!(again.is_empty(), "once until the first has answered");
}

#[tokio::test]
async fn the_button_of_a_row_does_what_this_platform_asks_for() {
    let (_root, mut harness) = harness().await;
    let pressed = FavoritesMessage::Eject("Z:".to_owned());
    let effects = harness
        .app
        .apply(Message::Drive(DriveMessage::Favorites(pressed)));
    let dialog = Press::here() == Press::Dialog;
    assert_eq!(harness.app.drive_bar.dialog.is_some(), dialog);
    assert_eq!(effects.is_empty(), dialog);
}
