//! The name field through the real widgets of the window: it has the keyboard at once, its text is
//! marked. Enter, Tab and a press elsewhere take the name, Escape drops it.

use iced::{
    Point,
    keyboard::{Key, Modifiers, key::Named},
};
use rc_engine::{Command, ConnectionDraft};

use super::super::{Pending, TreeItem, view::TREE_SCROLL_ID};
use crate::{
    app::{
        Effect,
        harness::{Harness, Window},
    },
    theme::cubes::lists::TREE_ROW,
};

fn name(harness: &Harness) -> Option<&str> {
    match &harness.app.connections.as_ref()?.pending {
        Some(Pending::Name { text, .. }) => Some(text),
        _ => None,
    }
}

/// The manager with one connection, the cursor on it.
async fn opened() -> (tempfile::TempDir, Harness) {
    let (root, mut harness) = Harness::temp_with_db().await;
    let command = Command::CreateConnection {
        folder_id: None,
        connection: ConnectionDraft::new("web", "example.org"),
    };
    let made = harness.app.engine().dispatch(command).await;
    made.expect("connection");
    harness.press("Ctrl+F").await;
    harness.settle().await;
    (root, harness)
}

#[tokio::test]
async fn the_field_has_the_keys_at_once_with_its_text_marked() {
    for key in ["F2", "F7"] {
        let (_root, mut harness) = opened().await;
        harness.press(key).await;
        let mut window = Window::new().await;
        window.operate(&harness, &mut super::GiveKeys::default());
        window.write(&mut harness, "x").await;
        assert_eq!(name(&harness), Some("x"), "{key}: typed over the old name");
        window
            .press(&mut harness, Key::Named(Named::Escape), Modifiers::empty())
            .await;
        assert_eq!(name(&harness), None, "{key}");
        assert!(harness.app.connections.is_some(), "the manager stays");
    }
}

#[tokio::test]
async fn enter_takes_the_name() {
    let (_root, mut harness) = opened().await;
    harness.press("F2").await;
    let mut window = Window::new().await;
    window.operate(&harness, &mut super::GiveKeys::default());
    window.write(&mut harness, "x").await;
    window
        .press(&mut harness, Key::Named(Named::Enter), Modifiers::empty())
        .await;
    harness.settle().await;
    let manager = harness.app.connections.as_ref().expect("open");
    assert!(manager.pending.is_none());
    assert_eq!(manager.tree.tree.connections[0].name, "x");
}

/// Two connections, "web" and "api" below it, the cursor on "web" and its name open with `text` in it.
async fn renaming(text: &str) -> (tempfile::TempDir, Harness, Window) {
    let (root, mut harness) = opened().await;
    let command = Command::CreateConnection {
        folder_id: None,
        connection: ConnectionDraft::new("api", "example.org"),
    };
    let made = harness.app.engine().dispatch(command).await;
    made.expect("connection");
    harness.settle().await;
    let manager = harness.app.connections.as_mut().expect("open");
    let web = manager.tree.rows().into_iter().map(|row| row.item);
    let web = web
        .into_iter()
        .find(|item| manager.tree.name_of(*item) == "web");
    manager.tree.cursor = web;
    harness.press("F2").await;
    let mut window = Window::new().await;
    window.operate(&harness, &mut super::GiveKeys::default());
    typed(&mut window, &mut harness, text).await;
    (root, harness, window)
}

/// Types `text`, a key at a time.
async fn typed(window: &mut Window, harness: &mut Harness, text: &str) {
    for letter in text.chars() {
        window.write(harness, letter.encode_utf8(&mut [0; 4])).await;
    }
}

/// Presses the row `at` of the tree; far down is the empty room below the rows.
async fn press_row(window: &mut Window, harness: &mut Harness, at: f32) {
    let list = window.bounds(harness, TREE_SCROLL_ID.into());
    let list = list.expect("the tree's list");
    let place = Point::new(list.x + 100.0, list.y + (at + 0.5) * TREE_ROW);
    window.button(harness, place, true).await;
    window.button(harness, place, false).await;
    harness.settle().await;
}

async fn tab(window: &mut Window, harness: &mut Harness) {
    window
        .press(harness, Key::Named(Named::Tab), Modifiers::empty())
        .await;
    harness.settle().await;
}

/// The names in the tree, and the one at the cursor.
fn names(harness: &Harness) -> (Vec<String>, String) {
    let manager = harness.app.connections.as_ref().expect("open");
    let of = |item: TreeItem| manager.tree.name_of(item);
    let mut all: Vec<String> = manager.tree.rows().iter().map(|row| of(row.item)).collect();
    all.sort();
    (all, manager.tree.current().map(of).unwrap_or_default())
}

fn note(harness: &Harness) -> Option<&(String, bool)> {
    harness.app.connections.as_ref()?.note.as_ref()
}

#[tokio::test]
async fn tab_and_a_press_elsewhere_take_the_name() {
    let (_root, mut harness, mut window) = renaming("new").await;
    tab(&mut window, &mut harness).await;
    assert_eq!(name(&harness), None);
    assert_eq!(
        names(&harness),
        (vec!["api".into(), "new".into()], "new".into())
    );

    // Below the rows the cursor stays, on another row it goes there and is not taken back.
    for (at, cursor) in [(6.0, "new"), (1.0, "api")] {
        let (_root, mut harness, mut window) = renaming("new").await;
        press_row(&mut window, &mut harness, at).await;
        assert_eq!(name(&harness), None);
        assert_eq!(
            names(&harness),
            (vec!["api".into(), "new".into()], cursor.into())
        );
    }
}

#[tokio::test]
async fn a_new_folder_is_made_when_its_field_is_left() {
    let (_root, mut harness) = opened().await;
    harness.press("F7").await;
    let mut window = Window::new().await;
    window.operate(&harness, &mut super::GiveKeys::default());
    typed(&mut window, &mut harness, "work").await;
    tab(&mut window, &mut harness).await;
    assert_eq!(
        names(&harness),
        (vec!["web".into(), "work".into()], "work".into())
    );
}

#[tokio::test]
async fn a_name_that_is_taken_stands_in_the_field_again() {
    let (_root, mut harness, mut window) = renaming("api").await;
    tab(&mut window, &mut harness).await;
    assert_eq!(name(&harness), Some("api"), "still open");
    assert!(note(&harness).is_some_and(|(_, error)| *error));
    window.operate(&harness, &mut super::GiveKeys::default());
    window
        .press(&mut harness, Key::Named(Named::Escape), Modifiers::empty())
        .await;
    assert_eq!(name(&harness), None);

    // Whoever went on to another row is told, and is not brought back.
    let (_root, mut harness, mut window) = renaming("api").await;
    press_row(&mut window, &mut harness, 1.0).await;
    assert_eq!(name(&harness), None);
    assert!(note(&harness).is_some_and(|(_, error)| *error));
    assert_eq!(
        names(&harness),
        (vec!["api".into(), "web".into()], "api".into())
    );
}

#[tokio::test]
async fn an_empty_or_unchanged_name_changes_nothing() {
    for text in [" ", "web"] {
        let (_root, mut harness, mut window) = renaming(text).await;
        tab(&mut window, &mut harness).await;
        assert_eq!(name(&harness), None, "{text:?}");
        assert!(note(&harness).is_none(), "{text:?}");
        assert_eq!(
            names(&harness),
            (vec!["api".into(), "web".into()], "web".into())
        );
    }
}

/// The field is reached through the program's own task.
#[test]
fn a_name_asks_for_the_keys() {
    assert!(matches!(super::name_takes_keys(), Effect::Task(_)));
}
