//! The guard against the second click of a double click (RC-130-100).

use std::time::{Duration, Instant};

use iced::{
    Event, Point,
    mouse::{self, Button},
    touch::{self, Finger},
    window,
};

use super::{Guard, PAUSE, Pointer};

fn frame(at: Instant) -> Event {
    Event::Window(window::Event::RedrawRequested(at))
}

fn mouse_press() -> Event {
    Event::Mouse(mouse::Event::ButtonPressed(Button::Left))
}

fn mouse_release() -> Event {
    Event::Mouse(mouse::Event::ButtonReleased(Button::Left))
}

fn finger_press() -> Event {
    Event::Touch(touch::Event::FingerPressed {
        id: Finger(1),
        position: Point::ORIGIN,
    })
}

fn finger_lift() -> Event {
    Event::Touch(touch::Event::FingerLifted {
        id: Finger(1),
        position: Point::ORIGIN,
    })
}

/// A question drawn at `start`.
fn drawn(start: Instant) -> Guard {
    let mut guard = Guard::new(1);
    assert_eq!(guard.takes(&frame(start), false, start), Pointer::Through);
    guard
}

#[test]
fn a_question_takes_no_click_and_no_touch_right_after_it_appeared() {
    let start = Instant::now();
    let early = start + PAUSE - Duration::from_millis(1);
    for (press, release) in [
        (mouse_press(), mouse_release()),
        (finger_press(), finger_lift()),
    ] {
        let mut guard = drawn(start);
        assert_eq!(guard.takes(&press, true, early), Pointer::Dropped);
        // Let go after the pause: the press was not this question's.
        let later = start + PAUSE;
        assert_eq!(guard.takes(&release, true, later), Pointer::Nowhere);
        assert_eq!(guard.takes(&press, true, later), Pointer::Through);
        assert_eq!(guard.takes(&release, true, later), Pointer::Through);
    }
}

/// Before the first frame nobody has seen the question, however long ago it was made.
#[test]
fn the_pause_counts_from_the_first_frame() {
    let start = Instant::now();
    let late = start + 10 * PAUSE;
    let mut guard = Guard::new(1);
    assert_eq!(guard.takes(&mouse_press(), true, late), Pointer::Dropped);
    guard.takes(&frame(late), false, late);
    assert_eq!(guard.takes(&mouse_press(), true, late), Pointer::Dropped);
    // Later frames do not put it off.
    guard.takes(&frame(late + PAUSE / 2), false, late + PAUSE / 2);
    let settled = late + PAUSE;
    assert_eq!(guard.takes(&mouse_press(), true, settled), Pointer::Through);
}

#[test]
fn the_next_question_in_the_same_dialog_starts_the_pause_again() {
    let start = Instant::now();
    let mut guard = drawn(start);
    let settled = start + PAUSE;
    // The same question drawn again is not a new one.
    guard.shows(1);
    assert_eq!(guard.takes(&mouse_press(), true, settled), Pointer::Through);
    // The question changed under the pressed button: letting go answers nothing.
    guard.shows(2);
    assert_eq!(
        guard.takes(&mouse_release(), true, settled),
        Pointer::Nowhere
    );
    guard.takes(&frame(settled), false, settled);
    assert_eq!(guard.takes(&mouse_press(), true, settled), Pointer::Dropped);
    let next = settled + PAUSE;
    assert_eq!(guard.takes(&mouse_press(), true, next), Pointer::Through);
}

/// A click beside the question is none of its business.
#[test]
fn a_press_beside_the_question_goes_on() {
    let start = Instant::now();
    let mut guard = drawn(start);
    assert_eq!(guard.takes(&mouse_press(), false, start), Pointer::Through);
}
