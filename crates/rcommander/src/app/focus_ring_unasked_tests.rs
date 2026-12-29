//! The guard of a job's question against the arrows meant for the file list (RC-130-90): right
//! after it opened they move nothing and reach nobody, and Enter answers Skip; Tab and the letters
//! work at once; the guard starts with each opening. The times are `theme/focus/unasked_tests.rs`'s;
//! here a guard is set to one side of the pause, so no test waits for the clock.

use std::{any::Any, time::Instant};

use iced::{
    Element, Rectangle,
    advanced::widget::{Id, Operation},
    event::Event,
    keyboard::key::Named,
    window,
};
use rc_engine::ConflictChoice;

use super::{
    probe::{Screen, two_trees},
    ring_arrows_tests::{ARROWS, cancel, conflict, file_ops_layer, go, skips},
    settle_probe::waits_in,
};
use crate::{
    app::{
        Message,
        file_ops::{FileOpsMsg, SAFE_ID},
        harness::Harness,
    },
    theme::{
        focus::unasked::{Guard, PAUSE},
        mnemonic::Scope,
    },
};

/// Every guard of a screen: replaced by `set`, if any, and whether each is over.
struct Guards {
    set: Option<Guard>,
    over: Vec<bool>,
}

impl Operation for Guards {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn custom(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Any) {
        if let Some(guard) = state.downcast_mut::<Guard>() {
            if let Some(set) = self.set {
                *guard = set;
            }
            self.over.push(guard.is_over());
        }
    }
}

fn guards(screen: &mut Screen<'_>, set: Option<Guard>) -> Vec<bool> {
    let mut guards = Guards {
        set,
        over: Vec::new(),
    };
    screen.run(&mut guards);
    guards.over
}

/// The next frame of a window made by [`Screen::new`].
fn scoped(harness: &Harness) -> Element<'_, Message> {
    Scope::new(file_ops_layer(harness)).into()
}

/// The pause since the opening is there.
pub fn rested(screen: &mut Screen<'_>) {
    let long_ago = Instant::now().checked_sub(PAUSE).expect("an instant");
    assert_eq!(guards(screen, Some(Guard::new(long_ago))), [false]);
}

/// The question opens as the next key comes, however long the test took to draw it.
fn opening(screen: &mut Screen<'_>) {
    let soon = Instant::now() + PAUSE * 100;
    assert_eq!(guards(screen, Some(Guard::new(soon))), [false]);
}

/// `key` is ignored: taken from the dialog, and the ring stays.
fn ignored(screen: &mut Screen<'_>, key: Named) {
    let before = screen.at();
    let (messages, taken) = screen.press(key);
    assert!(taken, "{key:?} does not reach the dialog");
    assert!(messages.is_empty(), "{key:?}: {messages:?}");
    assert_eq!(screen.at(), before, "{key:?}");
}

#[tokio::test]
async fn an_arrow_and_enter_meant_for_the_list_answer_skip() {
    let (_root, mut harness) = two_trees().await;
    let job = conflict(&mut harness).await;
    for arrow in ARROWS {
        // A window of its own: Skip has the ring.
        let mut screen = Screen::new(file_ops_layer(&harness)).await;
        screen.focus(SAFE_ID);
        for _ in 0..3 {
            opening(&mut screen);
            ignored(&mut screen, arrow);
        }
        let (messages, _) = screen.press(Named::Enter);
        assert!(skips(&messages), "{arrow:?}: {messages:?}");
        // In the main window nothing has it, and Enter answers nothing.
        let mut screen = Screen::new(file_ops_layer(&harness)).await;
        opening(&mut screen);
        ignored(&mut screen, arrow);
        let (messages, _) = screen.press(Named::Enter);
        assert!(messages.is_empty(), "{arrow:?}: {messages:?}");
    }
    cancel(&mut harness, job).await;
}

