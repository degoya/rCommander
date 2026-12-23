//! The broker of the plugins' questions end to end: filed, announced, answered only through
//! `dispatch`, one of a plugin at a time, and dismissed by everything that ends a call. The
//! texts' own rules are in `ask_text_tests.rs`.

use std::{sync::Weak, time::Duration};

use rc_plugin_api::filesystem::Prompt;
use rc_plugin_host::Asker;
use tempfile::TempDir;
use tokio::{sync::broadcast::Receiver, task::JoinHandle, time::timeout};

use super::{
    MAX_PLUGIN_ANSWER_CHARS, MAX_PLUGIN_QUESTIONS, PluginAnswer, PluginAsker, PluginQuestion,
    PluginQuestionKind, text::Texts,
};
use crate::{
    Command, CommandClass, Engine, EngineEvent, Outcome, PluginsOutcome, read_guard,
    settings::PLUGINS_ENABLED_KEY, spec, test_support,
};

const DEMO: &str = "019d0000-0000-7000-8000-0000000000f1";
const OTHER: &str = "019d0000-0000-7000-8000-0000000000f2";

/// Long enough never to run out in a test that answers.
const PATIENT: Duration = Duration::from_secs(30);

/// An engine two plugins are installed in, its window attached with `window`.
async fn engine(window: bool) -> (TempDir, Engine) {
    let (root, engine) = test_support::engine(&[("a.txt", "a")]).await;
    if window {
        engine.attach_window();
    }
    for (id, name) in [(DEMO, "Demo"), (OTHER, "Other")] {
        let codes = [
            ("replace", "Replace {name}?"),
            ("which", "Which one?"),
            ("first", "The first"),
        ];
        let texts = Texts {
            name: name.to_owned(),
            codes: codes
                .into_iter()
                .map(|(code, text)| (code.to_owned(), text.to_owned()))
                .collect(),
        };
        let mut desk = engine.inner.plugin_asks.lock();
        desk.installed.insert(id.to_owned(), texts);
    }
    (root, engine)
}

fn prompt(code: &str) -> Prompt {
    Prompt {
        code: code.to_owned(),
        params: vec![("name".to_owned(), "a.txt".to_owned())],
    }
}

/// A plugin's call asking yes or no in the background, as the sandbox does.
fn confirming(engine: &Engine, plugin: &str) -> JoinHandle<bool> {
    let asker = engine.plugin_asker(plugin);
    tokio::spawn(async move { asker.confirm(prompt("replace")).await })
}

async fn asked(events: &mut Receiver<EngineEvent>) -> PluginQuestion {
    let next = async {
        loop {
            if let EngineEvent::PluginQuestion { question } = events.recv().await.expect("event") {
                return *question;
            }
        }
    };
    timeout(PATIENT, next).await.expect("a question")
}

async fn closed(events: &mut Receiver<EngineEvent>) -> u64 {
    let next = async {
        loop {
            if let EngineEvent::PluginQuestionClosed { question } =
                events.recv().await.expect("event")
            {
                return question;
            }
        }
    };
    timeout(PATIENT, next).await.expect("a question closed")
}

/// Whether a question or its end was announced and not read yet.
fn announced(events: &mut Receiver<EngineEvent>) -> bool {
    while let Ok(event) = events.try_recv() {
        if matches!(
            event,
            EngineEvent::PluginQuestion { .. } | EngineEvent::PluginQuestionClosed { .. }
        ) {
            return true;
        }
    }
    false
}

async fn answer(engine: &Engine, question: u64, answer: PluginAnswer) -> Result<(), &'static str> {
    let command = Command::AnswerPluginQuestion { question, answer };
    match engine.dispatch(command).await {
        Ok(Outcome::Plugins(outcome)) => {
            assert_eq!(*outcome, PluginsOutcome::Answered { question });
            Ok(())
        }
        Ok(other) => panic!("a plugins outcome, got {other:?}"),
        Err(error) => Err(error.code()),
    }
}

async fn ended<T>(call: JoinHandle<T>) -> T {
    timeout(PATIENT, call).await.expect("ends").expect("joins")
}

#[tokio::test]
async fn a_question_reaches_the_window_in_the_plugins_words_and_its_answer_the_plugin() {
    let (_root, engine) = engine(true).await;
    let mut events = engine.subscribe();
    let call = confirming(&engine, DEMO);
    let question = asked(&mut events).await;
    assert_eq!(question.plugin, DEMO);
    assert_eq!(question.name, "Demo");
    assert_eq!(question.text.as_deref(), Some("Replace a.txt?"));
    assert_eq!(question.kind, PluginQuestionKind::Confirm);
    assert_eq!(engine.plugin_questions(), std::slice::from_ref(&question));

    let yes = PluginAnswer::Confirm(true);
    assert_eq!(answer(&engine, question.id, yes.clone()).await, Ok(()));
    assert_eq!(closed(&mut events).await, question.id);
    assert!(ended(call).await);
    assert!(engine.plugin_questions().is_empty());
    assert_eq!(
        answer(&engine, question.id, yes).await,
        Err("plugin_question_not_found"),
        "answered once"
    );
}

