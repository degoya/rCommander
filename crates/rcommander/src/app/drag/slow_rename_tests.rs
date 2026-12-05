//! Renaming by a slow second click on a name through `apply`, without a window (RC-120-03). The
//! timer is not waited for: a test sends its [`DragMsg::RenameDue`] itself.
//!
//! The listing of `tree()`: row 0 is `..`, then `inner`, `outer`, `f00.txt` ... `f39.txt`.

use std::time::Instant;

use iced::{Point, keyboard::Modifiers};
use rc_engine::PanelId;

use crate::app::{
    Message,
    drag::DragMsg,
    file_ops::FileOpsMsg,
    harness::Harness,
    tests::{cursor_name, tree},
};

const LEFT: PanelId = PanelId::Left;

/// A harness on `tree()` with the setting on and the cursor on `f00.txt` (row 3).
async fn on_f00() -> (tempfile::TempDir, Harness) {
    let root = tree();
    let mut harness = Harness::headless(root.path()).await;
    harness.send(drag(DragMsg::ClickRenames(true))).await;
    harness.send(Message::Click(LEFT, 3)).await;
    harness.send(drag(DragMsg::Released)).await;
    assert_eq!(cursor_name(&harness, LEFT), "f00.txt");
    (root, harness)
}

fn drag(message: DragMsg) -> Message {
    Message::Drag(message)
}

/// A press on the name of `row` of `panel`, released without a move.
async fn name_click(harness: &mut Harness, panel: PanelId, row: usize) {
    harness.send(drag(DragMsg::NamePress(panel, row))).await;
    harness.send(drag(DragMsg::Released)).await;
}

/// The timer of the last press comes.
async fn due(harness: &mut Harness) {
    let turn = harness.app.drag.slow.turn;
    harness.send(drag(DragMsg::RenameDue(turn))).await;
}

/// The name the rename editor edits, if one is open.
fn editing(harness: &Harness) -> Option<String> {
    harness
        .app
        .file_ops
        .rename
        .as_ref()
        .map(|rename| rename.original.clone())
}

#[tokio::test]
async fn a_slow_second_click_on_the_name_under_the_cursor_opens_the_editor() {
    let root = tree();
    let mut harness = Harness::headless(root.path()).await;
    harness.send(drag(DragMsg::ClickRenames(true))).await;
    // The first click only puts the cursor there.
    name_click(&mut harness, LEFT, 3).await;
    assert!(harness.app.drag.slow.pending.is_none());
    due(&mut harness).await;
    assert_eq!(editing(&harness), None);
    // The second, once the cursor is there, renames when its time comes.
    name_click(&mut harness, LEFT, 3).await;
    assert!(harness.app.drag.slow.pending.is_some());
    due(&mut harness).await;
    assert_eq!(editing(&harness).as_deref(), Some("f00.txt"));
}

#[tokio::test]
async fn a_double_click_ends_it_and_a_press_right_after_one_renames_nothing() {
    let (_root, mut harness) = on_f00().await;
    harness.send(drag(DragMsg::NamePress(LEFT, 3))).await;
    assert!(harness.app.drag.slow.pending.is_some());
    // The second press of a double-click: its click, then the double-click (on a folder, so
    // nothing is started outside the test).
    harness.send(drag(DragMsg::NamePress(LEFT, 3))).await;
    let turn = harness.app.drag.slow.turn;
    harness.send(Message::Open(LEFT, 1)).await;
    assert!(
        harness.app.drag.slow.pending.is_none(),
        "the double-click ends it"
    );
    harness.send(drag(DragMsg::Released)).await;
    harness.send(drag(DragMsg::RenameDue(turn))).await;
    assert_eq!(editing(&harness), None);
    // The third press of a triple click, on the name under the cursor.
    let (_root, mut harness) = on_f00().await;
    harness.app.drag.slow.opened = Some(Instant::now());
    name_click(&mut harness, LEFT, 3).await;
    assert!(harness.app.drag.slow.pending.is_none());
}

