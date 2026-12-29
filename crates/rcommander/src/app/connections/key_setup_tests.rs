//! The window's half of the key sign-in (RC-130-82): the question, its yes and its no, the vault
//! asked for in between, and the result.

use iced::{
    Rectangle,
    advanced::widget::{Id, Operation, operation::Focusable},
    widget::container,
};
use rc_engine::{
    Command, ConnectionId, KeyLineState, KeySetupOutcome, KeySetupPlan, KeySetupReport,
    KeySetupStep, KeySignIn, Outcome,
};
use tempfile::TempDir;

use super::*;
use crate::{
    app::{
        Message,
        connections::{self, ConnJob, ConnMsg},
        field_walk::probe::{Screen, press_on, walk_round},
        harness::Harness,
    },
    theme,
};

const ID: ConnectionId = ConnectionId(7);
const LINE: &str = "ssh-ed25519 AAAAC3 rCommander 2026-12-25";

async fn opened() -> (TempDir, Harness) {
    let (root, mut harness) = Harness::temp_with_db().await;
    harness.press("Ctrl+F").await;
    assert!(harness.app.connections.is_some());
    (root, harness)
}

fn manager(harness: &mut Harness) -> &mut ConnectionManager {
    harness.app.connections.as_mut().expect("the manager")
}

fn plan(question: u64) -> KeySetupPlan {
    KeySetupPlan {
        question,
        connection_id: ID,
        name: "web".into(),
        user: "ops".into(),
        host: "web.lan".into(),
        port: 22,
        hops: vec!["gate".into()],
        line: LINE.into(),
        new_key: true,
        step: KeySetupStep::Append,
    }
}

fn asked(question: u64) -> Result<Outcome, &'static str> {
    let outcome = KeySetupOutcome::Asked(plan(question));
    Ok(Outcome::KeySetup(Box::new(outcome)))
}

fn done(state: KeyLineState, sign_in: KeySignIn) -> Result<Outcome, &'static str> {
    let report = KeySetupReport {
        connection_id: ID,
        name: "web".into(),
        line: LINE.into(),
        state,
        sign_in,
    };
    Ok(Outcome::KeySetup(Box::new(KeySetupOutcome::Done(report))))
}

/// The answers to a question among `effects`: its number, and yes or no.
fn answers(effects: &[Effect]) -> Vec<(u64, bool)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Connections(ConnJob::Run(Then::KeySetupAnswer, command)) => match **command {
                Command::KeySetupAnswer { question, accept } => Some((question, accept)),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn the_button_asks_once_and_shows_the_question() {
    let (_root, mut harness) = opened().await;
    let manager = manager(&mut harness);
    let effects = manager.on_key_setup(KeySetupMsg::Start(ID));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Connections(ConnJob::Run(Then::KeySetup(ID), command))]
            if matches!(**command, Command::KeySetup { id: ID })
    ));
    assert!(manager.testing && manager.note.is_some());
    assert!(manager.on_key_setup(KeySetupMsg::Start(ID)).is_empty());

    manager.key_setup_answered(Then::KeySetup(ID), asked(3));
    assert!(!manager.testing && manager.note.is_none());
    assert!(manager.asks(), "the question stands in place of the form");
}

#[tokio::test]
async fn a_yes_is_sent_once_and_its_result_shown() {
    let (_root, mut harness) = opened().await;
    let manager = manager(&mut harness);
    manager.key_setup_answered(Then::KeySetup(ID), asked(3));
    let effects = manager.on_key_setup(KeySetupMsg::Accept);
    assert_eq!(answers(&effects), [(3, true)]);
    assert!(manager.on_key_setup(KeySetupMsg::Accept).is_empty());
    assert!(manager.on_key_setup(KeySetupMsg::Leave).is_empty());
    assert!(manager.key_setup.is_some(), "it runs to its end");

    manager.key_setup_answered(
        Then::KeySetupAnswer,
        done(KeyLineState::Added, KeySignIn::Works),
    );
    assert!(matches!(manager.key_setup, Some(KeySetup::Done(_))));
    assert!(manager.on_key_setup(KeySetupMsg::Leave).is_empty());
    assert!(!manager.asks());
}