#[tokio::test]
async fn tab_and_the_letters_work_at_once_and_the_arrows_after_the_pause() {
    let (_root, mut harness) = two_trees().await;
    let job = conflict(&mut harness).await;
    {
        let mut screen = Screen::new(file_ops_layer(&harness)).await;
        screen.focus(SAFE_ID);
        opening(&mut screen);
        let skip = screen.at().expect("Skip");
        screen.tab(false);
        assert_eq!(screen.at(), Some(skip + 1), "Tab");
        ignored(&mut screen, Named::ArrowLeft);
        opening(&mut screen);
        let (messages, _) = screen.type_letter('o', false);
        assert!(
            matches!(
                messages[..],
                [Message::FileOps(FileOpsMsg::Conflict {
                    choice: ConflictChoice::Overwrite,
                    for_all: false,
                    ..
                })]
            ),
            "{messages:?}"
        );
        screen.focus(SAFE_ID);
        rested(&mut screen);
        assert_eq!(go(&mut screen, Named::ArrowRight), skip + 1);
        assert_eq!(guards(&mut screen, None), [true], "over for this card");
    }
    cancel(&mut harness, job).await;
}

/// The main window goes from the question to the progress card and to the next question; and it
/// gets the keyboard while a question is open: each time the guard starts again. A question that
/// follows on the same card keeps the pause it had.
#[tokio::test]
async fn the_guard_starts_with_each_opening() {
    let (_root, mut harness) = two_trees().await;
    let job = conflict(&mut harness).await;
    let mut screen = Screen::new(file_ops_layer(&harness)).await;
    rested(&mut screen);
    go(&mut screen, Named::ArrowDown);
    let tree = screen.into_tree();
    let mut screen = Screen::next(scoped(&harness), tree).await;
    assert_eq!(guards(&mut screen, None), [true], "the same card");
    let tree = screen.into_tree();

    let tracked = harness.app.file_ops.jobs.get_mut(job).expect("followed");
    let asked = tracked.snapshot.question.take();
    let mut screen = Screen::next(scoped(&harness), tree).await;
    assert!(guards(&mut screen, None).is_empty(), "the progress card");
    let tree = screen.into_tree();

    let tracked = harness.app.file_ops.jobs.get_mut(job).expect("followed");
    tracked.snapshot.question = asked;
    let mut screen = Screen::next(scoped(&harness), tree).await;
    assert_eq!(guards(&mut screen, None), [false], "the next question");
    rested(&mut screen);
    go(&mut screen, Named::ArrowDown);
    screen.deliver(&Event::Window(window::Event::Focused));
    assert_eq!(guards(&mut screen, None), [false], "the window comes back");
    drop(screen);
    cancel(&mut harness, job).await;
}

/// The next file's question in the open dialog waits for a click again, and the answer to the one
/// before is not taken for it (RC-130-100).
#[tokio::test]
async fn the_next_files_question_takes_no_click_meant_for_the_last() {
    let (_root, mut harness) = two_trees().await;
    let job = conflict(&mut harness).await;
    let mut screen = Screen::new(scoped(&harness)).await;
    let last = waits_in(&mut screen, "Overwrite");
    let tree = screen.into_tree();
    let tracked = harness.app.file_ops.jobs.get_mut(job).expect("followed");
    tracked.snapshot.asked += 1;
    for message in last {
        assert!(harness.app.apply(message).is_empty(), "nothing answered");
    }
    let tracked = harness.app.file_ops.jobs.get(job).expect("followed");
    assert!(tracked.snapshot.question.is_some(), "still asked");
    let mut screen = Screen::next(scoped(&harness), tree).await;
    waits_in(&mut screen, "Overwrite");
    drop(screen);
    cancel(&mut harness, job).await;
}

/// Whether the guards of `screen` are over, for the question's own window
/// (`dialog_windows/job_question_keys_tests.rs`).
pub fn over(screen: &mut Screen<'_>) -> Vec<bool> {
    guards(screen, None)
}