#[tokio::test]
async fn a_click_beside_the_name_a_modifier_the_parent_row_or_the_setting_off_rename_nothing() {
    let (_root, mut harness) = on_f00().await;
    // Another column of the row: the row's own click.
    harness.send(Message::Click(LEFT, 3)).await;
    harness.send(drag(DragMsg::Released)).await;
    assert!(harness.app.drag.slow.pending.is_none(), "beside the name");
    for modifiers in [Modifiers::CTRL, Modifiers::SHIFT, Modifiers::ALT] {
        let held = Message::FileOps(FileOpsMsg::Modifiers(modifiers));
        harness.send(held).await;
        name_click(&mut harness, LEFT, 3).await;
        let none = Message::FileOps(FileOpsMsg::Modifiers(Modifiers::empty()));
        harness.send(none).await;
        assert!(harness.app.drag.slow.pending.is_none(), "{modifiers:?}");
        // Ctrl+click toggles the mark; take it back.
        harness.send(Message::Click(LEFT, 3)).await;
        harness.send(drag(DragMsg::Released)).await;
    }
    harness.send(Message::Click(LEFT, 0)).await;
    harness.send(drag(DragMsg::Released)).await;
    name_click(&mut harness, LEFT, 0).await;
    assert!(harness.app.drag.slow.pending.is_none(), "the `..` row");
    harness.send(Message::Click(LEFT, 3)).await;
    harness.send(drag(DragMsg::Released)).await;
    harness.send(drag(DragMsg::ClickRenames(false))).await;
    name_click(&mut harness, LEFT, 3).await;
    assert!(harness.app.drag.slow.pending.is_none(), "the setting off");
    due(&mut harness).await;
    assert_eq!(editing(&harness), None);
}

#[tokio::test]
async fn a_key_another_press_or_the_other_panel_end_it() {
    let (_root, mut harness) = on_f00().await;
    name_click(&mut harness, LEFT, 3).await;
    assert!(harness.app.drag.slow.pending.is_some());
    harness.press("Escape").await;
    due(&mut harness).await;
    assert_eq!(editing(&harness), None, "a key");
    name_click(&mut harness, LEFT, 3).await;
    let stale = harness.app.drag.slow.turn;
    harness.send(Message::Click(LEFT, 5)).await;
    harness.send(drag(DragMsg::Released)).await;
    harness.send(drag(DragMsg::RenameDue(stale))).await;
    assert_eq!(editing(&harness), None, "another press");
    // The cursor of the right panel on `f01.txt`, the left panel active again: a press on the
    // right one only activates it.
    harness.send(Message::Click(PanelId::Right, 4)).await;
    harness.send(drag(DragMsg::Released)).await;
    harness.send(Message::Click(LEFT, 3)).await;
    harness.send(drag(DragMsg::Released)).await;
    name_click(&mut harness, PanelId::Right, 4).await;
    assert!(
        harness.app.drag.slow.pending.is_none(),
        "the inactive panel"
    );
}

#[tokio::test]
async fn a_held_button_or_a_drag_renames_nothing() {
    let (_root, mut harness) = on_f00().await;
    harness.send(drag(DragMsg::NamePress(LEFT, 3))).await;
    assert!(harness.app.drag.slow.pending.is_some());
    due(&mut harness).await;
    assert_eq!(editing(&harness), None, "the button still down");
    harness.send(drag(DragMsg::Released)).await;
    harness.send(drag(DragMsg::NamePress(LEFT, 3))).await;
    harness
        .send(drag(DragMsg::Moved(Point::new(10.0, 10.0))))
        .await;
    harness
        .send(drag(DragMsg::Moved(Point::new(60.0, 10.0))))
        .await;
    assert!(harness.app.drag.slow.pending.is_none(), "a drag ends it");
}
