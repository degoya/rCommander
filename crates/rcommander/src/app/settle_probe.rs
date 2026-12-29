//! For the tests of every question (RC-130-100): the second click of a double click, and a second
//! touch, answer nothing as the question appears; once it has stood a moment they do. The times
//! are `theme/settle_tests.rs`'s; here a question was either never drawn yet or stands long enough,
//! so no test waits for the clock.

use std::any::Any;

use iced::{
    Element, Event, Point, Rectangle, Vector,
    advanced::widget::{
        Id, Operation,
        operation::scrollable::{AbsoluteOffset, Scrollable},
    },
    mouse,
    touch::{self, Finger},
};

use super::probe::Screen;
use crate::{
    app::{Message, connections, harness::Harness, popup},
    theme::{
        self,
        settle::{self, Settled},
    },
};

/// A place of the content, and which scrolled page of the screen holds it, counted as an operation
/// meets them.
#[derive(Debug, Clone, Copy)]
struct Place {
    at: Point,
    page: Option<usize>,
}

/// The middles of the texts that read `label`.
#[derive(Default)]
struct Places<'l> {
    label: &'l str,
    found: Vec<Place>,
    pages: usize,
    /// The page whose content comes next, and the one the operation is in.
    entering: Option<usize>,
    inside: Option<usize>,
}

impl Operation for Places<'_> {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let outside = self.inside;
        self.inside = self.entering.take().or(outside);
        operate(self);
        self.inside = outside;
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        _bounds: Rectangle,
        _content: Rectangle,
        _translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.entering = Some(self.pages);
        self.pages += 1;
    }

    fn text(&mut self, _id: Option<&Id>, bounds: Rectangle, text: &str) {
        if text == self.label {
            self.found.push(Place {
                at: bounds.center(),
                page: self.inside,
            });
        }
    }
}

/// The questions on `screen` have stood long enough for a click; how many there are.
pub fn settled(screen: &mut Screen<'_>) -> usize {
    let mut settled = Settled::default();
    screen.run(&mut settled);
    settled.questions
}

/// Scrolls the page of `place` to it; run again, says how far it is scrolled.
struct Reveal {
    place: Place,
    pages: usize,
    translation: Vector,
}

impl Operation for Reveal {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        _content: Rectangle,
        translation: Vector,
        state: &mut dyn Scrollable,
    ) {
        if self.place.page == Some(self.pages) {
            self.translation = translation;
            state.scroll_to(AbsoluteOffset {
                x: None,
                y: Some((self.place.at.y - bounds.center_y()).max(0.0)),
            });
        }
        self.pages += 1;
    }
}

/// Where `place` is on the window once its page is scrolled to it.
fn revealed(screen: &mut Screen<'_>, place: Place) -> Point {
    let mut reveal = Reveal {
        place,
        pages: 0,
        translation: Vector::ZERO,
    };
    screen.run(&mut reveal);
    reveal.pages = 0;
    screen.run(&mut reveal);
    place.at - reveal.translation
}

/// The place of the first question, left as it is.
#[derive(Default)]
struct Find(Option<Rectangle>);

impl Operation for Find {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn custom(&mut self, _id: Option<&Id>, bounds: Rectangle, state: &mut dyn Any) {
        if settle::is_question(state) {
            self.0.get_or_insert(bounds);
        }
    }
}

fn click(screen: &mut Screen<'_>, at: Point) -> Vec<Message> {
    let cursor = mouse::Cursor::Available(at);
    let button = mouse::Button::Left;
    [
        mouse::Event::ButtonPressed(button),
        mouse::Event::ButtonReleased(button),
    ]
    .into_iter()
    .flat_map(|event| screen.deliver_at(&Event::Mouse(event), cursor).0)
    .collect()
}

fn touch(screen: &mut Screen<'_>, at: Point) -> Vec<Message> {
    let cursor = mouse::Cursor::Available(at);
    let (id, position) = (Finger(1), at);
    [
        touch::Event::FingerPressed { id, position },
        touch::Event::FingerLifted { id, position },
    ]
    .into_iter()
    .flat_map(|event| screen.deliver_at(&Event::Touch(event), cursor).0)
    .collect()
}

/// The question in `element` takes neither a click nor a touch on its button `answer` as it
/// appears, and both later; what the button sends.
pub async fn waits(element: Element<'_, Message>, answer: &str) -> Vec<Message> {
    waits_in(&mut Screen::new(element).await, answer)
}

/// [`waits`] in the connection manager.
pub async fn manager_waits(harness: &Harness, answer: &str) -> Vec<Message> {
    let manager = harness.app.connections.as_ref().expect("the manager");
    waits(connections::layer(manager, theme::tokens(false)), answer).await
}

/// [`waits`] on a screen drawn already.
pub fn waits_in(screen: &mut Screen<'_>, answer: &str) -> Vec<Message> {
    let mut places = Places {
        label: answer,
        ..Places::default()
    };
    screen.run(&mut places);
    assert!(!places.found.is_empty(), "no text {answer}");
    waits_at(screen, &places.found, answer)
}

/// [`waits`] for the row `row` of a menu that asks; its texts are shortened and name no place.
pub async fn waits_row(element: Element<'_, Message>, row: f32) -> Vec<Message> {
    let screen = &mut Screen::new(element).await;
    let mut find = Find::default();
    screen.run(&mut find);
    let card = find.0.expect("a menu that asks");
    let at = Point::new(
        card.x + 40.0,
        card.y + popup::PADDING + theme::ROW_HEIGHT * (row + 0.5),
    );
    waits_at(screen, &[Place { at, page: None }], "the row")
}

/// [`waits_in`] for an `answer` that is drawn at one of `places`.
fn waits_at(screen: &mut Screen<'_>, places: &[Place], answer: &str) -> Vec<Message> {
    // Buttons beside the question may read the same: they answer nothing and need not wait.
    let mut early = Vec::new();
    for place in places {
        let at = revealed(screen, *place);
        early.push([click(screen, at), touch(screen, at)].concat());
    }
    assert!(settled(screen) > 0, "{answer}: no question that waits");
    let waited = places.iter().zip(&early).find_map(|(place, early)| {
        let at = revealed(screen, *place);
        let sent = click(screen, at);
        (early.is_empty() && !sent.is_empty()).then_some((at, sent))
    });
    let (at, sent) = waited
        .unwrap_or_else(|| panic!("{answer} at {places:?}: at once {early:?}, later nothing new"));
    assert!(
        !touch(screen, at).is_empty(),
        "{answer}: a touch answers too"
    );
    sent
}