#[tokio::test]
async fn escape_and_closing_the_manager_are_a_no() {
    let (_root, mut harness) = opened().await;
    let open = manager(&mut harness);
    open.key_setup_answered(Then::KeySetup(ID), asked(3));
    let escape = crate::app::harness::chord("Escape");
    let effects = open.key(&escape, false);
    assert_eq!(answers(&effects), [(3, false)]);
    assert!(open.key_setup.is_none() && !open.close);

    open.key_setup_answered(Then::KeySetup(ID), asked(4));
    let effects = harness.app.apply(Message::Connections(ConnMsg::Close));
    assert_eq!(answers(&effects), [(4, false)]);
    assert!(harness.app.connections.is_none());
}

/// The unlock prompt stands over the question and runs the same yes; its Escape leaves the
/// question to be answered again.
#[tokio::test]
async fn a_locked_vault_is_asked_for_and_the_question_stays() {
    let (_root, mut harness) = opened().await;
    for code in ["vault_locked", "vault_absent"] {
        let manager = manager(&mut harness);
        manager.key_setup_answered(Then::KeySetup(ID), asked(3));
        manager.on_key_setup(KeySetupMsg::Accept);
        manager.key_setup_answered(Then::KeySetupAnswer, Err(code));
        let prompt = manager.prompt.as_ref().expect("the prompt");
        let AfterVault::Retry(Retry::Manager(Then::KeySetupAnswer, command)) = &prompt.after else {
            panic!("the yes runs again, got {:?}", prompt.after);
        };
        assert!(matches!(
            **command,
            Command::KeySetupAnswer {
                question: 3,
                accept: true
            }
        ));
        harness.press("Escape").await;
        let manager = self::manager(&mut harness);
        assert!(manager.prompt.is_none());
        let effects = manager.on_key_setup(KeySetupMsg::Accept);
        assert_eq!(answers(&effects), [(3, true)], "{code}");
        manager.key_setup = None;
    }
}

#[tokio::test]
async fn an_error_ends_the_question_and_says_so() {
    let (_root, mut harness) = opened().await;
    let manager = manager(&mut harness);
    manager.on_key_setup(KeySetupMsg::Start(ID));
    manager.key_setup_answered(Then::KeySetup(ID), Err("key_setup_not_possible"));
    let refused = Some((error_text("key_setup_not_possible"), true));
    assert_eq!(manager.note, refused);
    assert!(!manager.testing);

    manager.key_setup_answered(Then::KeySetup(ID), asked(3));
    manager.on_key_setup(KeySetupMsg::Accept);
    manager.key_setup_answered(Then::KeySetupAnswer, Err("key_setup_stale"));
    assert!(manager.key_setup.is_none());
    let (note, error) = manager.note.as_ref().expect("a note");
    assert!(*error && note.starts_with(&error_text("key_setup_stale")));
}

/// Whatever closes the manager, a question left open is a no.
#[tokio::test]
async fn opening_the_files_answers_an_open_question_with_no() {
    let (_root, mut harness) = opened().await;
    manager(&mut harness).key_setup_answered(Then::KeySetup(ID), asked(5));
    let effects = harness.app.apply(Message::Connections(ConnMsg::Files(ID)));
    assert_eq!(answers(&effects), [(5, false)]);
    assert!(harness.app.connections.is_none());
}

/// After the manager was closed a question is a no, and a result is told in the main window.
#[tokio::test]
async fn an_answer_nobody_sees_is_a_no_or_told_in_the_main_window() {
    let (_root, mut harness) = opened().await;
    harness.app.apply(Message::Connections(ConnMsg::Close));
    assert!(harness.app.connections.is_none());
    let late = |then, result| Message::Connections(ConnMsg::Answer(then, Box::new(result)));
    let effects = harness.app.apply(late(Then::KeySetup(ID), asked(6)));
    assert_eq!(answers(&effects), [(6, false)]);

    let result = done(KeyLineState::Added, KeySignIn::Works);
    harness.app.apply(late(Then::KeySetupAnswer, result));
    let told = harness.app.info.as_deref().unwrap_or_default();
    assert!(told.starts_with("web: "), "{told}");
}

