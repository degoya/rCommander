//! How far a list is scrolled, for the tests of what stands over one: a menu that opens must
//! leave it where it was (RC-130-107, RC-130-108).

use iced::{
    Element, Point, Rectangle, Vector,
    advanced::widget::{Id, Operation, Tree, operation::Scrollable},
    event::Event,
    mouse::{self, ScrollDelta},
};

use super::probe::Screen;
use crate::app::Message;

#[derive(Default)]
struct Furthest(f32);

impl Operation for Furthest {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        content_bounds: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        // A list of rCubes tells where its rows stand now, one of iced how far they are moved.
        self.0 = self.0.max(translation.y + bounds.y - content_bounds.y);
    }
}

fn furthest(screen: &mut Screen<'_>) -> f32 {
    let mut furthest = Furthest::default();
    screen.run(&mut furthest);
    furthest.0
}

/// `view` with the wheel turned over `at`: its widgets, and how far the list went by the next
/// frame - a list of rCubes goes there with its layout.
pub async fn scrolled<'a>(view: impl Fn() -> Element<'a, Message>, at: Point) -> (Tree, f32) {
    let mut screen = Screen::of(view()).await;
    let wheel = Event::Mouse(mouse::Event::WheelScrolled {
        delta: ScrollDelta::Pixels { x: 0.0, y: -200.0 },
    });
    screen.deliver_at(&wheel, mouse::Cursor::Available(at));
    let (tree, offset) = next(view(), screen.into_tree()).await;
    assert!(offset > 50.0, "the list scrolls: {offset}");
    (tree, offset)
}

/// `view` as the next frame of the window whose widgets `tree` holds: how far its list is
/// scrolled.
pub async fn next(view: Element<'_, Message>, tree: Tree) -> (Tree, f32) {
    let mut screen = Screen::next(view, tree).await;
    let offset = furthest(&mut screen);
    (screen.into_tree(), offset)
}
