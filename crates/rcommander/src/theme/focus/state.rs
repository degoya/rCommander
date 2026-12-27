//! A stop's state in the widget tree and the ring it draws (RC-080-16).

use std::hash::{DefaultHasher, Hash, Hasher};

use iced::{
    Border, Color, Rectangle,
    advanced::{renderer, widget::operation::Focusable},
};

use super::{Kind, RING_GAP, RING_RADIUS, RING_WIDTH, Stop};

/// Which control a stop is, across frames: its id when it has one, else its label - another
/// control at the same place takes the ring away.
pub(super) fn identity(by_id: bool, name: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    (by_id, name).hash(&mut hasher);
    hasher.finish()
}

impl<Message, Renderer> Stop<'_, Message, Renderer> {
    /// The stop as the safe answer of its question: the first arrow of a question without the
    /// ring puts it here (`theme::focus::arrows`), never on an answer that loses something.
    #[must_use]
    pub fn safe(mut self) -> Self {
        self.safe = true;
        self
    }
}

/// A stop's state in the widget tree: whether it has the keyboard, and whose it is; its access
/// key, and whether that key was pressed for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub(super) focused: bool,
    pub(super) key: u64,
    pub(super) kind: Kind,
    pub(super) letter: Option<char>,
    pub(super) armed: bool,
    pub(super) safe: bool,
}

impl State {
    pub(super) fn new(key: u64, kind: Kind, letter: Option<char>, safe: bool) -> Self {
        Self {
            focused: false,
            key,
            kind,
            letter,
            armed: false,
            safe,
        }
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn letter(&self) -> Option<char> {
        self.letter
    }

    /// Whether it is the safe answer of its question ([`Stop::safe`]).
    pub fn is_safe(&self) -> bool {
        self.safe
    }

    /// The stop presses itself on the key event that comes next, which the scope delivers.
    pub fn arm(&mut self, on: bool) {
        self.armed = on;
    }
}

impl Focusable for State {
    fn is_focused(&self) -> bool {
        self.focused
    }

    fn focus(&mut self) {
        self.focused = true;
    }

    fn unfocus(&mut self) {
        self.focused = false;
    }
}

/// The ring round `bounds` in `color`.
pub fn ring(bounds: Rectangle, color: Color) -> renderer::Quad {
    renderer::Quad {
        bounds: bounds.expand(RING_GAP),
        border: Border {
            color,
            width: RING_WIDTH,
            radius: RING_RADIUS.into(),
        },
        ..renderer::Quad::default()
    }
}
