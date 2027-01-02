use iced::mouse;
use rc_engine::{Drive, DriveGroup, DriveKind, DriveState, PanelId, VfsPath};

use super::{MapForm, NetworkEntry, NetworkForm, NetworkMsg, Phase, UnmapForm, free_letters};
use crate::app::{
    Effect, Message,
    drive_bar::{DriveMessage, actions::DriveAction, view::display_name},
    harness::{Harness, Window},
};

fn drive(id: &str, kind: DriveKind, remote: Option<&str>) -> Drive {
    Drive {
        id: id.to_owned(),
        group: DriveGroup::Drives,
        kind,
        label: id.to_owned(),
        root: Some(VfsPath::local(format!("{id}\\"))),
        state: DriveState::Unknown,
        volume: None,
        space: None,
        folder: Vec::new(),
        favourite: false,
        folder_buttons: Vec::new(),
        terminal: false,
        remote: remote.map(str::to_owned),
    }
}

/// `C:`, and the network drives `Y:` and `Z:`.
fn drives() -> Vec<Drive> {
    vec![
        drive("C:", DriveKind::Fixed, None),
        drive("Y:", DriveKind::Network, Some(r"\\nas\media")),
        drive("Z:", DriveKind::Network, Some(r"\\nas\backup")),
    ]
}

async fn harness() -> (tempfile::TempDir, Harness) {
    let (root, mut harness) = Harness::temp().await;
    // The menus offer the actions as on Windows.
    harness.app.drive_bar.network = true;
    harness
        .send(Message::Drive(DriveMessage::Listed(Ok(drives()))))
        .await;
    (root, harness)
}

fn network(message: NetworkMsg) -> Message {
    Message::Drive(DriveMessage::Network(message))
}

/// The engine's answer to the open dialog.
fn finished(harness: &Harness, result: Result<(), &'static str>) -> Message {
    let dialog = harness.app.drive_bar.dialog.as_ref().expect("a dialog");
    network(NetworkMsg::Finished(dialog.generation, result))
}

fn form(harness: &Harness) -> &NetworkForm {
    &harness
        .app
        .drive_bar
        .dialog
        .as_ref()
        .expect("a dialog")
        .form
}

#[test]
fn the_map_form_offers_the_free_letters_and_proposes_the_last() {
    let letters = free_letters(&drives());
    assert_eq!(letters.len(), 23);
    assert!(!letters.contains(&'C') && !letters.contains(&'Z'));
    let form = MapForm::new(&drives());
    assert_eq!(form.letter, Some('X'));
    assert!(
        form.reconnect,
        "kept across sign-ins, as Windows' dialog does"
    );
    let full: Vec<Drive> = ('A'..='Z')
        .map(|letter| drive(&format!("{letter}:"), DriveKind::Fixed, None))
        .collect();
    assert_eq!(MapForm::new(&full).letter, None);
}

#[test]
fn the_unmap_form_lists_the_network_drives_with_the_chosen_one() {
    let form = UnmapForm::new(&drives(), Some("Z:"));
    let entry = |id: &str, remote: &str| NetworkEntry {
        id: id.to_owned(),
        label: id.to_owned(),
        remote: remote.to_owned(),
    };
    assert_eq!(
        form.drives,
        [entry("Y:", r"\\nas\media"), entry("Z:", r"\\nas\backup")]
    );
    assert_eq!(form.chosen(), Some("Z:"));
    assert_eq!(UnmapForm::new(&drives(), Some("C:")).chosen(), Some("Y:"));
    assert_eq!(UnmapForm::new(&drives()[..1], None).chosen(), None);
}

/// RC-110-40: where the system chooses the mount point (macOS) Connect needs no letter, and the
/// command carries none.
#[tokio::test]
async fn a_share_mounted_at_a_mount_point_is_connected_without_a_letter() {
    let full: Vec<Drive> = ('A'..='Z')
        .map(|letter| drive(&format!("{letter}:"), DriveKind::Fixed, None))
        .collect();
    assert!(!MapForm::with_mount_points(&full, false).ready());
    assert!(MapForm::with_mount_points(&full, true).ready());

    let (_root, mut harness) = harness().await;
    harness
        .send(Message::Drive(DriveMessage::Run(
            PanelId::Left,
            DriveAction::MapNetwork,
            None,
        )))
        .await;
    if let Some(dialog) = harness.app.drive_bar.dialog.as_mut()
        && let NetworkForm::Map(map) = &mut dialog.form
    {
        map.mount_points = true;
        map.letter = None;
    }
    harness
        .send(network(NetworkMsg::Remote("smb://nas/photos".into())))
        .await;
    let effects = harness.app.apply(network(NetworkMsg::Confirm));
    assert!(matches!(effects.as_slice(), [Effect::Task(_)]));
    let NetworkForm::Map(map) = form(&harness) else {
        panic!("the map dialog");
    };
    assert_eq!(map.phase, Phase::Running);
}

