//! What the sign at the pointer says, and where it lies.

use iced::keyboard::Modifiers;

use super::*;
use crate::app::{
    drag::{DragMsg, DragUi},
    file_ops::FileOpsMsg,
    harness::{self, Harness, Window},
};

const LEFT: PanelId = PanelId::Left;
const RIGHT: PanelId = PanelId::Right;

impl DragUi {
    /// A drag of `names` from `panel` inside the window, also where the system would run it.
    pub(in crate::app) fn show(&mut self, panel: PanelId, names: &[&str]) {
        self.gesture = Gesture::Dragging { panel };
        self.names = names.iter().map(|name| (*name).to_owned()).collect();
    }
}

/// A drag of `a.txt` inside the window, the pointer at `at` over panel `over`.
async fn dragging(over: PanelId, at: Point) -> (tempfile::TempDir, Harness) {
    let root = harness::tree(&[("a.txt", "x"), ("b.txt", "x")]);
    let mut harness = Harness::headless(root.path()).await;
    harness.app.drag.show(LEFT, &["a.txt"]);
    harness.send(Message::Drag(DragMsg::Moved(at))).await;
    harness.send(Message::Hover(over)).await;
    (root, harness)
}

async fn shift(harness: &mut Harness, modifiers: Modifiers) {
    harness
        .send(Message::FileOps(FileOpsMsg::Modifiers(modifiers)))
        .await;
}

#[tokio::test]
async fn it_turns_to_move_as_soon_as_shift_is_down() {
    let (root, mut harness) = dragging(RIGHT, Point::new(700.0, 300.0)).await;
    let dialog = |moves| {
        Some(Drop::Dialog {
            moves,
            folder: root.path().display().to_string(),
        })
    };
    assert_eq!(harness.app.drop_now(), dialog(false));
    assert_eq!(harness.app.drag_hint(), Some(t!("drag.with_shift")));
    shift(&mut harness, Modifiers::SHIFT).await;
    assert_eq!(harness.app.drop_now(), dialog(true));
    assert_eq!(harness.app.drag_hint(), Some(t!("drag.without_shift")));
    shift(&mut harness, Modifiers::empty()).await;
    assert_eq!(harness.app.drop_now(), dialog(false));
    assert!(harness.app.takes_drag(RIGHT) && !harness.app.takes_drag(LEFT));
}

#[tokio::test]
async fn over_its_own_panel_it_says_that_nothing_happens() {
    let (_root, mut harness) = dragging(LEFT, Point::new(100.0, 300.0)).await;
    assert_eq!(harness.app.drop_now(), Some(Drop::Nothing));
    assert!(!harness.app.takes_drag(LEFT) && !harness.app.takes_drag(RIGHT));
    harness.send(Message::Drag(DragMsg::Released)).await;
    assert_eq!(harness.app.drop_now(), None, "gone with the drag");
    assert_eq!(harness.app.drag_hint(), None);
}

#[tokio::test]
async fn escape_ends_the_drag_and_the_release_does_nothing() {
    let (_root, mut harness) = dragging(RIGHT, Point::new(700.0, 300.0)).await;
    shift(&mut harness, Modifiers::SHIFT).await;
    harness.press("Shift+Escape").await;
    assert_eq!(harness.app.drop_now(), None);
    harness.send(Message::Drag(DragMsg::Released)).await;
    assert!(harness.app.file_ops.dialog.is_none());
}

/// It stays inside the window at each of its corners.
#[test]
fn it_never_leaves_the_window() {
    let window = Size::new(1000.0, 800.0);
    let (padding, across, down) = place(Point::new(10.0, 10.0), window);
    assert_eq!((across, down), (Horizontal::Left, Vertical::Top));
    assert!(padding.left > 10.0 && padding.top > 10.0);
    // In the right half it keeps to the right of the pointer, over the target, while it fits.
    let (_, across, _) = place(Point::new(560.0, 10.0), window);
    assert_eq!(across, Horizontal::Left);
    let (padding, across, down) = place(Point::new(990.0, 790.0), window);
    assert_eq!((across, down), (Horizontal::Right, Vertical::Bottom));
    assert!(padding.right > 10.0 && padding.bottom > 10.0);
}

/// The drawn window with the sign takes the release as without it.
#[tokio::test]
async fn the_sign_takes_no_click() {
    let (_root, mut harness) = dragging(RIGHT, Point::new(700.0, 300.0)).await;
    let mut window = Window::new().await;
    window.point(&mut harness, Point::new(900.0, 300.0)).await;
    assert!(
        harness.app.takes_drag(RIGHT),
        "the panel below is still hovered"
    );
}
