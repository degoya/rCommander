//! The keyboard of a job's question over its progress window (RC-120-85): both windows as the
//! app draws them, the operations run over them in both orders, as iced may.

use iced::{keyboard::key::Named, window};
use rc_engine::ConflictChoice;

use super::tests::{asking, id_of, show};
use crate::app::{
    Message,
    dialog_windows::DialogWindow,
    field_walk::{
        probe::Screen,
        ring_beside_tests::{run_over, tab_over},
        ring_unasked_tests::{over, rested},
    },
    file_ops::{FileOpsMsg, SAFE_ID},
    harness::Harness,
    queue_window::QueueMsg,
};

/// A job that asks in the foreground, its question's window over its progress window, the
/// question with the keyboard: both ids, the question's first.
async fn question_over_progress(
    kind: DialogWindow,
) -> (tempfile::TempDir, Harness, window::Id, window::Id) {
    let (root, mut harness, _main, _job) = Box::pin(asking(kind, false)).await;
    let _ = harness.app.sync_dialog_windows();
    let question = show(&mut harness, kind).await;
    let progress = show(&mut harness, DialogWindow::Progress).await;
    let _ = harness.app.sync_dialog_windows();
    keyboard_to(&mut harness, question, true).await;
    (root, harness, question, progress)
}

async fn keyboard_to(harness: &mut Harness, id: window::Id, has: bool) {
    harness
        .send(Message::Queue(QueueMsg::Focused(id, has)))
        .await;
}

async fn window_of(harness: &Harness, id: window::Id) -> Screen<'_> {
    Screen::of(harness.app.window_root(id)).await
}

