//! Leaving the app with changes in the diff window that are not saved (RC-130-20): quitting,
//! installing an update and the idle update ask or wait first; Save and Discard go on, Cancel
//! and a save that fails leave everything open.

use std::time::Duration;

use iced::window;
use rc_engine::{Command, EngineEvent, JobOptions, Outcome, PanelId, TransferRequest};
use tempfile::TempDir;

use super::tests::{LEFT, RIGHT, computed, opened, read, saved, send, trees};
use super::{Answer, EditMsg};
use crate::app::{
    Effect, Message,
    compare::{Ask, Note, Then},
    dialog_windows::{DialogWindow, DialogWindows},
    harness::Harness,
    quit::QuitMsg,
    settings::SettingsMessage,
};

/// The diff window with the left line copied to the right, not saved.
async fn changed(root: &TempDir) -> Harness {
    let mut harness = opened(root).await;
    harness.press("F6").await;
    harness.press("Alt+ArrowRight").await;
    computed(&mut harness).await;
    assert!(harness.app.compare_unsaved());
    harness
}

/// The main window's X or Alt+F4, which quit as F10 does.
async fn close_main(harness: &mut Harness) {
    let main = harness
        .app
        .dialog_windows
        .main()
        .unwrap_or_else(window::Id::unique);
    harness.send(Message::CloseRequested(main)).await;
}

fn asked(harness: &Harness) -> Option<Ask> {
    harness.app.compare.diff.as_ref().and_then(|w| w.ask)
}

fn leaving(harness: &Harness) -> bool {
    harness.app.quit.leaving
}

#[tokio::test]
async fn quitting_with_changes_asks_and_cancel_leaves_everything_open() {
    let root = trees();
    let mut harness = changed(&root).await;
    // Asked again it still only asks.
    for _ in 0..2 {
        close_main(&mut harness).await;
        assert_eq!(asked(&harness), Some(Ask::Unsaved(Then::Quit)));
        assert!(!leaving(&harness), "the question comes first");
    }
    harness.press("Escape").await;
    assert_eq!(asked(&harness), None);
    assert!(harness.app.compare_unsaved(), "the changes are still there");
    assert!(!leaving(&harness));
}

#[tokio::test]
async fn save_writes_the_changes_and_then_quits() {
    let root = trees();
    let mut harness = changed(&root).await;
    close_main(&mut harness).await;
    harness.press("Enter").await;
    assert!(!leaving(&harness), "the save first");
    saved(&mut harness).await;
    assert_eq!(read(&root, "right"), LEFT);
    assert!(leaving(&harness));
}

#[tokio::test]
async fn discard_quits_without_writing() {
    let root = trees();
    let mut harness = changed(&root).await;
    close_main(&mut harness).await;
    send(&mut harness, EditMsg::Answer(Answer::Discard)).await;
    assert_eq!(read(&root, "right"), RIGHT);
    assert!(leaving(&harness));
}

#[tokio::test]
async fn a_save_that_fails_quits_nothing() {
    let root = trees();
    let mut harness = changed(&root).await;
    close_main(&mut harness).await;
    harness.press("Enter").await;
    let window = harness.app.compare.diff.as_ref().expect("open");
    let (generation, side) = (window.generation, window.saving[0].side);
    send(
        &mut harness,
        EditMsg::Saved(generation, side, Err("permission_denied")),
    )
    .await;
    assert!(!leaving(&harness));
    let window = harness.app.compare.diff.as_ref().expect("still open");
    assert_eq!(window.note, Some(Note::Failed("permission_denied")));
    assert_eq!(window.then, None, "a later save does not quit");
    assert!(window.unsaved());
}

#[tokio::test]
async fn an_unchanged_comparison_quits_at_once() {
    let root = trees();
    let mut harness = opened(&root).await;
    harness.press("F6").await;
    close_main(&mut harness).await;
    assert_eq!(asked(&harness), None);
    assert!(leaving(&harness));
}

