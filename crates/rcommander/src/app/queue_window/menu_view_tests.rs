//! The list under its context menu, with the widgets' states kept from frame to frame as the
//! window keeps them.

use iced::{
    Event, Point,
    mouse::{self, Button, Cursor},
};
use rc_engine::JobState;

use super::super::{QueueMsg, QueueWindow, menu::open, selection::tests::entry};
use crate::{
    app::{
        Message,
        field_walk::{probe::Screen, scroll_probe},
        harness::Harness,
    },
    theme,
};

/// The list stays where it was scrolled to when its menu opens and when it closes (RC-130-107).
#[tokio::test]
async fn the_menu_leaves_the_list_where_it_was_scrolled_to() {
    let (_root, mut harness) = Harness::temp().await;
    let mut window = QueueWindow::default();
    let jobs = (1..=200).map(|id| entry(id, JobState::Completed, None));
    window.set_entries(jobs.collect(), &[]);
    let menu = open(&window);
    harness.app.queue_window = Some(window);
    let tokens = theme::tokens(false);

    let view = || harness.app.queue_window_view(tokens);
    let (mut tree, scrolled) = scroll_probe::scrolled(view, Point::new(600.0, 400.0)).await;
    for menu in [Some(menu), None] {
        let shown = menu.is_some();
        harness.app.queue_window.as_mut().expect("open").menu = menu;
        let view = harness.app.queue_window_view(tokens);
        let offset;
        (tree, offset) = scroll_probe::next(view, tree).await;
        assert_eq!(offset, scrolled, "menu shown: {shown}");
    }
}

/// A press on a row tells the job under the pointer, the right button opens the menu for it
/// (RC-130-109).
#[tokio::test]
async fn a_press_on_a_row_is_about_its_job() {
    let (_root, mut harness) = Harness::temp().await;
    let mut window = QueueWindow::default();
    let jobs = (1..=200).map(|id| entry(id, JobState::Completed, None));
    window.set_entries(jobs.collect(), &[]);
    harness.app.queue_window = Some(window);
    let view = harness.app.queue_window_view(theme::tokens(false));
    let mut screen = Screen::new(view).await;
    let at = Cursor::Available(Point::new(600.0, 400.0));
    let mut press = |button| {
        let down = Event::Mouse(mouse::Event::ButtonPressed(button));
        screen.deliver_at(&down, at).0
    };
    let left = press(Button::Left);
    let [
        Message::Queue(QueueMsg::Click {
            job: clicked,
            ctrl: false,
            shift: false,
        }),
    ] = &left[..]
    else {
        panic!("one click: {left:?}");
    };
    let right = press(Button::Right);
    // A job that is not chosen is chosen first.
    assert!(
        matches!(
            &right[..],
            [
                Message::Queue(QueueMsg::Click { job, .. }),
                Message::Queue(QueueMsg::RowMenu(on)),
            ] if job == clicked && on == clicked
        ),
        "{right:?}"
    );
}
