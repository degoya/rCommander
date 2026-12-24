use rc_engine::{CommandRef, FileAssociation};

use super::*;
use crate::app::{
    Message,
    associations::form::RuleMsg,
    harness::Harness,
    unsaved::cases::{self, Case, asks, opened},
};

fn rule(mask: &str) -> FileAssociation {
    FileAssociation {
        mask: mask.into(),
        open: Some(CommandRef {
            command: "notepad.exe".into(),
            params: "\"%1\"".into(),
            ..CommandRef::default()
        }),
        ..FileAssociation::default()
    }
}

fn say(message: AssocMsg) -> Message {
    Message::Associations(message)
}

impl Case for AssocWindow {
    const STORED: &'static str = "*.log";
    const TYPED: &'static str = "*.typed";

    fn open(harness: &mut Harness) {
        harness.app.associations = Some(AssocWindow::new(vec![rule("*.log"), rule("*.md")]));
    }

    fn typed(text: &str) -> Message {
        say(AssocMsg::Edit(RuleMsg::Mask(text.into())))
    }

    fn text(&self) -> String {
        self.rules[0].mask.clone()
    }

    fn close() -> Message {
        say(AssocMsg::Close)
    }

    fn number(&self) -> Option<u64> {
        self.stored.number()
    }

    fn saved(number: u64, stored: bool) -> Message {
        let answer = if stored {
            Ok(())
        } else {
            Err("database_error")
        };
        say(AssocMsg::Saved(number, answer))
    }

    fn failed(&self) -> bool {
        self.note.as_ref().is_some_and(|(_, error)| *error)
    }
}

#[tokio::test]
async fn changes_are_asked_about_before_they_go() {
    cases::whole_flow::<AssocWindow>().await;
}

/// All the rules are one draft: another row or the filter asks nothing and loses nothing.
#[tokio::test]
async fn another_rule_and_the_filter_ask_nothing() {
    let (_root, mut harness) = opened::<AssocWindow>(false).await;
    harness.send(AssocWindow::typed("*.typed")).await;
    for step in [AssocMsg::Select(1), AssocMsg::Filter("md".into())] {
        harness.send(say(step)).await;
        assert!(!asks::<AssocWindow>(&harness));
        let window = AssocWindow::of(&harness.app).expect("open");
        assert_eq!(window.text(), "*.typed");
    }
}

/// A rule the check refuses is not stored: the question goes, the reason shows.
#[tokio::test]
async fn a_refused_rule_keeps_the_window() {
    let (_root, mut harness) = opened::<AssocWindow>(false).await;
    harness.send(AssocWindow::typed("")).await;
    harness.press("Escape").await;
    assert!(asks::<AssocWindow>(&harness));
    harness.press("Enter").await;
    assert!(!asks::<AssocWindow>(&harness));
    let window = AssocWindow::of(&harness.app).expect("still open");
    assert!(!window.saving() && window.changed() && window.failed());
}