/// A line being typed counts: Cancel leaves it in its field, Save takes it along.
#[tokio::test]
async fn a_line_being_typed_is_asked_about_and_saved() {
    let root = trees();
    let mut harness = opened(&root).await;
    harness.press("F6").await;
    harness.press("Enter").await;
    send(&mut harness, EditMsg::Field("deux".into())).await;
    close_main(&mut harness).await;
    assert_eq!(asked(&harness), Some(Ask::Unsaved(Then::Quit)));
    assert!(!leaving(&harness));
    harness.press("Escape").await;
    let window = harness.app.compare.diff.as_ref().expect("open");
    assert_eq!(
        window.field.as_ref().map(|field| field.text.as_str()),
        Some("deux")
    );

    close_main(&mut harness).await;
    send(&mut harness, EditMsg::Answer(Answer::Save)).await;
    saved(&mut harness).await;
    assert_eq!(read(&root, "left"), "one\ndeux\nthree\n");
    assert!(leaving(&harness));
}

/// While a save runs the line cannot go into the text; it is saved after it, then the app quits.
#[tokio::test]
async fn a_line_typed_while_a_save_runs_is_saved_after_it() {
    let root = trees();
    let mut harness = changed(&root).await;
    harness.press("Enter").await;
    send(&mut harness, EditMsg::Field("deux".into())).await;
    send(&mut harness, EditMsg::Save).await;
    close_main(&mut harness).await;
    send(&mut harness, EditMsg::Answer(Answer::Save)).await;
    saved(&mut harness).await;
    assert!(!leaving(&harness), "the typed line is not written yet");
    saved(&mut harness).await;
    assert_eq!(read(&root, "right"), LEFT);
    assert_eq!(read(&root, "left"), "one\ndeux\nthree\n");
    assert!(leaving(&harness));
}