/// On macOS the disconnect dialog names a share by its volume, not by its mount point.
#[test]
fn the_unmap_form_names_a_mounted_share_by_its_volume() {
    let mut share = drive(
        "/Volumes/media",
        DriveKind::Network,
        Some("smb://nas/media"),
    );
    share.label = "media".to_owned();
    let form = UnmapForm::new(&[share], None);
    assert_eq!(form.chosen(), Some("/Volumes/media"));
    assert_eq!(form.chosen_label(), Some("media"));
}

/// Acceptance (window half): open files - the question, then the forced disconnect.
#[tokio::test]
async fn open_files_turn_the_dialog_into_the_question_to_disconnect_anyway() {
    let (_root, mut harness) = harness().await;
    harness
        .send(Message::Drive(DriveMessage::Run(
            PanelId::Left,
            DriveAction::UnmapNetwork,
            Some("Z:".into()),
        )))
        .await;
    let effects = harness.app.apply(network(NetworkMsg::Confirm));
    assert!(matches!(effects.as_slice(), [Effect::Task(_)]));
    let NetworkForm::Unmap(unmap) = form(&harness) else {
        panic!("the disconnect dialog");
    };
    assert_eq!(unmap.phase, Phase::Running);
    assert!(
        harness.app.apply(network(NetworkMsg::Confirm)).is_empty(),
        "once while on its way"
    );

    harness
        .send(finished(&harness, Err("network_drive_in_use")))
        .await;
    let NetworkForm::Unmap(unmap) = form(&harness) else {
        panic!("the disconnect dialog");
    };
    assert!(unmap.in_use && unmap.phase == Phase::Editing, "{unmap:?}");
    let nothing = iced::widget::Space::new()
        .width(iced::Fill)
        .height(iced::Fill)
        .into();
    let layer =
        crate::app::drive_bar::with_menu(&harness.app, nothing, crate::theme::tokens(false));
    let sent = crate::app::field_walk::settle_probe::waits(layer, "Disconnect anyway").await;
    assert!(
        matches!(
            &sent[..],
            [Message::Drive(DriveMessage::Network(NetworkMsg::Force(drive)))] if drive == "Z:"
        ),
        "{sent:?}"
    );
    // The button that asked is no yes, however often it is pressed.
    let again = harness.app.apply(network(NetworkMsg::Confirm));
    assert!(again.is_empty(), "{} effects", again.len());

    // Another drive chosen: the question was about the last one.
    harness.press("ArrowUp").await;
    let NetworkForm::Unmap(unmap) = form(&harness) else {
        panic!("the disconnect dialog");
    };
    assert_eq!((unmap.chosen(), unmap.in_use), (Some("Y:"), false));
    for answer in sent {
        let stale = harness.app.apply(answer);
        assert!(stale.is_empty(), "{} effects", stale.len());
    }

    harness.send(finished(&harness, Ok(()))).await;
    assert!(harness.app.drive_bar.dialog.is_none());
}

#[tokio::test]
async fn a_refusal_shows_in_the_map_dialog_and_a_closed_credential_dialog_does_not() {
    let (_root, mut harness) = harness().await;
    harness
        .send(Message::Drive(DriveMessage::Run(
            PanelId::Right,
            DriveAction::MapNetwork,
            None,
        )))
        .await;
    harness
        .send(network(NetworkMsg::Remote(r"\\nas\photos".into())))
        .await;
    harness.send(network(NetworkMsg::Letter('P'))).await;
    harness.send(network(NetworkMsg::Reconnect(false))).await;
    let NetworkForm::Map(map) = form(&harness) else {
        panic!("the map dialog");
    };
    assert_eq!(
        (map.remote.as_str(), map.letter, map.reconnect),
        (r"\\nas\photos", Some('P'), false)
    );

    harness
        .send(finished(&harness, Err("network_path_not_found")))
        .await;
    let NetworkForm::Map(map) = form(&harness) else {
        panic!("the map dialog");
    };
    assert!(matches!(&map.phase, Phase::Failed(text) if !text.contains("network_path")));

    harness.send(finished(&harness, Err("cancelled"))).await;
    let NetworkForm::Map(map) = form(&harness) else {
        panic!("the map dialog");
    };
    assert_eq!(map.phase, Phase::Editing);

    harness.press("Escape").await;
    assert!(harness.app.drive_bar.dialog.is_none());
}

