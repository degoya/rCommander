//! The keypad while Num Lock is on, as iced tells it under Linux: the key is still called
//! `Delete` or `ArrowUp`, and what it writes - "," or "8" - stands beside it. It writes, and
//! deletes, closes and moves nothing.

use iced::keyboard::key::Named;
use rc_engine::PanelId;

use crate::app::harness::{self, Harness, Window};

#[tokio::test]
async fn in_the_file_list_it_types_into_the_command_line() {
    let root = harness::tree(&[("a.txt", "x"), ("b.txt", "x"), ("c.txt", "x")]);
    let mut harness = Harness::headless(root.path()).await;
    let mut window = Window::new().await;
    window.keys(&mut harness, "ArrowDown").await;
    let cursor = harness.app.pane(PanelId::Left).cursor_row();
    for (named, written) in [
        (Named::Delete, ","),
        (Named::ArrowUp, "8"),
        (Named::Delete, "."),
        (Named::ArrowDown, "2"),
        (Named::Insert, "0"),
    ] {
        window.keypad(&mut harness, named, written).await;
    }
    assert!(
        harness.app.file_ops.dialog.is_none(),
        "asks to delete nothing"
    );
    assert_eq!(harness.app.cmdline.text, ",8.20");
    assert_eq!(harness.app.pane(PanelId::Left).cursor_row(), cursor);
}

/// The keys themselves, Num Lock off, stay what they are.
#[tokio::test]
async fn without_num_lock_it_deletes_as_before() {
    let root = harness::tree(&[("a.txt", "x")]);
    let mut harness = Harness::headless(root.path()).await;
    let mut window = Window::new().await;
    window.keys(&mut harness, "ArrowDown").await;
    window.keys(&mut harness, "Delete").await;
    assert!(harness.app.file_ops.dialog.is_some());
}

#[tokio::test]
async fn in_the_list_of_tabs_it_closes_none() {
    let root = harness::tree(&[("a/", "")]);
    let mut harness = Harness::with_db(root.path()).await;
    let mut window = Window::new().await;
    harness.press("Ctrl+T").await;
    harness.press("Ctrl+Shift+A").await;
    window.keypad(&mut harness, Named::Delete, ",").await;
    assert_eq!(harness.app.tabs.strips[0].len(), 2);
}

#[tokio::test]
async fn in_the_connections_it_asks_to_delete_none() {
    let (_root, mut harness) = Harness::temp_with_db().await;
    let folder = rc_engine::Command::CreateFolder {
        parent_id: None,
        name: "a".into(),
    };
    let made = harness.app.engine().dispatch(folder).await;
    made.expect("made");
    harness.press("Ctrl+F").await;
    harness.settle().await;
    let mut window = Window::new().await;
    let asks = |harness: &Harness| {
        let manager = harness.app.connections.as_ref();
        manager.expect("the manager").pending.is_some()
    };
    window.keys(&mut harness, "Delete").await;
    assert!(asks(&harness), "the key itself does");
    window.keys(&mut harness, "Escape").await;
    assert!(!asks(&harness));
    window.keypad(&mut harness, Named::Delete, ",").await;
    assert!(!asks(&harness));
}

#[cfg(unix)]
#[tokio::test]
async fn in_a_terminal_it_writes_what_stands_on_it() {
    use crate::{
        app::{Message, terminal_pane::TermMessage},
        term,
    };
    let root = harness::tree(&[("a.txt", "x")]);
    let mut harness = Harness::headless(root.path()).await;
    let shells = term::shells();
    let sh = shells.iter().position(|profile| profile.id == "sh");
    for message in [
        TermMessage::Choose(PanelId::Left),
        TermMessage::Pick(sh.expect("sh on a Unix PATH")),
    ] {
        harness.send(Message::Terminal(message)).await;
    }
    let _ = harness.app.show_terminal(PanelId::Left);
    let shown = harness.app.engine().shown_terminal(PanelId::Left);
    let widget = &harness.app.terms.widgets[&shown.expect("the panel shows it")];
    let (session, id) = (widget.session().clone(), widget.widget_id().clone());
    let mut window = Window::new().await;
    let mut focus = iced::advanced::widget::operation::focusable::focus::<()>(id);
    window.operate(&harness, &mut focus);
    for (named, written) in [
        (Named::End, "1"),
        (Named::Delete, ","),
        (Named::ArrowUp, "8"),
        (Named::ArrowLeft, "4"),
    ] {
        window.keypad(&mut harness, named, written).await;
    }
    for _ in 0..1000 {
        if session
            .screen(0)
            .lines
            .iter()
            .any(|line| line.contains("1,84"))
        {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("the shell got {:?}", session.screen(0).lines);
}
