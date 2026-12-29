use rc_engine::{LoginScriptId, LoginScriptInfo, login_script::TEMPLATES};

use super::*;
use crate::app::{
    Message as AppMessage,
    harness::Harness,
    unsaved::{
        Answer,
        cases::{self, Case, answered, asks, opened},
    },
};

fn script(id: i64, name: &str) -> LoginScriptInfo {
    LoginScriptInfo {
        id: LoginScriptId(id),
        name: name.into(),
        steps: TEMPLATES[0].script().steps,
        step_timeout_ms: 15_000,
        total_timeout_ms: 120_000,
        secrets: Vec::new(),
        connections: Vec::new(),
        created_at: String::new(),
        updated_at: String::new(),
    }
}

fn say(message: Message) -> AppMessage {
    AppMessage::LoginScripts(message)
}

impl Case for Editor {
    const STORED: &'static str = "sudo";

    fn open(harness: &mut Harness) {
        let mut editor = Editor::default();
        editor.apply(Message::Listed(Ok(vec![
            script(7, "sudo"),
            script(8, "second"),
        ])));
        editor.apply(Message::Select(LoginScriptId(7)));
        harness.app.login_scripts = Some(editor);
    }

    fn typed(text: &str) -> AppMessage {
        say(Message::Name(text.into()))
    }

    fn text(&self) -> String {
        self.draft.name.clone()
    }

    /// The button "Close".
    fn close() -> AppMessage {
        AppMessage::CloseLoginScripts
    }

    fn number(&self) -> Option<u64> {
        self.stored.number()
    }

    fn saved(number: u64, stored: bool) -> AppMessage {
        let answer = if stored {
            Ok(script(7, Self::TYPED))
        } else {
            Err("database_error")
        };
        say(Message::Saved(number, answer))
    }

    fn failed(&self) -> bool {
        self.error.is_some()
    }
}

fn editor(harness: &Harness) -> &Editor {
    Editor::of(&harness.app).expect("open")
}

#[tokio::test]
async fn changes_are_asked_about_before_they_go() {
    cases::whole_flow::<Editor>().await;
}

/// Another script, a new one and a template wait for the answer; the script itself keeps the
/// changes.
#[tokio::test]
async fn another_script_asks_first() {
    let (_root, mut harness) = opened::<Editor>(false).await;
    harness.send(Editor::typed("typed")).await;
    harness.send(say(Message::Select(LoginScriptId(7)))).await;
    assert_eq!(editor(&harness).text(), "typed", "its own row");
    for step in [
        Message::Select(LoginScriptId(8)),
        Message::New,
        Message::Template(TEMPLATES[0].id),
    ] {
        harness.send(say(step.clone())).await;
        assert!(asks::<Editor>(&harness), "{step:?}");
        harness.press("Escape").await;
        assert_eq!(editor(&harness).text(), "typed", "{step:?}");
    }
    harness.send(say(Message::Select(LoginScriptId(8)))).await;
    harness.press("Enter").await;
    answered::<Editor>(&mut harness, true).await;
    assert_eq!(editor(&harness).text(), "second");

    harness.send(Editor::typed("typed")).await;
    harness.send(say(Message::New)).await;
    harness.send(say(Message::Unsaved(Answer::Discard))).await;
    assert_eq!(editor(&harness).draft, Draft::default());
}

/// What is typed while a save runs stays, and is a change of its own.
#[tokio::test]
async fn typing_during_a_save_keeps_the_typing() {
    let (_root, mut harness) = opened::<Editor>(false).await;
    harness.send(Editor::typed("typed")).await;
    harness.send(say(Message::Save)).await;
    harness.send(Editor::typed("typed on")).await;
    answered::<Editor>(&mut harness, true).await;
    assert_eq!(editor(&harness).text(), "typed on");
    assert!(editor(&harness).changed());
}

/// An invalid field is not saved: the question goes, the field shows why.
#[tokio::test]
async fn a_refused_script_keeps_the_editor() {
    let (_root, mut harness) = opened::<Editor>(false).await;
    harness.send(say(Message::StepTimeout("soon".into()))).await;
    harness.send(Editor::close()).await;
    harness.press("Enter").await;
    assert!(!asks::<Editor>(&harness));
    assert!(!editor(&harness).saving() && editor(&harness).failed());
}

/// A secret typed beside the script is no change of it - it is stored on its own - and stays out
/// of `Debug` while the question is asked.
#[tokio::test]
async fn a_typed_secret_is_not_in_the_question() {
    let (_root, mut harness) = opened::<Editor>(false).await;
    let secret = Message::SecretValue("hunter2-typed".into());
    harness.send(say(secret)).await;
    assert!(!editor(&harness).changed());
    harness.send(Editor::typed("typed")).await;
    harness.send(Editor::close()).await;
    assert!(asks::<Editor>(&harness));
    assert!(!format!("{:?}", editor(&harness)).contains("hunter2"));
}

/// The question before a deletion takes no double click for its yes (RC-130-100).
#[tokio::test]
async fn the_delete_question_waits_for_a_click() {
    let (_root, mut harness) = opened::<Editor>(false).await;
    harness.send(say(Message::Delete)).await;
    let layer = harness.app.login_scripts_layer(crate::theme::tokens(false));
    crate::app::field_walk::settle_probe::waits(layer.expect("the editor"), "Delete").await;
}