/// A right click on a network drive opens its context menu; its second entry opens the
/// disconnect dialog on that drive.
#[tokio::test]
async fn a_network_drive_s_context_menu_disconnects_it() {
    let (_root, mut harness) = harness().await;
    harness
        .send(Message::Drive(DriveMessage::Context(
            PanelId::Left,
            "Y:".into(),
        )))
        .await;
    let context = harness
        .app
        .drive_bar
        .context
        .as_ref()
        .expect("a context menu");
    assert_eq!(
        context.actions,
        [DriveAction::MapNetwork, DriveAction::UnmapNetwork]
    );
    let run = DriveMessage::Run(PanelId::Left, DriveAction::UnmapNetwork, Some("Y:".into()));
    for message in [DriveMessage::CloseMenu, run] {
        harness.send(Message::Drive(message)).await;
    }
    assert!(harness.app.drive_bar.context.is_none());
    let NetworkForm::Unmap(unmap) = form(&harness) else {
        panic!("the disconnect dialog");
    };
    assert_eq!(unmap.chosen(), Some("Y:"));
}

/// A right click on a drive in the drive menu opens its context menu in the menu's place.
#[tokio::test]
async fn a_right_click_in_the_drive_menu_opens_the_drive_s_context_menu() {
    let (_root, mut harness) = harness().await;
    let mut window = Window::new().await;
    harness
        .send(Message::Drive(DriveMessage::Switch(PanelId::Left)))
        .await;
    let label = display_name(&drives()[1]);
    let row = window.place(&mut harness, &label, 0.0).await;
    for event in [
        mouse::Event::ButtonPressed(mouse::Button::Right),
        mouse::Event::ButtonReleased(mouse::Button::Right),
    ] {
        window.mouse(&mut harness, row.center(), event).await;
    }
    let bar = &harness.app.drive_bar;
    let open = bar.context.as_ref().map(|open| open.drive.as_str());
    assert_eq!(open, Some("Y:"));
    assert!(bar.menu.is_none());
}

/// RC-080-16: in the drive menu (Alt+F1) Shift+F10 opens the context menu of the drive under the
/// cursor in its place; on an action under the drives it closes the menu, and the context-menu key
/// does the same as Shift+F10.
#[tokio::test]
async fn shift_f10_in_the_drive_menu_opens_the_drive_s_context_menu() {
    let (_root, mut harness) = harness().await;
    let mut window = Window::new().await;
    harness
        .send(Message::Drive(DriveMessage::Switch(PanelId::Left)))
        .await;
    window.keys(&mut harness, "End").await;
    window.keys(&mut harness, "Shift+F10").await;
    assert!(
        harness.app.drive_bar.context.is_none(),
        "an action has none"
    );
    assert!(harness.app.drive_bar.menu.is_none(), "it closes the menu");

    harness
        .send(Message::Drive(DriveMessage::Switch(PanelId::Left)))
        .await;
    window.keys(&mut harness, "Home").await;
    window.keys(&mut harness, "ArrowDown").await;
    window.keys(&mut harness, "Shift+F10").await;
    assert!(harness.app.drive_bar.menu.is_none());
    let context = harness
        .app
        .drive_bar
        .context
        .as_ref()
        .expect("a context menu");
    assert_eq!(
        (context.panel, context.drive.as_str()),
        (PanelId::Left, "Y:")
    );
    window.keys(&mut harness, "Escape").await;
    assert!(harness.app.drive_bar.context.is_none());

    harness
        .send(Message::Drive(DriveMessage::Switch(PanelId::Left)))
        .await;
    window.keys(&mut harness, "ContextMenu").await;
    assert!(harness.app.drive_bar.context.is_some());
}

/// The audit's D8: a dialog closed while its command ran, and the answer closed or failed the
/// dialog opened next. It is the old dialog's and leaves the new one alone.
#[tokio::test]
async fn the_answer_of_a_closed_dialog_leaves_the_next_one_alone() {
    let (_root, mut harness) = harness().await;
    let open = Message::Drive(DriveMessage::Run(
        PanelId::Left,
        DriveAction::MapNetwork,
        None,
    ));
    harness.send(open.clone()).await;
    let old = finished(&harness, Err("network_path_not_found"));
    harness.press("Escape").await;
    harness.send(open).await;
    harness.send(old).await;
    let NetworkForm::Map(map) = form(&harness) else {
        panic!("the map dialog");
    };
    assert_eq!(map.phase, Phase::Editing, "{map:?}");
}
