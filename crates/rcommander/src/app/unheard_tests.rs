//! Who has the function keys, and the way of a key and of a menu entry from the whole window to the
//! open dialog (RC-130-110).

use iced::{
    keyboard::key::Named,
    keyboard::{Key, Modifiers},
    window,
};
use rc_engine::{FileDialog, PanelId};

use super::*;
use crate::app::{
    context_menu::{Choice, ContextMessage},
    dialog_windows::DialogWindows,
    harness::{self, Harness, Window},
};

const LEFT: PanelId = PanelId::Left;

fn open_dialog(harness: &Harness) -> Option<FileDialog> {
    harness
        .app
        .file_ops
        .dialog
        .as_ref()
        .map(|dialog| dialog.kind)
}

/// The app in a window of its own that has the keyboard, its dialogs in theirs.
async fn in_windows() -> (tempfile::TempDir, Harness) {
    let root = harness::tree(&[("a.txt", "x"), ("b.txt", "x")]);
    let mut harness = Harness::headless(root.path()).await;
    let main = window::Id::unique();
    harness.app.dialog_windows = DialogWindows::new(main, Vec::new());
    harness.app.dialog_windows.own = true;
    harness.app.dialog_windows.focus(main, true);
    (root, harness)
}

/// Each function key of the lower bar, pressed in the drawn window, opens its dialog.
#[tokio::test]
async fn the_function_keys_open_their_dialogs_from_the_whole_window() {
    for (key, dialog) in [
        (Named::F5, FileDialog::Copy),
        (Named::F6, FileDialog::Move),
        (Named::F7, FileDialog::Mkdir),
        (Named::F8, FileDialog::Delete),
    ] {
        let root = harness::tree(&[("a.txt", "x"), ("b.txt", "x")]);
        let mut harness = Harness::headless(root.path()).await;
        let mut window = Window::new().await;
        window.keys(&mut harness, "ArrowDown").await;
        window
            .press(&mut harness, Key::Named(key), Modifiers::empty())
            .await;
        assert_eq!(open_dialog(&harness), Some(dialog), "{key:?}");
    }
}

/// A menu opened and closed again in the drawn window leaves the keys with the panels.
#[tokio::test]
async fn after_a_menu_the_function_keys_work_on() {
    let root = harness::tree(&[("a.txt", "x")]);
    let mut harness = Harness::headless(root.path()).await;
    let mut window = Window::new().await;
    window.keys(&mut harness, "ArrowDown").await;
    for open in ["Alt+F1", "Shift+F10"] {
        harness.press(open).await;
        window.keys(&mut harness, "Escape").await;
        window
            .press(&mut harness, Key::Named(Named::F5), Modifiers::empty())
            .await;
        assert_eq!(open_dialog(&harness), Some(FileDialog::Copy), "{open}");
        harness.press("Escape").await;
        assert_eq!(open_dialog(&harness), None);
    }
}

/// "Copy to..." of the context menu takes the same way as F5.
#[tokio::test]
async fn the_context_menus_copy_opens_the_dialog() {
    let root = harness::tree(&[("a.txt", "x")]);
    let mut harness = Harness::headless(root.path()).await;
    harness.press("ArrowDown").await;
    let copy = Choice::Key(harness::chord("F5"));
    harness
        .send(Message::ContextMenu(ContextMessage::Pick(LEFT, copy)))
        .await;
    assert_eq!(open_dialog(&harness), Some(FileDialog::Copy));
}

#[tokio::test]
async fn a_function_key_names_what_has_the_keys() {
    let (_root, mut harness) = in_windows().await;
    let f5 = Message::Key(harness::chord("F5"));
    assert_eq!(harness.app.key_holder(&f5), None, "the panels have them");
    harness.press("Alt+F1").await;
    assert_eq!(
        harness.app.key_holder(&f5),
        Some(Holder::Menu("drive menu"))
    );
    let typed = Message::Key(harness::chord("a"));
    assert_eq!(harness.app.key_holder(&typed), None, "a letter is no loss");
    let close = Message::Key(harness::chord("F10"));
    assert_eq!(harness.app.key_holder(&close), None, "F10 closes the menu");
}

/// A dialog whose window never came to the screen is named as just that.
#[tokio::test]
async fn a_dialog_without_its_window_is_named() {
    let (_root, mut harness) = in_windows().await;
    harness.press("F7").await;
    let f5 = Message::Key(harness::chord("F5"));
    assert_eq!(
        harness.app.key_holder(&f5),
        Some(Holder::Dialog(DialogWindow::NewItem, false))
    );
}

#[tokio::test]
async fn keys_that_do_not_read_are_told_beside_an_earlier_notice() {
    let (_root, harness) = Harness::temp().await;
    let engine = harness.app.engine();
    let (read, notice) = keymap(engine, None).await;
    assert_eq!((read, notice), (Keymap::standard(), None));
    let earlier = Some("earlier".to_owned());
    assert_eq!(keymap(engine, earlier.clone()).await.1, earlier);
}
