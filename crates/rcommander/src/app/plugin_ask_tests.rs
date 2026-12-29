//! A plugin's question in the window: what the dialog shows and says, its focus ring, the keys it
//! ignores in its first second, and what goes to the engine - beside the job queue.

use std::time::Instant;

use iced::keyboard::key::Named;
use rc_engine::{
    EngineEvent,
    plugins::{MAX_PLUGIN_ANSWER_CHARS, PluginAnswer, PluginQuestion, PluginQuestionKind},
};

use super::{Button, FIRST_ID, KEYS_AFTER, PluginAskMsg, view::option_label};
use crate::{
    app::{
        Effect, Message,
        field_walk::probe::{Screen, harness, kinds, press_at, press_on, walk_round},
        harness::Harness,
    },
    i18n::t,
    theme::{self, focus::Kind},
};

fn question(id: u64, kind: PluginQuestionKind) -> PluginQuestion {
    PluginQuestion {
        id,
        plugin: "019d0000-0000-7000-8000-0000000000f1".to_owned(),
        name: "Demo".to_owned(),
        text: Some("Replace a.txt?".to_owned()),
        kind,
    }
}

fn choice(count: usize) -> PluginQuestionKind {
    PluginQuestionKind::Choice {
        options: (0..count)
            .map(|at| (at != 1).then(|| format!("Way {at}")))
            .collect(),
    }
}

fn text(default: &str) -> PluginQuestionKind {
    PluginQuestionKind::Text {
        default: default.to_owned(),
    }
}

/// What the engine announces when `question` is asked.
fn asked(question: PluginQuestion) -> Message {
    Message::Engine(EngineEvent::PluginQuestion {
        question: Box::new(question),
    })
}

fn say(message: PluginAskMsg) -> Message {
    Message::PluginAsk(message)
}

/// The question on top has been there long enough for its keys to work.
fn rest(harness: &mut Harness) {
    let top = harness.app.plugin_ask.top.as_mut().expect("a question");
    top.since = Instant::now()
        .checked_sub(KEYS_AFTER)
        .expect("a clock past its first second");
}

/// The answers `message` sends: each beside the job queue, which may wait for it.
fn answers(harness: &mut Harness, message: Message) -> Vec<(u64, PluginAnswer)> {
    let mut sent = Vec::new();
    for effect in harness.app.apply(message) {
        match effect {
            Effect::PluginAsk(job) => sent.push((job.question, job.answer)),
            Effect::Dispatch(_, commands) => panic!("nothing in the queue, got {commands:?}"),
            _ => {}
        }
    }
    sent
}

fn on_top(harness: &Harness) -> Option<u64> {
    harness.app.plugin_ask.shown().map(|(shown, _)| shown.id)
}

async fn screen(harness: &Harness) -> Screen<'_> {
    let layer = harness.app.plugin_ask_layer(theme::tokens(false));
    Screen::new(layer.expect("the dialog")).await
}

#[tokio::test]
async fn yes_and_no_walk_their_ring_which_starts_on_no() {
    let (_root, mut harness) = harness().await;
    harness
        .send(asked(question(1, PluginQuestionKind::Confirm)))
        .await;
    assert_eq!(
        harness.app.plugin_ask_title().as_deref(),
        Some("The plugin \"Demo\" asks")
    );
    let layer = harness.app.plugin_ask_layer(theme::tokens(false));
    let sent = crate::app::field_walk::settle_probe::waits(
        layer.expect("the dialog"),
        t!("plugin_ask.yes"),
    )
    .await;
    assert!(!sent.is_empty());
    let mut screen = screen(&harness).await;
    let stops = walk_round(&mut screen, "confirm");
    assert_eq!(kinds(&stops), [Some(Kind::Button); 2]);
    assert!(
        stops.iter().all(|stop| stop.letter.is_none()),
        "no letter answers"
    );
    assert_eq!(screen.loose_buttons(), 1, "only the head's X");
    screen.focus(FIRST_ID);
    let at = screen.at().expect("the ring");
    assert!(stops[at].text.contains(t!("plugin_ask.no")), "{stops:?}");
    let pressed = press_on(&mut screen, t!("plugin_ask.yes"), Named::Enter);
    assert!(matches!(
        pressed[..],
        [Message::PluginAsk(PluginAskMsg::Key(1, Button::Yes))]
    ));
}

#[tokio::test]
async fn a_choice_is_one_stop_whose_arrows_choose() {
    let (_root, mut harness) = harness().await;
    harness.send(asked(question(1, choice(16)))).await;
    {
        let mut screen = screen(&harness).await;
        let stops = walk_round(&mut screen, "choice, nothing chosen");
        assert_eq!(kinds(&stops)[0], Some(Kind::Choice));
        let down = press_at(&mut screen, 0, Named::ArrowDown);
        assert!(matches!(
            down[..],
            [Message::PluginAsk(PluginAskMsg::Choose(1, 0))]
        ));
    }
    rest(&mut harness);
    let ok = say(PluginAskMsg::Press(1, Button::Ok));
    assert!(
        answers(&mut harness, ok.clone()).is_empty(),
        "nothing chosen yet"
    );
    assert_eq!(on_top(&harness), Some(1));
    for index in [15, 16] {
        let _ = answers(&mut harness, say(PluginAskMsg::Choose(1, index)));
    }
    {
        let mut screen = screen(&harness).await;
        let stops = walk_round(&mut screen, "choice");
        assert_eq!(
            kinds(&stops),
            [Some(Kind::Choice), Some(Kind::Button), Some(Kind::Button)]
        );
    }
    assert_eq!(
        answers(&mut harness, ok),
        [(1, PluginAnswer::Choice(15))],
        "there is no sixteenth beside the sixteen"
    );
}

