use super::*;
use crate::app::{
    field_walk::probe::{Screen, walk_round},
    harness::chord,
};

/// What counts is the difference, not that something was typed.
#[test]
fn a_draft_typed_back_is_no_change() {
    let stored = Stored::new("em_np".to_owned());
    assert!(!stored.differs(&"em_np".to_owned()));
    assert!(stored.differs(&"em_npp".to_owned()));
}

/// Only the save under way is answered; one that failed leaves what is stored as it was.
#[test]
fn an_answer_belongs_to_its_save() {
    let mut first = Stored::new(1);
    let mut second = Stored::new(1);
    let early = first.send(2);
    let number = second.send(3);
    assert_ne!(early, number, "over every window");
    assert!(!second.answered(early, true));
    assert!(second.saving() && second.on_its_way(&3) && !second.on_its_way(&4));
    assert!(second.answered(number, false));
    assert_eq!((*second.kept(), second.saving()), (1, false));
    assert!(!second.answered(number, true), "answered once");
    let number = second.send(3);
    assert!(second.answered(number, true));
    assert!(!second.differs(&3));
}

#[test]
fn debug_leaves_the_draft_out() {
    let mut stored = Stored::new("hunter2".to_owned());
    stored.send("hunter3".to_owned());
    assert!(!format!("{stored:?}").contains("hunter"));
}

#[test]
fn the_question_has_every_key() {
    let answer = |keys: &str, captured| match key(&chord(keys), captured) {
        KeyAction::Run(answer) => Some(answer),
        _ => None,
    };
    assert_eq!(answer("Enter", false), Some(Answer::Save));
    assert_eq!(answer("Enter", true), None, "a button took it");
    for captured in [false, true] {
        assert_eq!(answer("Escape", captured), Some(Answer::Cancel));
    }
    for keys in ["y", "n", "ArrowDown", "Delete", "F8", "Alt+Enter"] {
        assert!(matches!(key(&chord(keys), false), KeyAction::Nothing));
    }
    assert!(matches!(
        key(&chord("Shift+Tab"), false),
        KeyAction::Walk(true)
    ));
}

fn asked(saving: bool) -> Element<'static, Message> {
    let question = Question {
        next: Next::<()>::Leave(Then::Quit),
        saving,
    };
    view(&question, |_| Message::Press, theme::tokens(false))
}

/// Three buttons, each a stop, Discard with its access key; while the save runs Cancel alone.
#[tokio::test]
async fn the_questions_buttons_are_a_ring() {
    crate::app::field_walk::settle_probe::waits(asked(false), "Discard").await;
    let mut screen = Screen::new(asked(false)).await;
    let stops = walk_round(&mut screen, "changes not saved");
    assert_eq!(stops.len(), 3, "{stops:?}");
    let (sent, taken) = screen.type_letter('d', true);
    assert!(taken || !sent.is_empty(), "Alt+D is Discard's");

    let mut screen = Screen::new(asked(true)).await;
    assert_eq!(screen.stops().len(), 1);
}
