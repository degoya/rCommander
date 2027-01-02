//! A drawn menu through the window: the block's keys, and what of them reaches the app.

use iced::{
    Point, Rectangle, Size,
    keyboard::{Key, Modifiers, key::Named},
};
use rc_engine::PanelId;

use crate::app::{
    Message,
    context_menu::ContextMessage,
    harness::{self, Harness, Window},
};

/// The context menu of `inner/`, drawn, in a window.
async fn opened(root: &std::path::Path) -> (Harness, Window) {
    let mut harness = Harness::headless(root).await;
    let list = Rectangle::new(Point::new(8.0, 90.0), Size::new(588.0, 590.0));
    for message in [
        ContextMessage::Row(PanelId::Left, 1),
        ContextMessage::Measured(Some(list)),
    ] {
        harness.send(Message::ContextMenu(message)).await;
    }
    (harness, Window::new().await)
}

#[tokio::test]
#[cfg_attr(windows, ignore = "a local folder has the Explorer's menu there")]
async fn the_keys_walk_round_the_entries_and_enter_runs_one() {
    let root = harness::tree(&[("inner/", ""), ("a.txt", "x")]);
    let (mut harness, mut window) = opened(root.path()).await;
    // From "Open" round the end and back.
    for key in [Named::ArrowUp, Named::ArrowDown, Named::Enter] {
        assert!(harness.app.context_menu.is_some());
        window
            .press(&mut harness, Key::Named(key), Modifiers::empty())
            .await;
    }
    assert!(harness.app.context_menu.is_none());
    let path = &harness.app.pane(PanelId::Left).state.path.path;
    assert_eq!(path, &root.path().join("inner"), "entered once");
}

#[tokio::test]
#[cfg_attr(windows, ignore = "a local folder has the Explorer's menu there")]
async fn a_key_that_closes_the_menu_is_used_up_and_the_next_one_is_not() {
    let root = harness::tree(&[("inner/", ""), ("a.txt", "x")]);
    let (mut harness, mut window) = opened(root.path()).await;
    window
        .press(&mut harness, Key::Named(Named::Tab), Modifiers::empty())
        .await;
    assert_eq!(harness.app.active, PanelId::Left, "the menu took it");
    window
        .press(&mut harness, Key::Named(Named::Escape), Modifiers::empty())
        .await;
    assert!(harness.app.context_menu.is_none());
    assert!(!harness.app.menu_shut, "the key came and went no further");
    window
        .press(&mut harness, Key::Named(Named::Tab), Modifiers::empty())
        .await;
    assert_eq!(harness.app.active, PanelId::Right);
}