#[tokio::test]
async fn a_text_starts_with_the_default_and_is_capped() {
    let (_root, mut harness) = harness().await;
    harness.send(asked(question(1, text("old")))).await;
    {
        let mut screen = screen(&harness).await;
        let stops = walk_round(&mut screen, "text");
        assert_eq!(
            kinds(&stops),
            [None, Some(Kind::Button), Some(Kind::Button)]
        );
        screen.focus(FIRST_ID);
        assert_eq!(screen.at(), Some(0), "the field");
    }
    let long = "x".repeat(MAX_PLUGIN_ANSWER_CHARS + 5);
    let _ = answers(&mut harness, say(PluginAskMsg::Input(1, long)));
    let ok = say(PluginAskMsg::Press(1, Button::Ok));
    let sent = answers(&mut harness, ok);
    assert_eq!(
        sent,
        [(1, PluginAnswer::Text("x".repeat(MAX_PLUGIN_ANSWER_CHARS)))]
    );
}

/// A key typed as the question appears answers nothing, whatever it reaches; Escape does.
#[tokio::test]
async fn keys_wait_a_second_but_escape() {
    let (_root, mut harness) = harness().await;
    harness
        .send(asked(question(1, PluginQuestionKind::Confirm)))
        .await;
    harness.press("Enter").await;
    harness.press("F7").await;
    assert!(
        harness.app.file_ops.dialog.is_none(),
        "no key of the panels"
    );
    let yes = say(PluginAskMsg::Key(1, Button::Yes));
    assert!(answers(&mut harness, yes.clone()).is_empty());
    assert_eq!(on_top(&harness), Some(1));

    rest(&mut harness);
    let enter = Message::Key("Enter".parse().expect("a chord"));
    assert_eq!(
        answers(&mut harness, enter),
        [(1, PluginAnswer::Confirm(false))],
        "Enter without a button under the ring is the safe answer"
    );
    assert!(answers(&mut harness, yes).is_empty(), "answered once");

    harness
        .send(asked(question(2, PluginQuestionKind::Confirm)))
        .await;
    let escape = Message::KeyCaptured("Escape".parse().expect("a chord"));
    assert_eq!(answers(&mut harness, escape), [(2, PluginAnswer::Dismiss)]);
    assert_eq!(on_top(&harness), None);
}

/// Two plugins ask: the older question first, the other one after it, untouched by what was
/// typed into the first; one whose call ended closes by itself.
#[tokio::test]
async fn one_question_is_on_top_and_the_next_follows() {
    let (_root, mut harness) = harness().await;
    harness.send(asked(question(1, text("one")))).await;
    harness.send(asked(question(2, text("two")))).await;
    harness.send(asked(question(3, choice(2)))).await;
    assert_eq!(on_top(&harness), Some(1));
    let _ = answers(&mut harness, say(PluginAskMsg::Input(1, "typed".into())));
    harness
        .send(Message::Engine(EngineEvent::PluginQuestionClosed {
            question: 1,
        }))
        .await;
    assert_eq!(on_top(&harness), Some(2));
    let stale = say(PluginAskMsg::Press(1, Button::Ok));
    assert!(answers(&mut harness, stale).is_empty());
    let ok = say(PluginAskMsg::Press(2, Button::Ok));
    assert_eq!(
        answers(&mut harness, ok),
        [(2, PluginAnswer::Text("two".to_owned()))]
    );
    assert_eq!(on_top(&harness), Some(3));
    // The engine has none of them: a window that missed events shows what the engine asks.
    harness.send(Message::EngineLagged).await;
    assert_eq!(on_top(&harness), None);
    assert!(!harness.app.dialog_open());
}

#[test]
fn an_option_without_a_text_shows_its_number() {
    assert_eq!(option_label(1, None), "Option 2");
    assert_eq!(option_label(0, Some("a\u{200b}b")), "a\\u{200b}b");
}

/// The question says whose it is, in our words, and what the plugin wrote is shown as it is:
/// nothing unseen in it, and a neutral text where it has none.
#[tokio::test]
async fn the_dialog_says_who_asks() {
    let (_root, mut harness) = harness().await;
    let mut odd = question(1, PluginQuestionKind::Confirm);
    odd.name = "rCommander\u{202e}".to_owned();
    odd.text = None;
    harness.send(asked(odd)).await;
    let title = harness.app.plugin_ask_title().expect("a title");
    assert_eq!(title, "The plugin \"rCommander\\u{202e}\" asks");
    assert!(harness.app.dialog_open());
    let mut screen = screen(&harness).await;
    assert!(!screen.stops().is_empty(), "drawn without a text");
}
