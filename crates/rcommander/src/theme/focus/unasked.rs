//! The guard of a question that comes unasked - a job's conflict, its failing file - against the
//! arrows that still belong to the file list (RC-130-90): someone walking the list with Down and
//! Enter while a copy runs must not walk the answers of the question that opens in between. From
//! its opening the question ignores every arrow, a held one's repeats and those with a modifier
//! too, until no arrow came for [`PAUSE`]; each ignored one starts the pause again, so a burst is
//! ignored as a whole and Enter after it finds the ring where the question opened, on its safe
//! answer. No other key waits. After the pause the guard is over for this card, also for the next
//! question it shows without closing.
//!
//! The [`Guard`] is the state of a widget round the card's content ([`Unasked`]), so it starts
//! with the card: another card, or none, drawn at its place drops it, in the main window as in a
//! window taken back for the next question. The window getting the keyboard starts it again: until
//! then the keys went elsewhere. The scope round the window's content asks [`ignored`] before any
//! control sees the key.

use std::{
    any::Any,
    time::{Duration, Instant},
};

use iced::{
    Element, Length, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Id, Operation, Tree, tree},
    },
    event::Event,
    keyboard::{self, Key, key::Named},
    window,
};

use crate::theme::layout::Cards;

/// How long no arrow may come before the question takes one.
pub const PAUSE: Duration = Duration::from_millis(400);

/// Whether a question takes the arrows yet.
#[derive(Debug, Clone, Copy)]
pub struct Guard {
    /// The opening, or the last arrow ignored.
    since: Instant,
    over: bool,
}

impl Guard {
    /// The guard of a question that opens `now`.
    pub fn new(now: Instant) -> Self {
        Self {
            since: now,
            over: false,
        }
    }

    /// An arrow `now`: whether it is ignored.
    pub fn ignores(&mut self, now: Instant) -> bool {
        if now.saturating_duration_since(self.since) >= PAUSE {
            self.over = true;
        }
        self.since = now;
        !self.over
    }

    #[cfg(test)]
    pub fn is_over(&self) -> bool {
        self.over
    }
}

/// Whether `event` presses an arrow, alone or with a modifier, also as a held key's repeat.
fn is_arrow(event: &Event) -> bool {
    matches!(
        event,
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Named(
                Named::ArrowLeft | Named::ArrowRight | Named::ArrowUp | Named::ArrowDown
            ),
            ..
        })
    )
}

/// Whether the question on top ignores `event`, an arrow pressed `now`; `run` runs an operation
/// over the window's content. A question beneath another card starts its guard again: the arrow
/// was not for it.
pub fn ignored(event: &Event, now: Instant, mut run: impl FnMut(&mut dyn Operation)) -> bool {
    if !is_arrow(event) {
        return false;
    }
    let mut count = Ask::new(now, None);
    run(&mut count);
    if !count.found {
        return false;
    }
    let mut ask = Ask::new(now, Some(count.cards.entered));
    run(&mut ask);
    ask.ignored
}

/// The arrow to the guards; without `top`, the number of the top card, it only looks for one.
struct Ask {
    now: Instant,
    top: Option<usize>,
    cards: Cards,
    found: bool,
    ignored: bool,
}

impl Ask {
    fn new(now: Instant, top: Option<usize>) -> Self {
        Self {
            now,
            top,
            cards: Cards::default(),
            found: false,
            ignored: false,
        }
    }
}

impl Operation for Ask {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let (outer, _) = self.cards.enter();
        operate(self);
        self.cards.leave(outer);
    }

    fn container(&mut self, id: Option<&Id>, _bounds: Rectangle) {
        self.cards.container(id);
    }

    fn custom(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Any) {
        let Some(guard) = state.downcast_mut::<Guard>() else {
            return;
        };
        self.found = true;
        if self.top.is_none() {
            return;
        }
        if self.cards.inside == self.top {
            self.ignored |= guard.ignores(self.now);
        } else {
            *guard = Guard::new(self.now);
        }
    }
}

/// The content of a question that comes unasked, with its [`Guard`]
/// (`theme::focus::arrows::group_unasked`).
pub struct Unasked<'a, Message> {
    content: Element<'a, Message>,
}

impl<'a, Message> Unasked<'a, Message> {
    pub fn new(content: impl Into<Element<'a, Message>>) -> Self {
        Self {
            content: content.into(),
        }
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Unasked<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Guard>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Guard::new(Instant::now()))
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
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
        let guard = tree.state.downcast_mut::<Guard>();
        operation.custom(None, layout.bounds(), guard as &mut dyn Any);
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
        if matches!(event, Event::Window(window::Event::Focused)) {
            *tree.state.downcast_mut::<Guard>() = Guard::new(Instant::now());
        }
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

impl<'a, Message: 'a> From<Unasked<'a, Message>> for Element<'a, Message> {
    fn from(unasked: Unasked<'a, Message>) -> Self {
        Element::new(unasked)
    }
}

#[cfg(test)]
#[path = "unasked_tests.rs"]
mod tests;
