//! The hotlist editor's question and the one before a large fetch (RC-130-100), beside the ring's
//! tests in `focus_ring_tools_tests.rs`.

use iced::{Element, keyboard::key::Named, widget::Space};
use rc_engine::{HotlistEntry, PanelId, VfsPath};

use super::{
    probe::{Screen, beside_a_file, harness, kinds, press_on, walk_round},
    settle_probe::waits,
};
use crate::{
    app::{
        Message,
        drag::DragMsg,
        tabs::{self, TabsMessage, editor::HotlistEditor},
    },
    theme::{self, focus::Kind},
};

fn nothing<'a>() -> Element<'a, Message> {
    Space::new().width(iced::Fill).height(iced::Fill).into()
}

/// The hotlist's question before a folder goes with what it holds takes no double click for its
/// yes (RC-130-100).
#[tokio::test]
async fn the_hotlist_question_waits_for_a_click() {
    let (root, mut harness) = harness().await;
    harness.app.tabs.editor = Some(HotlistEditor::default());
    let entry = |id, parent_id: Option<i64>, folder: bool| HotlistEntry {
        id,
        parent_id,
        name: format!("n{id}"),
        folder,
        path: (!folder).then(|| VfsPath::local(root.path())),
        target: None,
    };
    let entries = vec![entry(1, None, true), entry(2, Some(1), false)];
    harness
        .send(Message::Tabs(TabsMessage::HotlistRead(Ok(entries))))
        .await;
    harness.send(Message::Tabs(TabsMessage::Choose(0))).await;
    let editor = harness.app.tabs.editor.as_mut().expect("the editor");
    assert_eq!(editor.delete(), None, "asked first");
    let layer = tabs::with_tabs_overlay(&harness.app, nothing(), theme::tokens(false));
    let sent = waits(layer, "Delete").await;
    assert!(matches!(
        sent[..],
        [Message::Tabs(TabsMessage::ConfirmDelete(true))]
    ));
}

/// The question before a large fetch of remote entries dragged out (RC-080-01).
#[tokio::test]
async fn the_fetch_question_walks_download_and_cancel() {
    let (_root, mut harness) = beside_a_file().await;
    harness.app.ask_fetch(PanelId::Left, vec!["out".to_owned()]);
    waits(
        harness.app.drag_layer(nothing(), theme::tokens(false)),
        "Download",
    )
    .await;
    let mut screen = Screen::new(harness.app.drag_layer(nothing(), theme::tokens(false))).await;
    let stops = walk_round(&mut screen, "fetch question");
    assert_eq!(kinds(&stops), [Some(Kind::Button); 2], "Download, Cancel");
    assert_eq!(screen.loose_buttons(), 1, "only the head's X");
    let download = press_on(&mut screen, "Download", Named::Enter);
    assert!(matches!(
        download[..],
        [Message::Drag(DragMsg::Fetch(true))]
    ));
    let cancel = press_on(&mut screen, "Cancel", Named::Space);
    assert!(matches!(cancel[..], [Message::Drag(DragMsg::Fetch(false))]));
}
