//! The question before an editor window drops changes, played through every window alike
//! (RC-130-52): each window's `unsaved_tests.rs` says how it opens, is edited and is answered
//! ([`Case`]) and calls [`whole_flow`].

use iced::window;

use super::{Answer, Editing, Next};
use crate::app::{
    Message,
    compare::Then,
    dialog_windows::{DialogWindow, DialogWindows},
    harness::Harness,
};

/// How one window is played: a field of its form, stored as [`Case::STORED`].
pub trait Case: Editing {
    const STORED: &'static str;
    /// Another text for the field, one a save takes.
    const TYPED: &'static str = "typed";

    /// The window opened over what is stored, the form on it.
    fn open(harness: &mut Harness);
    /// `text` typed into the field.
    fn typed(text: &str) -> Message;
    /// The field's text.
    fn text(&self) -> String;
    /// The window's Close.
    fn close() -> Message;
    /// The number of the save under way.
    fn number(&self) -> Option<u64>;
    /// The engine's answer to the save `number`.
    fn saved(number: u64, stored: bool) -> Message;
    /// Whether the window shows an error.
    fn failed(&self) -> bool;
}

/// The window open in a harness; `own`: in a window of its own, which has the keyboard.
pub async fn opened<E: Case>(own: bool) -> (tempfile::TempDir, Harness) {
    let (root, mut harness) = Harness::temp().await;
    harness.app.dialog_windows = DialogWindows::new(window::Id::unique(), Vec::new());
    harness.send(Message::DialogWindows(own)).await;
    E::open(&mut harness);
    if own || E::KIND == DialogWindow::Associations {
        let _ = harness.app.sync_dialog_windows();
        let id = harness.app.dialog_windows.id_of(E::KIND);
        harness
            .app
            .dialog_windows
            .focus(id.expect("a window of its own"), true);
    }
    (root, harness)
}

/// The same with the field changed.
async fn changed<E: Case>(own: bool) -> (tempfile::TempDir, Harness) {
    let (root, mut harness) = opened::<E>(own).await;
    harness.send(E::typed(E::TYPED)).await;
    assert!(harness.app.any_unsaved(), "{:?} has changes", E::KIND);
    (root, harness)
}

fn is_open<E: Case>(harness: &Harness) -> bool {
    E::of(&harness.app).is_some()
}

pub fn asks<E: Case>(harness: &Harness) -> bool {
    E::of(&harness.app).is_some_and(|window| window.question().is_some())
}

fn text<E: Case>(harness: &Harness) -> String {
    E::of(&harness.app).expect("open").text()
}

/// The engine answers the save under way.
pub async fn answered<E: Case>(harness: &mut Harness, stored: bool) {
    let number = E::of(&harness.app).and_then(Case::number);
    let number = number.expect("a save under way");
    harness.send(E::saved(number, stored)).await;
}

/// The main window's X.
async fn quit(harness: &mut Harness) {
    let main = harness.app.dialog_windows.main().expect("the main window");
    harness.send(Message::CloseRequested(main)).await;
}

/// Everything the windows have in common; each part boxed, as `Harness::send` is.
pub async fn whole_flow<E: Case>() {
    Box::pin(unchanged_closes_at_once::<E>()).await;
    Box::pin(changed_asks::<E>()).await;
    Box::pin(failed_save_keeps_the_draft::<E>()).await;
    Box::pin(late_answer_is_not_taken::<E>()).await;
    Box::pin(quitting_asks::<E>()).await;
    Box::pin(the_window_x_and_f10::<E>()).await;
}

async fn unchanged_closes_at_once<E: Case>() {
    let kind = E::KIND;
    let (_root, mut harness) = opened::<E>(false).await;
    harness.send(E::close()).await;
    assert!(!is_open::<E>(&harness), "{kind:?} closes");

    let (_root, mut harness) = changed::<E>(false).await;
    harness.send(E::typed(E::STORED)).await;
    assert!(!harness.app.any_unsaved(), "{kind:?}: typed back");
    harness.press("Escape").await;
    assert!(!is_open::<E>(&harness), "{kind:?} closes without asking");
}

async fn changed_asks<E: Case>() {
    let kind = E::KIND;
    let (_root, mut harness) = changed::<E>(false).await;
    harness.send(E::close()).await;
    assert!(asks::<E>(&harness), "{kind:?}: Close asks");
    // Nothing else is taken meanwhile, and Escape keeps everything.
    harness.send(E::typed("meanwhile")).await;
    harness.send(E::close()).await;
    assert!(asks::<E>(&harness));
    harness.press("Escape").await;
    assert!(!asks::<E>(&harness), "{kind:?}: cancelled");
    assert_eq!(text::<E>(&harness), E::TYPED);

    // Save, and the window goes once the engine has answered.
    harness.press("Escape").await;
    assert!(asks::<E>(&harness), "{kind:?}: Escape asks");
    harness.press("Enter").await;
    assert!(is_open::<E>(&harness), "{kind:?}: the save first");
    let _ = harness.app.unsaved_answer::<E>(Answer::Discard);
    assert!(is_open::<E>(&harness), "{kind:?}: the save runs already");
    answered::<E>(&mut harness, true).await;
    assert!(!is_open::<E>(&harness), "{kind:?}: saved, then closed");

    let (_root, mut harness) = changed::<E>(false).await;
    harness.send(E::close()).await;
    let _ = harness.app.unsaved_answer::<E>(Answer::Discard);
    assert!(!is_open::<E>(&harness), "{kind:?}: discarded, then closed");
}

