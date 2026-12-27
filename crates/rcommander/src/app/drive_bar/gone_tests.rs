//! When a panel may leave an unplugged drive, and what it takes along (RC-130-93). Whether a drive
//! is gone is the engine's to say and tested there (`commands/leave_drive_tests.rs`).

use rc_engine::{ChecksumDialog, Command, EngineEvent, PanelId};
use tempfile::TempDir;

use super::DriveMessage;
use crate::app::{
    Effect, Message,
    cmdline::{Search, SearchKind},
    file_ops::{FileOpsMsg, FollowUp, Submitted},
    harness::{Harness, chord, tree},
    keys::PromptKind,
};

const LEFT: PanelId = PanelId::Left;
const RIGHT: PanelId = PanelId::Right;

/// Both panels on a folder with `notes.txt`, the left one active, its cursor on the file.
async fn harness() -> (TempDir, Harness) {
    let root = tree(&[("notes.txt", "notes")]);
    let mut harness = Harness::headless(root.path()).await;
    harness.press("ArrowDown").await;
    let cursor = harness.app.pane(LEFT).state.cursor_entry();
    assert_eq!(cursor.map(|entry| entry.name.as_str()), Some("notes.txt"));
    (root, harness)
}

/// The panels sent off their drive when the engine says both have lost it.
fn sent(harness: &mut Harness) -> Vec<PanelId> {
    let lost = Message::Drive(DriveMessage::Lost(vec![LEFT, RIGHT]));
    harness
        .app
        .apply(lost)
        .into_iter()
        .map(|effect| match effect {
            Effect::Dispatch(to, commands) => {
                assert_eq!(commands, [Command::LeaveDrive { panel: Some(to) }]);
                to
            }
            _ => panic!("only commands through the queue"),
        })
        .collect()
}

#[tokio::test]
async fn a_panel_nobody_works_on_leaves_through_the_queue() {
    let (_root, mut harness) = harness().await;
    harness.app.drive_bar.asking_gone = true;
    assert_eq!(sent(&mut harness), [LEFT, RIGHT]);
    assert!(!harness.app.drive_bar.asking_gone, "the next look asks");
}

/// Copy, move, new folder, delete, pack, rename and multi-rename: what is open names its files by
/// the panel's folder, so the panel waits until it is closed.
#[tokio::test]
async fn an_open_dialog_keeps_the_panel_on_its_folder() {
    for keys in ["F5", "F6", "F7", "F8", "Alt+F5", "Shift+F6", "Ctrl+M"] {
        let (_root, mut harness) = harness().await;
        harness.press(keys).await;
        assert_eq!(sent(&mut harness), [], "{keys}");
        harness.press("Escape").await;
        assert_eq!(sent(&mut harness), [LEFT, RIGHT], "{keys} closed");
    }
}

#[tokio::test]
async fn a_checksum_form_and_a_prompt_keep_it_too() {
    let (_root, mut harness) = harness().await;
    let _ = harness
        .app
        .open_checksum_dialog(LEFT, ChecksumDialog::Create);
    assert_eq!(sent(&mut harness), []);
    harness.app.checksum = None;
    let _ = harness.app.open_prompt(LEFT, PromptKind::Path);
    assert_eq!(sent(&mut harness), []);
    harness.press("Escape").await;
    assert_eq!(sent(&mut harness), [LEFT, RIGHT]);
}

/// A typed line runs in the active panel's folder; the other panel may go.
#[tokio::test]
async fn a_typed_command_line_keeps_the_active_panel() {
    let (_root, mut harness) = harness().await;
    harness.app.cmdline.text = "del *.tmp".to_owned();
    assert_eq!(sent(&mut harness), [RIGHT]);
    harness.app.cmdline.text.clear();
    harness.app.cmdline.search = Some(Search {
        panel: LEFT,
        kind: SearchKind::Find,
        text: "no".to_owned(),
        quick: true,
    });
    assert_eq!(sent(&mut harness), [], "the quick search has the letters");
}

/// OK closed the dialog, the queue has not taken the command yet: its names are still read by the
/// panel's folder.
#[tokio::test]
async fn a_command_on_its_way_to_the_queue_keeps_it() {
    let (_root, mut harness) = harness().await;
    harness.press("F7").await;
    let effects = harness.app.apply(Message::Key(chord("Enter")));
    assert!(matches!(effects.as_slice(), [Effect::Ops(_)]));
    for effect in effects {
        drop(harness.app.perform(effect));
    }
    assert_eq!(sent(&mut harness), []);
    let answer = Submitted {
        folders: Vec::new(),
        panel: LEFT,
        follow: FollowUp::Refresh,
        background: false,
        result: Err("io"),
        detail: None,
        refused: None,
        asked: None,
        last_copies: None,
    };
    let answer = Message::FileOps(FileOpsMsg::Submitted(Box::new(answer)));
    let _ = harness.app.apply(answer);
    assert_eq!(sent(&mut harness), [LEFT, RIGHT]);
}

/// The status bar names the drive, and what was begun while the panel moved is not run against the
/// new folder.
#[tokio::test]
async fn the_note_names_the_drive_and_a_late_dialog_closes() {
    let (_root, mut harness) = harness().await;
    harness.press("Alt+F5").await;
    assert!(harness.app.archive.is_some());
    harness.app.cmdline.text = "del *.tmp".to_owned();
    let left = EngineEvent::DriveLeft {
        panel: LEFT,
        drive: "E:".to_owned(),
    };
    harness.send(Message::Engine(left)).await;
    let info = harness.app.info.as_deref().unwrap_or_default();
    assert!(info.contains("E:"), "{info}");
    assert!(harness.app.archive.is_none());
    assert_eq!(harness.app.cmdline.text, "");
}
