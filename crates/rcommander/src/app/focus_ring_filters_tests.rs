//! The focus ring (RC-080-16) of Ctrl+F12's dialog (RC-100-92): the mask, the saved filters as
//! one stop whose arrows move between them, the name, Save, Rename, Delete, OK and Cancel - in
//! reading order, each button pressed by Enter, no button left out but the X of the head.

use iced::keyboard::key::Named;
use rc_engine::SavedFilter;

use super::probe::{
    Screen, first_of, harness, kinds, press_at, press_every_stop, press_on, walk_round,
};
use crate::{
    app::{
        Message,
        tools::{FilterMsg, ToolsMsg, file_filter_view},
    },
    theme::{self, focus::Kind},
};

fn filter(message: FilterMsg) -> Message {
    Message::Tools(ToolsMsg::Filter(message))
}

#[tokio::test]
async fn the_file_filter_dialog_walks_its_fields_list_and_buttons() {
    let (_root, mut harness) = harness().await;
    harness.press("Ctrl+F12").await;
    let saved = ["Docs", "Text"]
        .map(|name| SavedFilter {
            name: name.into(),
            mask: "*.md".into(),
        })
        .to_vec();
    harness.send(filter(FilterMsg::Listed(Ok(saved)))).await;
    harness.send(filter(FilterMsg::Choose(0))).await;
    let dialog = harness.app.tools.filter.as_ref().expect("the dialog");
    let mut screen = Screen::new(file_filter_view::overlay(dialog, theme::tokens(false))).await;
    let stops = walk_round(&mut screen, "file filter");
    assert_eq!(
        kinds(&stops),
        [
            None,
            Some(Kind::Choice),
            None,
            Some(Kind::Button),
            Some(Kind::Button),
            Some(Kind::Button),
            Some(Kind::Button),
            Some(Kind::Button),
        ],
        "mask, saved filters, name, Save, Rename, Delete, OK, Cancel: {stops:?}"
    );
    assert_eq!(screen.loose_buttons(), 1, "only the head's X");
    press_every_stop(&mut screen, &stops, "file filter");
    let next = press_at(
        &mut screen,
        first_of(&stops, Kind::Choice),
        Named::ArrowDown,
    );
    assert!(
        matches!(
            next[..],
            [Message::Tools(ToolsMsg::Filter(FilterMsg::Choose(1)))]
        ),
        "{next:?}"
    );
    let cancel = press_on(&mut screen, "Cancel", Named::Enter);
    assert!(
        matches!(
            cancel[..],
            [Message::Tools(ToolsMsg::Filter(FilterMsg::Cancel))]
        ),
        "{cancel:?}"
    );
}