async fn failed_save_keeps_the_draft<E: Case>() {
    let kind = E::KIND;
    let (_root, mut harness) = changed::<E>(false).await;
    harness.send(E::close()).await;
    harness.press("Enter").await;
    answered::<E>(&mut harness, false).await;
    assert!(is_open::<E>(&harness), "{kind:?} stays open");
    assert!(!asks::<E>(&harness), "{kind:?}: the step is dropped");
    let window = E::of(&harness.app).expect("open");
    assert_eq!(window.text(), E::TYPED);
    assert!(window.changed() && window.failed(), "{kind:?} says why");
}

/// The answer to a save of a window closed meanwhile does nothing to the one opened anew, nor
/// does one after Cancel close the window.
async fn late_answer_is_not_taken<E: Case>() {
    let kind = E::KIND;
    let (_root, mut harness) = changed::<E>(false).await;
    harness.send(E::close()).await;
    harness.press("Enter").await;
    let late = E::of(&harness.app).and_then(Case::number).expect("a save");
    E::open(&mut harness);
    harness.send(E::typed(E::TYPED)).await;
    harness.send(E::close()).await;
    harness.press("Enter").await;
    harness.send(E::saved(late, true)).await;
    let window = E::of(&harness.app).expect("still open");
    assert!(window.saving() && window.changed(), "{kind:?}: another's");

    harness.press("Escape").await;
    answered::<E>(&mut harness, true).await;
    assert!(is_open::<E>(&harness), "{kind:?}: Cancel holds");
    assert!(!harness.app.any_unsaved(), "{kind:?}: and it is saved");
}

async fn quitting_asks<E: Case>() {
    let kind = E::KIND;
    let (_root, mut harness) = changed::<E>(false).await;
    for _ in 0..2 {
        quit(&mut harness).await;
        let question = E::of(&harness.app).and_then(Editing::question);
        assert!(
            matches!(
                question.map(|question| &question.next),
                Some(Next::Leave(Then::Quit))
            ),
            "{kind:?} asks before the app ends"
        );
        assert!(!harness.app.quit.leaving);
    }
    harness.press("Escape").await;
    assert!(!asks::<E>(&harness) && !harness.app.quit.leaving);

    quit(&mut harness).await;
    harness.press("Enter").await;
    answered::<E>(&mut harness, false).await;
    assert!(!harness.app.quit.leaving, "{kind:?}: not saved, no quit");
    quit(&mut harness).await;
    harness.press("Enter").await;
    assert!(!harness.app.quit.leaving, "{kind:?}: the save first");
    answered::<E>(&mut harness, true).await;
    assert!(harness.app.quit.leaving, "{kind:?}: saved, then quit");

    let (_root, mut harness) = changed::<E>(false).await;
    quit(&mut harness).await;
    for effect in harness.app.unsaved_answer::<E>(Answer::Discard) {
        if let crate::app::Effect::Dispatch(_, commands) = effect {
            assert!(matches!(commands[..], [rc_engine::Command::Quit {}]));
        }
    }
    assert!(!harness.app.any_unsaved(), "{kind:?}: discarded");
    quit(&mut harness).await;
    assert!(harness.app.quit.leaving, "{kind:?}: then quit");
}

/// In a window of its own: the X and F10 ask, and answer the question with Cancel.
async fn the_window_x_and_f10<E: Case>() {
    let kind = E::KIND;
    let (_root, mut harness) = changed::<E>(true).await;
    let id = harness.app.dialog_windows.id_of(kind).expect("its window");
    harness.send(Message::CloseRequested(id)).await;
    assert!(asks::<E>(&harness), "{kind:?}: the X asks");
    harness.send(Message::CloseRequested(id)).await;
    assert!(!asks::<E>(&harness), "{kind:?}: the X cancels");
    harness.press("F10").await;
    assert!(asks::<E>(&harness), "{kind:?}: F10 asks");
    harness.press("F10").await;
    assert!(!asks::<E>(&harness), "{kind:?}: F10 cancels");
    assert_eq!(text::<E>(&harness), E::TYPED);
    assert!(!harness.app.quit.leaving);
}
