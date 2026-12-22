//! The focus ring with several windows open (RC-120-85): iced runs an operation over the widget
//! trees of all windows in no fixed order, so each test runs in both. Two modeless windows beside
//! each other, as the queue, the connection manager, find files or a Lister are; a job's question
//! over its progress window is in `dialog_windows/job_question_keys_tests.rs`.

use iced::{
    Element,
    advanced::widget::{
        Id, Operation,
        operation::{Outcome, black_box},
    },
    widget::{column, text_input},
    window,
};

use super::{FocusIn, Focused, Survey, probe::Screen, window_marker};
use crate::{
    app::Message,
    theme::{
        self, focus,
        layout::{self, Cards},
        mnemonic::Scope,
    },
};

/// The id both windows use, as two Listers' search bars do.
const FIELD: &str = "field";

/// `operation` and what it chains over the windows in the order given, as iced runs it.
pub fn run_over(screens: &mut [&mut Screen<'_>], operation: impl Operation + 'static) {
    let mut next: Option<Box<dyn Operation>> = Some(Box::new(operation));
    while let Some(mut operation) = next.take() {
        for screen in screens.iter_mut() {
            screen.run(operation.as_mut());
        }
        if let Outcome::Chain(chained) = operation.finish() {
            next = Some(chained);
        }
    }
}

/// Tab (`back`: Shift+Tab) with the keyboard in `window`.
pub fn tab_over(screens: &mut [&mut Screen<'_>], back: bool, window: Option<window::Id>) {
    run_over(screens, Survey::new(back, window));
}

/// A window's content: the shared field and a button with an id of its own.
fn content(button: &'static str) -> Element<'static, Message> {
    let stop = focus::Stop::button("Go", "Go", Some(Message::Press)).id(button);
    let body = column![
        text_input("", "").id(FIELD).on_input(|_| Message::Saved),
        Element::from(stop),
    ];
    layout::window_body(body, theme::tokens(false))
}

async fn screen(id: window::Id, button: &'static str) -> Screen<'static> {
    Screen::in_scope(Scope::new(content(button)).window(window_marker(id))).await
}

/// Where the keyboard is in each of the two windows after `run`, in both orders.
async fn both_orders(
    run: impl Fn(&mut [&mut Screen<'_>], window::Id),
    check: impl Fn(Option<usize>, Option<usize>, &str),
) {
    for other_first in [true, false] {
        let (one, two) = (window::Id::unique(), window::Id::unique());
        let mut mine = screen(one, "mine").await;
        let mut other = screen(two, "other").await;
        if other_first {
            run(&mut [&mut other, &mut mine], one);
        } else {
            run(&mut [&mut mine, &mut other], one);
        }
        check(
            mine.at(),
            other.at(),
            &format!("other first: {other_first}"),
        );
    }
}

#[tokio::test]
async fn tab_stays_in_the_window_with_the_keyboard() {
    for (back, steps, at) in [(false, 1, 0), (false, 2, 1), (false, 3, 0), (true, 1, 1)] {
        both_orders(
            |screens, one| {
                for _ in 0..steps {
                    tab_over(screens, back, Some(one));
                }
            },
            |mine, other, order| {
                assert_eq!(mine, Some(at), "{order}, back: {back}, {steps} steps");
                assert_eq!(other, None, "{order}");
            },
        )
        .await;
    }
}

#[tokio::test]
async fn an_id_two_windows_share_gets_the_keyboard_in_one() {
    both_orders(
        |screens, one| run_over(screens, FocusIn::new(Some(one), FIELD)),
        |mine, other, order| {
            assert_eq!((mine, other), (Some(0), None), "{order}");
        },
    )
    .await;
}

/// A dialog that follows its ring hears of its own window's stop, whatever another one's ring is
/// on.
#[tokio::test]
async fn the_stop_asked_for_is_the_windows_own() {
    for other_first in [true, false] {
        let (one, two) = (window::Id::unique(), window::Id::unique());
        let mut mine = screen(one, "mine").await;
        let mut other = screen(two, "other").await;
        mine.focus("mine");
        other.focus("other");
        let mut asked = Focused::new(Some(one));
        {
            let mut blind = black_box::<Option<Id>, ()>(&mut asked);
            if other_first {
                other.run(&mut blind);
                mine.run(&mut blind);
            } else {
                mine.run(&mut blind);
                other.run(&mut blind);
            }
        }
        let Outcome::Some(id) = asked.finish() else {
            panic!("an answer");
        };
        assert_eq!(id, Some(Id::new("mine")), "other first: {other_first}");
    }
}

/// Without a window asked for, every window's cards count, as before the main window is known.
#[test]
fn cards_of_no_window_are_everywhere() {
    assert!(Cards::of(None).here());
    assert!(!Cards::of(Some(Id::new("window"))).here());
}
