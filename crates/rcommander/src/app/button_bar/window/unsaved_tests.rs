use rc_engine::{BarItem, BarSpec, ButtonBar, ButtonBarsOutcome, Outcome};

use super::super::Then;
use super::*;
use crate::app::{
    Message,
    button_bar::{BbMsg, wrap},
    harness::Harness,
    unsaved::{
        Answer,
        cases::{self, Case, answered, asks, opened},
    },
};

fn bar(id: i64, name: &str) -> ButtonBar {
    ButtonBar {
        id,
        name: name.into(),
        spec: BarSpec {
            items: vec![BarItem::Separator],
            ..BarSpec::default()
        },
    }
}

fn say(message: WinMsg) -> Message {
    wrap(BbMsg::Window(message))
}

impl Case for BarWindow {
    const STORED: &'static str = "Tools";

    fn open(harness: &mut Harness) {
        harness.app.button_bar.bars = vec![bar(7, "Tools"), bar(8, "Second")];
        harness.app.button_bar.window = Some(BarWindow::of(&bar(7, "Tools")));
    }

    fn typed(text: &str) -> Message {
        say(WinMsg::Name(text.into()))
    }

    fn text(&self) -> String {
        self.name.clone()
    }

    fn close() -> Message {
        say(WinMsg::Close)
    }

    fn number(&self) -> Option<u64> {
        self.stored.number()
    }

    fn saved(number: u64, stored: bool) -> Message {
        let answer = if stored {
            let saved = ButtonBarsOutcome::Saved { id: 7 };
            Ok(Outcome::ButtonBars(Box::new(saved)))
        } else {
            Err("button_bar_name")
        };
        say(WinMsg::Answer(Then::Saved(number), Box::new(answer)))
    }

    fn failed(&self) -> bool {
        self.note.as_ref().is_some_and(|(_, error)| *error)
    }
}

fn window(harness: &Harness) -> &BarWindow {
    harness.app.button_bar.window.as_ref().expect("open")
}

#[tokio::test]
async fn changes_are_asked_about_before_they_go() {
    cases::whole_flow::<BarWindow>().await;
}

/// Another bar and a new one wait for the answer; the bar itself, chosen again, and its buttons
/// keep the changes.
#[tokio::test]
async fn another_bar_asks_first() {
    let (_root, mut harness) = opened::<BarWindow>(false).await;
    harness.send(BarWindow::typed("typed")).await;
    harness.send(say(WinMsg::AddSeparator)).await;
    harness.send(say(WinMsg::Bar(7))).await;
    harness.send(say(WinMsg::Select(0))).await;
    assert!(!asks::<BarWindow>(&harness));
    assert_eq!(window(&harness).items.len(), 2);
    for step in [WinMsg::Bar(8), WinMsg::NewBar] {
        harness.send(say(step.clone())).await;
        assert!(asks::<BarWindow>(&harness), "{step:?}");
        harness.press("Escape").await;
        assert_eq!(window(&harness).bar, Some(7), "{step:?}");
        assert_eq!(window(&harness).text(), "typed", "{step:?}");
    }

    harness.send(say(WinMsg::Bar(8))).await;
    harness.press("Enter").await;
    assert_eq!(window(&harness).bar, Some(7), "the save first");
    answered::<BarWindow>(&mut harness, true).await;
    assert_eq!(window(&harness).bar, Some(8));
    assert_eq!(window(&harness).text(), "Second");

    harness.send(BarWindow::typed("typed")).await;
    harness.send(say(WinMsg::Bar(7))).await;
    harness.send(say(WinMsg::Unsaved(Answer::Discard))).await;
    assert_eq!(window(&harness).text(), "Tools");
}

/// A separator added and removed again is no change.
#[tokio::test]
async fn an_item_added_and_removed_is_no_change() {
    let (_root, mut harness) = opened::<BarWindow>(false).await;
    harness.send(say(WinMsg::AddSeparator)).await;
    assert!(window(&harness).changed());
    harness.send(say(WinMsg::Remove)).await;
    assert!(!window(&harness).changed());
}

/// The answer to a deletion touches the bar deleted alone.
#[tokio::test]
async fn a_late_deletion_leaves_another_bar_alone() {
    let (_root, mut harness) = opened::<BarWindow>(false).await;
    harness.send(say(WinMsg::Bar(8))).await;
    let done = Outcome::WslDistros {
        distros: Vec::new(),
    };
    let answer = WinMsg::Answer(Then::Deleted(7), Box::new(Ok(done)));
    harness.send(say(answer)).await;
    assert_eq!(window(&harness).bar, Some(8));
}

/// The question before a deletion takes no double click for its yes (RC-130-100).
#[tokio::test]
async fn the_delete_question_waits_for_a_click() {
    let (_root, mut harness) = opened::<BarWindow>(false).await;
    harness.send(say(WinMsg::DeleteBar)).await;
    let layer = harness.app.button_bar_layer(crate::theme::tokens(false));
    crate::app::field_walk::settle_probe::waits(layer.expect("the window"), "Yes").await;
}