/// A copy that waits for the answer to its conflict about `right/a.txt`, started outside the
/// window.
async fn waiting_copy(harness: &mut Harness, root: &TempDir) {
    let copy = Command::OpsCopy(TransferRequest {
        panel: Some(PanelId::Left),
        sources: vec!["a.txt".into()],
        target: Some(root.path().join("right").to_string_lossy().into_owned()),
        options: JobOptions::default(),
        rename_mask: None,
    });
    let engine = harness.app.engine().clone();
    let Ok(Outcome::Job(job)) = engine.dispatch(copy).await else {
        panic!("a job");
    };
    for _ in 0..500 {
        if engine.ops().job(job.id).expect("known").question.is_some() {
            harness.settle().await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("job {} asked nothing", job.id);
}

#[tokio::test]
async fn the_question_about_the_jobs_follows() {
    let root = trees();
    let mut harness = changed(&root).await;
    waiting_copy(&mut harness, &root).await;
    close_main(&mut harness).await;
    assert_eq!(asked(&harness), Some(Ask::Unsaved(Then::Quit)));
    assert_eq!(harness.app.quit.asking, None, "one question at a time");
    send(&mut harness, EditMsg::Answer(Answer::Discard)).await;
    assert_eq!(harness.app.quit.asking, Some(1));
    assert!(!leaving(&harness));
}

/// The diff window works on beside the question about the jobs: what changed there meanwhile is
/// asked about before the app ends.
#[tokio::test]
async fn changes_made_beside_the_question_about_the_jobs_are_asked_about() {
    let root = trees();
    let mut harness = opened(&root).await;
    harness.press("F6").await;
    harness
        .send(Message::Engine(EngineEvent::Quit { unfinished: 1 }))
        .await;
    assert_eq!(harness.app.quit.asking, Some(1));
    let copy = EditMsg::Copy(rc_engine::compare::Direction::LeftToRight);
    send(&mut harness, copy).await;
    harness.send(Message::Quit(QuitMsg::Confirm)).await;
    assert_eq!(asked(&harness), Some(Ask::Unsaved(Then::Quit)));
    assert!(!leaving(&harness));
}

/// The engine held an install back: the question, then the install asked for again. The
/// settings' window, which locks the main window, makes way for the card.
#[tokio::test]
async fn an_update_asks_first_and_installs_after_the_answer() {
    let root = trees();
    let mut harness = changed(&root).await;
    harness.send(Message::Settings(SettingsMessage::Open)).await;
    harness.send(Message::Engine(EngineEvent::UpdateHeld)).await;
    assert_eq!(asked(&harness), Some(Ask::Unsaved(Then::Install)));
    assert!(harness.app.settings.is_none(), "the card can be reached");
    let answer = Message::Compare(super::edit(EditMsg::Answer(Answer::Discard)));
    let effects = harness.app.apply(answer);
    assert!(
        matches!(
            effects.as_slice(),
            [Effect::Dispatch(_, commands)]
                if matches!(commands.as_slice(), [Command::InstallUpdate {}])
        ),
        "the install again"
    );
    assert!(!harness.app.compare_unsaved());
}

/// Changes made while the update was handed over: the update is taken back meanwhile and asked
/// for again after the answer; Cancel leaves none that installs at a later quit (RC-130-89).
#[tokio::test]
async fn changes_at_the_end_of_a_hand_over_ask_for_the_update_again() {
    let root = trees();
    let mut harness = changed(&root).await;
    let engine = harness.app.engine().clone();
    engine.pretend_update_handed(root.path().join("data"));
    let effects = harness
        .app
        .apply(Message::Engine(EngineEvent::Quit { unfinished: 0 }));
    assert_eq!(asked(&harness), Some(Ask::Unsaved(Then::Install)));
    assert!(
        matches!(effects.last(), Some(Effect::Task(_))),
        "taken back"
    );
    assert!(!harness.app.quit.leaving);
}

/// With the dialogs in windows of their own and the keyboard elsewhere, no dialog is "open": the
/// changes alone keep the idle update waiting, and quitting brings their window to the front.
#[tokio::test]
async fn changes_in_a_window_of_their_own_hold_the_idle_update() {
    let root = trees();
    let mut harness = changed(&root).await;
    harness.app.dialog_windows = DialogWindows::new(window::Id::unique(), Vec::new());
    harness.send(Message::DialogWindows(true)).await;
    let _ = harness.app.sync_dialog_windows();
    assert!(harness.app.windowed(DialogWindow::Compare));
    assert!(!harness.app.dialog_open(), "the keyboard is elsewhere");
    assert!(harness.app.idle_update_waits());
    let effects = harness
        .app
        .apply(Message::Engine(EngineEvent::Quit { unfinished: 0 }));
    assert!(matches!(effects.as_slice(), [Effect::Task(_)]), "in front");
    assert_eq!(asked(&harness), Some(Ask::Unsaved(Then::Quit)));

    send(&mut harness, EditMsg::Answer(Answer::Save)).await;
    saved(&mut harness).await;
    assert!(!harness.app.idle_update_waits());
}

/// A line only opened is no change: nothing is asked, and nothing of it reaches the file.
#[tokio::test]
async fn a_line_opened_and_not_changed_is_no_change() {
    for open in ["Enter", "Insert"] {
        let root = trees();
        let mut harness = opened(&root).await;
        harness.press("F6").await;
        harness.press(open).await;
        let field = |harness: &Harness| {
            let window = harness.app.compare.diff.as_ref();
            window.and_then(|window| window.field.clone())
        };
        let text = field(&harness).expect("a line in the field").text;
        assert!(!harness.app.compare_unsaved(), "{open} alone");
        send(&mut harness, EditMsg::Field("deux".into())).await;
        assert!(harness.app.compare_unsaved(), "{open}, then typed");
        send(&mut harness, EditMsg::Field(text)).await;
        assert!(!harness.app.compare_unsaved(), "{open}, typed back");
        close_main(&mut harness).await;
        assert_eq!(asked(&harness), None);
        assert!(leaving(&harness));
    }
}

/// Saving another change on the way out leaves a new line nothing was typed in out of the file.
#[tokio::test]
async fn a_new_line_left_empty_is_not_saved_with_the_other_changes() {
    let root = trees();
    let mut harness = changed(&root).await;
    harness.press("Insert").await;
    close_main(&mut harness).await;
    send(&mut harness, EditMsg::Answer(Answer::Save)).await;
    saved(&mut harness).await;
    assert_eq!(read(&root, "left"), LEFT);
    assert_eq!(read(&root, "right"), LEFT);
    assert!(leaving(&harness));
}

/// The X of the compare window asks about a line typed, as the button "Close" does, and closes at
/// once over one only opened; Escape closes the field first and leaves the window open.
#[tokio::test]
async fn the_x_asks_about_a_line_typed_and_escape_closes_the_field_first() {
    let root = trees();
    let mut harness = opened(&root).await;
    harness.app.dialog_windows = DialogWindows::new(window::Id::unique(), Vec::new());
    harness.send(Message::DialogWindows(true)).await;
    let _ = harness.app.sync_dialog_windows();
    let id = harness.app.dialog_windows.id_of(DialogWindow::Compare);
    let x = Message::CloseRequested(id.expect("a window of its own"));
    harness.app.dialog_windows.focus(id.expect("open"), true);

    harness.press("F6").await;
    harness.press("Enter").await;
    send(&mut harness, EditMsg::Field("deux".into())).await;
    harness.send(x.clone()).await;
    assert_eq!(asked(&harness), Some(Ask::Unsaved(Then::Close)));
    // Over the question the X cancels it, as Escape does; the line is still there.
    harness.send(x.clone()).await;
    assert_eq!(asked(&harness), None);
    assert!(harness.app.compare_unsaved());

    harness.press("Escape").await;
    let window = harness.app.compare.diff.as_ref().expect("still open");
    assert_eq!((&window.field, window.ask), (&None, None));

    harness.press("Enter").await;
    harness.send(x).await;
    assert!(harness.app.compare.diff.is_none(), "nothing to ask about");
}

/// The button "Edit mode" beside a line typed keeps the line; while a save runs, when nothing may
/// change, the edit mode stays on with it.
#[tokio::test]
async fn leaving_the_edit_mode_keeps_a_line_typed() {
    let root = trees();
    let mut harness = changed(&root).await;
    harness.press("Enter").await;
    send(&mut harness, EditMsg::Field("deux".into())).await;
    send(&mut harness, EditMsg::Save).await;
    send(&mut harness, EditMsg::Toggle).await;
    let window = harness.app.compare.diff.as_ref().expect("open");
    assert!(window.edit.is_some() && window.typed(), "a save runs");
    saved(&mut harness).await;

    send(&mut harness, EditMsg::Toggle).await;
    let window = harness.app.compare.diff.as_ref().expect("open");
    assert!(window.edit.is_none() && window.field.is_none());
    assert!(window.dirty(), "the line is a change of the text");
    computed(&mut harness).await;
    close_main(&mut harness).await;
    send(&mut harness, EditMsg::Answer(Answer::Save)).await;
    saved(&mut harness).await;
    assert_eq!(read(&root, "left"), "one\ndeux\nthree\n");
}

/// The window's own way in, [`App::update`], tells the engine about the changes and that they are
/// gone: what an install looks at before the hand-over.
#[tokio::test]
async fn every_update_of_the_window_notes_whether_changes_are_unsaved() {
    let root = trees();
    let mut harness = opened(&root).await;
    let step = |harness: &mut Harness, message: Message| {
        let _ = harness.app.update(message);
        harness.app.engine().unsaved_edits()
    };
    let edit = |message| Message::Compare(super::edit(message));
    let key = |keys: &str| Message::Key(keys.parse().expect("a chord"));
    assert!(!step(&mut harness, key("F6")));
    assert!(!step(&mut harness, key("Enter")), "only opened");
    assert!(step(&mut harness, edit(EditMsg::Field("deux".into()))));
    assert!(!step(&mut harness, key("Escape")), "the field closed");
    assert!(step(&mut harness, key("Alt+ArrowRight")), "a block copied");
    let close = Message::Compare(crate::app::compare::CompareMsg::DiffClose);
    assert!(step(&mut harness, close), "the question is open");
    let discard = edit(EditMsg::Answer(Answer::Discard));
    assert!(!step(&mut harness, discard), "discarded");
}

/// The system's box after a lost graphics device says when the restart loses changes: the diff
/// window's own question would be drawn by a window that draws nothing any more.
#[tokio::test]
async fn the_restart_after_a_lost_device_names_unsaved_changes() {
    let root = trees();
    let mut harness = opened(&root).await;
    let lost = crate::i18n::t!("gpu_loss.unsaved");
    harness.press("F6").await;
    assert!(!harness.app.gpu_loss_text().contains(lost));
    harness.press("Alt+ArrowRight").await;
    assert!(harness.app.gpu_loss_text().contains(lost));
}