#[tokio::test]
async fn a_choice_and_a_text_come_back_as_the_person_gave_them() {
    let (_root, engine) = engine(true).await;
    let mut events = engine.subscribe();
    let asker = engine.plugin_asker(DEMO);
    let options = vec![prompt("first"), prompt("no-such-code")];
    let call = tokio::spawn(async move { asker.choice(prompt("which"), options).await });
    let question = asked(&mut events).await;
    assert_eq!(
        question.kind,
        PluginQuestionKind::Choice {
            options: vec![Some("The first".to_owned()), None]
        },
        "a code without a text is no text of the plugin"
    );
    for wrong in [
        PluginAnswer::Choice(2),
        PluginAnswer::Confirm(true),
        PluginAnswer::Text("x".to_owned()),
    ] {
        assert_eq!(
            answer(&engine, question.id, wrong).await,
            Err("plugin_question_not_found")
        );
    }
    let chosen = PluginAnswer::Choice(1);
    assert_eq!(answer(&engine, question.id, chosen).await, Ok(()));
    assert_eq!(ended(call).await, Some(1));

    let asker = engine.plugin_asker(DEMO);
    let default = Some("old\u{202e}\n".to_owned());
    let call = tokio::spawn(async move { asker.text(prompt("which"), default).await });
    let question = asked(&mut events).await;
    assert_eq!(
        question.kind,
        PluginQuestionKind::Text {
            default: "old".to_owned()
        }
    );
    let long = PluginAnswer::Text("x".repeat(MAX_PLUGIN_ANSWER_CHARS + 1));
    assert!(answer(&engine, question.id, long).await.is_err());
    let typed = PluginAnswer::Text("new".to_owned());
    assert_eq!(answer(&engine, question.id, typed).await, Ok(()));
    assert_eq!(ended(call).await.as_deref(), Some("new"));
}

#[tokio::test]
async fn a_dismissed_question_is_a_no() {
    let (_root, engine) = engine(true).await;
    let mut events = engine.subscribe();
    let call = confirming(&engine, DEMO);
    let question = asked(&mut events).await;
    let dismissed = answer(&engine, question.id, PluginAnswer::Dismiss).await;
    assert_eq!(dismissed, Ok(()));
    assert!(!ended(call).await);
}

#[tokio::test]
async fn nobody_is_asked_without_a_window_or_for_a_plugin_that_is_not_installed() {
    let (_root, engine) = engine(false).await;
    let mut events = engine.subscribe();
    assert!(!ended(confirming(&engine, DEMO)).await);
    engine.attach_window();
    assert!(!ended(confirming(&engine, "019d0000-0000-7000-8000-00000000dead")).await);
    let asker = engine.plugin_asker(DEMO);
    assert_eq!(asker.choice(prompt("which"), Vec::new()).await, None);
    let many = vec![prompt("first"); 17];
    assert_eq!(asker.choice(prompt("which"), many).await, None);
    assert!(!announced(&mut events));
}

/// A cancelled job and a caller that is gone drop the call; the dialog goes with it.
#[tokio::test]
async fn a_dropped_call_takes_its_question_back_and_the_next_one_follows() {
    let (_root, engine) = engine(true).await;
    let mut events = engine.subscribe();
    let first = confirming(&engine, DEMO);
    let question = asked(&mut events).await;
    let second = confirming(&engine, DEMO);
    first.abort();
    assert_eq!(closed(&mut events).await, question.id);
    let next = asked(&mut events).await;
    assert_ne!(next.id, question.id);
    assert_eq!(engine.plugin_questions(), std::slice::from_ref(&next));
    second.abort();
    assert_eq!(closed(&mut events).await, next.id);
    assert!(engine.plugin_questions().is_empty());
}