/// No page opens over a question that waits.
#[tokio::test]
async fn no_page_hides_the_question() {
    let (_root, mut harness) = opened().await;
    let open = manager(&mut harness);
    open.key_setup_answered(Then::KeySetup(ID), asked(3));
    let effects = open.on_inventory(super::super::inventory::InventoryMsg::Open);
    assert!(effects.is_empty() && open.inventory.is_none());
    open.key_setup = None;
    open.on_inventory(super::super::inventory::InventoryMsg::Open);
    assert!(open.inventory.is_some());
}

/// Where every control stands, in reading order.
#[derive(Default)]
struct Places(Vec<(String, Rectangle)>);

impl Operation for Places {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(&mut self, id: Option<&Id>, bounds: Rectangle, _: &mut dyn Focusable) {
        self.0.push((format!("{id:?}"), bounds));
    }
}

/// In the smallest main window, with the long line of an RSA key, the yes and the no stand whole
/// above the card's own row of buttons: the text scrolls.
#[tokio::test]
async fn the_buttons_show_in_the_smallest_window() {
    let (_root, mut harness) = opened().await;
    let mut long = plan(3);
    long.line = format!("ssh-rsa {} rCommander 2026-12-25", "A".repeat(720));
    manager(&mut harness).key_setup = Some(KeySetup::Asked {
        plan: Box::new(long),
        running: false,
    });
    let shown = harness.app.connections.as_ref().expect("the manager");
    let (width, height) = (640.0, 400.0);
    let window = container(connections::layer(shown, theme::tokens(false)))
        .width(width)
        .height(height);
    let mut screen = Screen::new(window.into()).await;
    let mut places = Places::default();
    screen.run(&mut places);
    let safe = places.0.iter().position(|(id, _)| id.contains(SAFE_ID));
    let safe = safe.expect("the safe button");
    let (yes, no) = (places.0[safe - 1].1, places.0[safe].1);
    let below = places.0.get(safe + 1).map_or(height, |(_, close)| close.y);
    for button in [yes, no] {
        assert!(button.height >= 20.0 && button.width >= 40.0, "{button:?}");
        assert!(button.y + button.height <= below, "{button:?} over {below}");
        assert!(button.x + button.width <= width, "{button:?}");
    }
    assert!(yes.x + yes.width <= no.x, "{yes:?} {no:?}");
}

/// Every button of the question and the result is a stop of the ring.
#[tokio::test]
async fn the_question_and_the_result_follow_the_ring() {
    let (_root, mut harness) = opened().await;
    let tokens = theme::tokens(false);
    let open = manager(&mut harness);
    open.key_setup_answered(Then::KeySetup(ID), asked(3));
    {
        let shown = harness.app.connections.as_ref().expect("the manager");
        crate::app::field_walk::settle_probe::waits(connections::layer(shown, tokens), "Add line")
            .await;
        let mut screen = Screen::new(connections::layer(shown, tokens)).await;
        let stops = walk_round(&mut screen, "key sign-in question");
        for label in ["Copy line", "Add line", "Cancel"] {
            assert!(
                stops.iter().any(|seen| seen.text.contains(label)),
                "{label} in {stops:?}"
            );
        }
        let no = press_on(&mut screen, "Cancel", iced::keyboard::key::Named::Enter);
        assert!(matches!(
            no[..],
            [Message::Connections(ConnMsg::KeySetup(KeySetupMsg::Leave))]
        ));
    }
    let open = manager(&mut harness);
    open.key_setup = None;
    open.key_setup_answered(
        Then::KeySetupAnswer,
        done(
            KeyLineState::Unknown,
            KeySignIn::Failed("ssh_auth_failed".into()),
        ),
    );
    let shown = harness.app.connections.as_ref().expect("the manager");
    let mut screen = Screen::new(connections::layer(shown, tokens)).await;
    let stops = walk_round(&mut screen, "key sign-in result");
    assert!(stops.iter().any(|seen| seen.text.contains("Copy line")));
}
