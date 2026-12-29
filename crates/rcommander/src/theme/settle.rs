//! The guard of a question against the second click of a double click (RC-130-100): from the
//! moment a question is on screen it takes no press of the mouse and no touch until [`PAUSE`] has
//! passed, so a click meant for what stood there before answers nothing. Keys are not held back:
//! Escape and the safe answer work at once.
//!
//! [`question`] wraps the content of a question and names it: another name - the next file's
//! question, the next step in the same dialog - starts the guard again, also where the dialog
//! stays open and its buttons keep their places. The time counts from the first frame drawn, not
//! from the moment the question was made: a window of its own opens later.
//!
//! A button acts when the mouse is let go, and keeps in its state that it was pressed. So a
//! release counts only when its press was taken for this very question; any other still reaches
//! the content, without a place, and the button forgets the press.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    time::{Duration, Instant},
};

use iced::{
    Element, Length, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Operation, Tree, tree},
    },
    event::Event,
    touch, window,
};

/// How long a question is on screen before a click or a touch answers it.
pub const PAUSE: Duration = Duration::from_millis(400);

/// `content` as the question `name`d: no click and no touch reaches it right after it appeared
/// or after its name changed. The name holds what tells this question from the one before it: its
/// kind, its number, its step.
pub fn question<'a, Message: 'a>(
    name: impl Hash,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    Element::new(Settle {
        name: hasher.finish(),
        content: content.into(),
    })
}

/// What becomes of a pointer's event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pointer {
    /// It goes on as it came.
    Through,
    /// A press on a question nobody can have read: gone.
    Dropped,
    /// A release whose press this question did not take: it lands nowhere.
    Nowhere,
}

/// Whether the question shown takes a press yet.
#[derive(Debug, Clone, Copy)]
struct Guard {
    name: u64,
    /// Its first frame.
    since: Option<Instant>,
    /// A press this question took, not let go yet.
    pressed: bool,
}

impl Guard {
    fn new(name: u64) -> Self {
        Self {
            name,
            since: None,
            pressed: false,
        }
    }

    /// The question drawn now is `name`: another one starts anew.
    fn shows(&mut self, name: u64) {
        if self.name != name {
            *self = Self::new(name);
        }
    }

    fn drawn(&mut self, now: Instant) {
        self.since.get_or_insert(now);
    }

    /// A press `now`, `over` the question or beside it.
    fn press(&mut self, over: bool, now: Instant) -> Pointer {
        let settled = self
            .since
            .is_some_and(|since| now.saturating_duration_since(since) >= PAUSE);
        if over && !settled {
            return Pointer::Dropped;
        }
        self.pressed = true;
        Pointer::Through
    }

    fn release(&mut self) -> Pointer {
        if std::mem::take(&mut self.pressed) {
            Pointer::Through
        } else {
            Pointer::Nowhere
        }
    }

    /// What becomes of `event`, which came `now`, `over` the question or beside it.
    fn takes(&mut self, event: &Event, over: bool, now: Instant) -> Pointer {
        match event {
            Event::Window(window::Event::RedrawRequested(_)) => self.drawn(now),
            Event::Mouse(mouse::Event::ButtonPressed(_))
            | Event::Touch(touch::Event::FingerPressed { .. }) => return self.press(over, now),
            Event::Mouse(mouse::Event::ButtonReleased(_))
            | Event::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. }) => {
                return self.release();
            }
            _ => {}
        }
        Pointer::Through
    }
}

/// The content of a question with its [`Guard`].
struct Settle<'a, Message> {
    name: u64,
    content: Element<'a, Message>,
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Settle<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Guard>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Guard::new(self.name))
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.state.downcast_mut::<Guard>().shows(self.name);
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        #[cfg(test)]
        operation.custom(None, layout.bounds(), tree.state.downcast_mut::<Guard>());
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let guard = tree.state.downcast_mut::<Guard>();
        let over = cursor.is_over(layout.bounds());
        let cursor = match guard.takes(event, over, Instant::now()) {
            Pointer::Through => cursor,
            Pointer::Dropped => {
                shell.capture_event();
                return;
            }
            Pointer::Nowhere => mouse::Cursor::Unavailable,
        };
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

/// For the tests that click: the questions on screen have been there for longer than [`PAUSE`].
#[cfg(test)]
#[derive(Default)]
pub struct Settled {
    /// How many questions there are.
    pub questions: usize,
}

/// Whether `state`, offered to an operation, is a question's.
#[cfg(test)]
pub fn is_question(state: &mut dyn std::any::Any) -> bool {
    state.is::<Guard>()
}

#[cfg(test)]
impl Operation for Settled {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn custom(
        &mut self,
        _id: Option<&iced::advanced::widget::Id>,
        _bounds: Rectangle,
        state: &mut dyn std::any::Any,
    ) {
        if let Some(guard) = state.downcast_mut::<Guard>() {
            guard.since = Instant::now().checked_sub(PAUSE);
            self.questions += 1;
        }
    }
}

#[cfg(test)]
#[path = "settle_tests.rs"]
mod tests;