#[tokio::test]
async fn a_plugin_shows_one_question_at_a_time_and_two_plugins_one_each() {
    let (_root, engine) = engine(true).await;
    let mut events = engine.subscribe();
    let first = confirming(&engine, DEMO);
    let one = asked(&mut events).await;
    let second = confirming(&engine, DEMO);
    let waiting = || engine.inner.plugin_asks.lock().open.len();
    timeout(PATIENT, async {
        while waiting() < 2 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the second question waits");
    assert!(!announced(&mut events), "the plugin has a dialog already");
    let hidden = one.id + 1;
    let early = answer(&engine, hidden, PluginAnswer::Confirm(true)).await;
    assert!(early.is_err(), "one nobody saw is not answered");

    let other = confirming(&engine, OTHER);
    let theirs = asked(&mut events).await;
    assert_eq!(theirs.plugin, OTHER);
    assert_eq!(engine.plugin_questions(), [one.clone(), theirs.clone()]);

    let yes = PluginAnswer::Confirm(true);
    answer(&engine, one.id, yes).await.expect("answered");
    let two = asked(&mut events).await;
    assert_eq!((two.id, two.plugin.as_str()), (hidden, DEMO));
    assert!(ended(first).await);
    for id in [two.id, theirs.id] {
        let no = PluginAnswer::Confirm(false);
        answer(&engine, id, no).await.expect("answered");
    }
    assert!(!ended(second).await);
    assert!(!ended(other).await);
}

#[tokio::test]
async fn a_plugin_cannot_pile_up_questions() {
    let (_root, engine) = engine(true).await;
    let calls: Vec<JoinHandle<bool>> = (0..=MAX_PLUGIN_QUESTIONS)
        .map(|_| confirming(&engine, DEMO))
        .collect();
    timeout(PATIENT, async {
        while !calls.iter().any(JoinHandle::is_finished) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("one too many is dismissed at once");
    assert_eq!(
        engine.inner.plugin_asks.lock().open.len(),
        MAX_PLUGIN_QUESTIONS
    );
    engine.end_plugin_questions();
    for call in calls {
        assert!(!ended(call).await);
    }
}

#[tokio::test]
async fn the_plugins_changing_or_switched_off_end_every_question() {
    let (_root, engine) = engine(true).await;
    let mut events = engine.subscribe();
    for change in [
        EngineEvent::PluginsChanged,
        EngineEvent::SettingChanged {
            key: PLUGINS_ENABLED_KEY.to_owned(),
        },
    ] {
        let shown = confirming(&engine, DEMO);
        let question = asked(&mut events).await;
        engine.publish(change);
        assert_eq!(closed(&mut events).await, question.id);
        assert!(!ended(shown).await);
    }
    let unrelated = confirming(&engine, DEMO);
    let question = asked(&mut events).await;
    engine.publish(EngineEvent::Drives);
    assert_eq!(engine.plugin_questions(), [question]);
    unrelated.abort();
}

#[tokio::test]
async fn a_window_that_leaves_dismisses_and_is_asked_nothing_more() {
    let (_root, engine) = engine(true).await;
    let mut events = engine.subscribe();
    let call = confirming(&engine, DEMO);
    let question = asked(&mut events).await;
    engine.end_plugin_questions();
    assert_eq!(closed(&mut events).await, question.id);
    assert!(!ended(call).await);
    assert!(!ended(confirming(&engine, DEMO)).await);
    assert!(!announced(&mut events));
}

/// The asker of a dead engine asks nobody rather than keeping it alive.
#[tokio::test]
async fn an_asker_does_not_keep_the_engine() {
    let asker = PluginAsker {
        engine: Weak::new(),
        plugin: DEMO.to_owned(),
    };
    assert!(!asker.confirm(prompt("replace")).await);
}

#[tokio::test]
async fn mcp_neither_sees_nor_answers_a_question() {
    assert_eq!(
        spec("plugins.answer").expect("a row").class,
        CommandClass::GuiOnly
    );
    let (_root, engine) = engine(true).await;
    let mut events = engine.subscribe();
    // A plugin that runs for a call of MCP asks nobody, whoever made its asker.
    let made_outside = engine.plugin_asker(DEMO);
    let (inside, outside) = read_guard::as_mcp(async {
        let inside = engine.plugin_asker(DEMO).confirm(prompt("replace")).await;
        (inside, made_outside.confirm(prompt("replace")).await)
    })
    .await;
    assert!(!inside && !outside);
    assert!(!announced(&mut events));

    let call = confirming(&engine, DEMO);
    let question = asked(&mut events).await;
    let refused = engine
        .dispatch_mcp(Command::AnswerPluginQuestion {
            question: question.id,
            answer: PluginAnswer::Confirm(true),
        })
        .await
        .expect_err("a person answers");
    assert_eq!(refused.code(), "gui_only");
    assert_eq!(engine.plugin_questions(), [question]);
    call.abort();
}

#[test]
fn a_typed_answer_is_in_no_debug_output() {
    let command = Command::AnswerPluginQuestion {
        question: 7,
        answer: PluginAnswer::Text("hunter2".to_owned()),
    };
    let shown = format!("{command:?}");
    assert!(!shown.contains("hunter2"), "{shown}");
    assert!(shown.contains("redacted"), "{shown}");
}