/// The ring on the safe answer, as the question opens.
fn opens(screens: &mut [&mut Screen<'_>]) {
    run_over(
        screens,
        iced::advanced::widget::operation::focusable::focus(SAFE_ID.into()),
    );
}

/// The question's ring in both orders of the windows: on the safe answer as it opens, round its
/// own stops with Tab and Shift+Tab, never on the progress window's buttons - with the keyboard
/// in the question's window, still in the progress window's as far as the system said, and
/// unknown.
#[tokio::test]
async fn tab_walks_the_question_not_the_progress_window() {
    for kind in [DialogWindow::Conflict, DialogWindow::JobError] {
        let (_root, mut harness, question, progress) = question_over_progress(kind).await;
        for said in [Some(question), Some(progress), None] {
            match said {
                Some(id) => keyboard_to(&mut harness, id, true).await,
                None => keyboard_to(&mut harness, progress, false).await,
            }
            let walked = harness.app.dialog_windows.keyboard();
            assert_eq!(walked, Some(question), "{kind:?}, the system said {said:?}");
            for progress_first in [true, false] {
                let mut front = window_of(&harness, question).await;
                let mut behind = window_of(&harness, progress).await;
                // "Pause" has the ring, as in the report.
                behind.tab(false);
                assert_eq!(behind.at(), Some(0));
                let count = front.stops().len();
                let mut run = |act: &dyn Fn(&mut [&mut Screen<'_>])| {
                    if progress_first {
                        act(&mut [&mut behind, &mut front]);
                    } else {
                        act(&mut [&mut front, &mut behind]);
                    }
                    let order = format!("{kind:?}, progress first: {progress_first}");
                    assert_eq!(behind.at(), None, "{order}: no ring behind");
                    front.at().unwrap_or_else(|| panic!("{order}: no ring"))
                };
                let mut at = run(&opens);
                for _ in 0..count {
                    let next = run(&|screens| tab_over(screens, false, walked));
                    assert_eq!(next, (at + 1) % count, "Tab");
                    at = next;
                }
                let back = run(&|screens| tab_over(screens, true, walked));
                assert_eq!(back, (at + count - 1) % count, "Shift+Tab");
            }
        }
    }
}

/// Enter and Space press the safe answer of the question; in the progress window behind it they
/// press nothing, nor does a letter with Alt, wherever its ring is.
#[tokio::test]
async fn no_key_presses_a_button_behind_the_question() {
    let (_root, harness, question, progress) = question_over_progress(DialogWindow::Conflict).await;
    let mut front = window_of(&harness, question).await;
    let mut behind = window_of(&harness, progress).await;
    behind.tab(false);
    for key in [Named::Enter, Named::Space] {
        let (messages, taken) = behind.press(key);
        assert!(taken && messages.is_empty(), "{key:?}: {messages:?}");
    }
    let letters: Vec<char> = behind
        .stops()
        .iter()
        .filter_map(|stop| stop.letter)
        .collect();
    assert!(!letters.is_empty(), "its buttons have access keys");
    for letter in letters {
        let (messages, _) = behind.type_letter(letter, true);
        assert!(messages.is_empty(), "Alt+{letter}: {messages:?}");
    }

    opens(&mut [&mut behind, &mut front]);
    for key in [Named::Enter, Named::Space] {
        let (messages, taken) = front.press(key);
        assert!(taken, "{key:?}");
        assert!(
            matches!(
                messages[..],
                [Message::FileOps(FileOpsMsg::Conflict {
                    choice: ConflictChoice::Skip,
                    for_all: false,
                    ..
                })]
            ),
            "{key:?}: {messages:?}"
        );
    }
    let stops = front.stops();
    let lettered = stops
        .iter()
        .find_map(|stop| stop.letter)
        .expect("an answer with an access key");
    let (messages, taken) = front.type_letter(lettered, true);
    assert!(taken && messages.len() == 1, "Alt+{lettered}: {messages:?}");
}

/// A click into the question takes its ring away; Tab begins again in the question.
#[tokio::test]
async fn after_a_click_tab_begins_in_the_question() {
    let (_root, harness, question, progress) = question_over_progress(DialogWindow::Conflict).await;
    for progress_first in [true, false] {
        let mut front = window_of(&harness, question).await;
        let mut behind = window_of(&harness, progress).await;
        front.focus(SAFE_ID);
        crate::app::field_walk::settle_probe::settled(&mut front);
        front.click("Existing");
        assert_eq!(front.at(), None, "the click takes the ring");
        let walked = harness.app.dialog_windows.keyboard();
        if progress_first {
            tab_over(&mut [&mut behind, &mut front], false, walked);
        } else {
            tab_over(&mut [&mut front, &mut behind], false, walked);
        }
        assert_eq!((front.at(), behind.at()), (Some(0), None));
    }
}

/// The question answered, the progress window gets the keyboard and takes its keys again; the
/// next question takes the same window back and has the keyboard and the ring again.
#[tokio::test]
async fn the_progress_window_has_the_keyboard_between_two_questions() {
    let (_root, mut harness, question, progress) =
        question_over_progress(DialogWindow::Conflict).await;
    let job = harness.app.file_ops.jobs.asking().expect("it asks").id();
    let books = &harness.app.dialog_windows;
    assert_eq!(books.front_after(question), Some(progress), "handed back");
    let tracked = harness.app.file_ops.jobs.get_mut(job).expect("followed");
    let asked = tracked.snapshot.question.take();
    let _ = harness.app.sync_dialog_windows();
    assert_eq!(harness.app.dialog_windows.kind_of(question), None);
    keyboard_to(&mut harness, progress, true).await;
    assert_eq!(harness.app.dialog_windows.keyboard(), Some(progress));
    {
        let mut alone = window_of(&harness, progress).await;
        alone.tab(false);
        let (messages, _) = alone.press(Named::Enter);
        assert!(
            matches!(messages[..], [Message::FileOps(FileOpsMsg::Pause(_))]),
            "{messages:?}"
        );
    }

    let tracked = harness.app.file_ops.jobs.get_mut(job).expect("followed");
    tracked.snapshot.question = asked;
    let _ = harness.app.sync_dialog_windows();
    assert_eq!(id_of(&harness, DialogWindow::Conflict), question, "reused");
    show(&mut harness, DialogWindow::Conflict).await;
    assert_eq!(
        harness.app.dialog_windows.keyboard(),
        Some(question),
        "before the system says so"
    );
    let mut front = window_of(&harness, question).await;
    let mut behind = window_of(&harness, progress).await;
    opens(&mut [&mut front, &mut behind]);
    let (messages, _) = front.press(Named::Enter);
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(behind.press(Named::Enter).0.is_empty());
}

/// The question's window, hidden after an answer and taken back for the next question, guards that
/// one from the arrows afresh.
#[tokio::test]
async fn a_window_taken_back_guards_its_next_question_again() {
    let (_root, mut harness, question, _progress) =
        question_over_progress(DialogWindow::Conflict).await;
    let mut front = window_of(&harness, question).await;
    opens(&mut [&mut front]);
    rested(&mut front);
    front.press(Named::ArrowRight);
    assert_eq!(over(&mut front), [true], "after the pause");
    let tree = front.into_tree();

    let job = harness.app.file_ops.jobs.asking().expect("it asks").id();
    let tracked = harness.app.file_ops.jobs.get_mut(job).expect("followed");
    let asked = tracked.snapshot.question.take();
    let _ = harness.app.sync_dialog_windows();
    let mut hidden = Screen::next(harness.app.window_root(question), tree).await;
    assert!(over(&mut hidden).is_empty(), "nothing asked");
    let tree = hidden.into_tree();

    let tracked = harness.app.file_ops.jobs.get_mut(job).expect("followed");
    tracked.snapshot.question = asked;
    let _ = harness.app.sync_dialog_windows();
    assert_eq!(id_of(&harness, DialogWindow::Conflict), question, "reused");
    show(&mut harness, DialogWindow::Conflict).await;
    let mut front = Screen::next(harness.app.window_root(question), tree).await;
    assert_eq!(over(&mut front), [false], "the next question");
}
