//! Tab and Shift+Tab through the focus ring of the dialog on top (RC-080-16): its text fields and
//! the stops of `theme::focus` - buttons, checkboxes, pick lists, option groups, lists - in
//! reading order, round the end, as in a native Windows dialog. iced moves the keyboard between
//! them only when told to. A dialog marks its card with `theme::DIALOG_ID`; the walk goes round
//! the stops of the card marked last in the window's tree - the top layer, or a question inside
//! a dialog - so it never reaches the panels or a dialog beneath. iced runs an operation over every
//! window in no fixed order: each window's content is marked ([`window_marker`]), and the walk
//! stays in the window that has the keyboard (`DialogWindows::keyboard`, RC-120-85). A text field keeps iced's own
//! focus; a stop draws the ring. A dialog that drives its own keys by where the keyboard is (the
//! connection manager) asks after a walk which stop has it ([`focused`]). The host-key and
//! certificate questions keep their own walk over their buttons; multi-rename keeps its own Tab.

use iced::{
    Rectangle, Task,
    advanced::widget::{
        Id, Operation, operate,
        operation::{Focusable, Outcome},
    },
    window,
};
use rc_engine::Chord;

use super::{Effect, Message};
use crate::theme::layout::Cards;

/// Tab (`Some(false)`) or Shift+Tab (`Some(true)`); `None` for any other key.
pub fn tab(chord: &Chord) -> Option<bool> {
    (chord.key == "Tab" && !chord.ctrl && !chord.alt).then_some(chord.shift)
}

/// Whether `chord` is a key a stop of the focus ring takes - Enter, Space, an arrow, which also
/// goes from button to button (`theme::focus::arrows`). Captured
/// (`Message::KeyCaptured`), a stop or a field used it: the dialog must not act on it again.
pub fn taken(chord: &Chord) -> bool {
    matches!(
        chord.key.as_str(),
        "Enter" | "Space" | "ArrowUp" | "ArrowDown" | "ArrowLeft" | "ArrowRight"
    )
}

/// Tab or Shift+Tab as the effect that walks the focus ring; `None` for any other key.
pub fn walk_key(chord: &Chord) -> Option<Vec<Effect>> {
    tab(chord).map(|back| vec![Effect::WalkFields { back, then: None }])
}

/// What a key asks of a window that drives its own keys by the stop of its ring that has the
/// keyboard - the associations', the own commands', the workspaces' and the symbol picker
/// (RC-120-31); `M` is the window's message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyAction<M> {
    Nothing,
    /// Tab (`false`) or Shift+Tab (`true`): the next stop of the ring.
    Walk(bool),
    /// An access key moved the ring: which stop has the keyboard now.
    Follow,
    Run(M),
}

impl<M> KeyAction<M> {
    /// The window's key `message` through its `key` - the chord and whether a field or a stop of
    /// the ring captured it -, a click inside it (`Message::Press`) nothing; `None` for any other
    /// message, which is not the window's.
    pub fn of(message: &Message, key: impl FnOnce(&Chord, bool) -> Self) -> Option<Self> {
        match message {
            Message::Key(chord) => Some(key(chord, false)),
            Message::KeyCaptured(chord) => Some(key(chord, true)),
            Message::Press => Some(Self::Nothing),
            _ => None,
        }
    }

    /// The keys each such window reads first: a captured key is an access key that moved the
    /// ring (Alt without Ctrl) or nothing; Tab and Shift+Tab walk the ring. `None`: the window's
    /// own keys decide.
    pub fn ring(chord: &Chord, captured: bool) -> Option<Self> {
        if captured {
            return Some(if chord.alt && !chord.ctrl {
                Self::Follow
            } else {
                Self::Nothing
            });
        }
        tab(chord).map(Self::Walk)
    }

    /// What the action does: a walk of the ring, after which `moved` says where the keys went -
    /// as it does after an access key -, or `run` with the window's message.
    pub fn effects(
        self,
        moved: fn(Option<Id>) -> Message,
        run: impl FnOnce(M) -> Vec<Effect>,
    ) -> Vec<Effect> {
        match self {
            Self::Nothing => Vec::new(),
            Self::Walk(back) => vec![Effect::WalkFields {
                back,
                then: Some(moved),
            }],
            Self::Follow => vec![Effect::FollowRing(moved)],
            Self::Run(message) => run(message),
        }
    }
}

/// The id that marks the content of window `id` in its widget tree.
pub fn window_marker(id: window::Id) -> Id {
    Id::from(format!("rcommander.window.{id}"))
}

/// The task behind [`Effect::WalkFields`], in `window`; `None`, before the main window is known:
/// in any.
pub fn walk(back: bool, window: Option<window::Id>) -> Task<Message> {
    operate(Survey::new(back, window)).discard()
}

/// The id of the stop or field of `window`'s top card that has the keyboard; `None` for one
/// without an id or when none has it. The task behind [`Effect::FollowRing`].
pub fn focused(window: Option<window::Id>) -> Task<Option<Id>> {
    operate(Focused::new(window))
}

/// The keyboard to the stop or field `id` of `window`, away from every other one: for an id that
/// several windows may show at once. The task behind [`Effect::FocusHere`].
pub fn focus_in(window: Option<window::Id>, id: &'static str) -> Task<Message> {
    operate(FocusIn::new(window, id)).discard()
}

/// The field after (`back`: before) `focused` among `total`, round the end; the first (last)
/// when none has the keyboard.
pub fn next(total: usize, focused: Option<usize>, back: bool) -> Option<usize> {
    if total == 0 {
        return None;
    }
    Some(match (focused, back) {
        (Some(at), false) => (at + 1) % total,
        (Some(at), true) => (at + total - 1) % total,
        (None, false) => 0,
        (None, true) => total - 1,
    })
}

/// The first pass: how many text fields each marked card has and which one has the keyboard.
struct Survey {
    back: bool,
    cards: Cards,
    window: Option<window::Id>,
    /// The fields of card `n` at `n - 1`.
    fields: Vec<usize>,
    /// The field with the keyboard: its card and its place in it.
    focused: Option<(usize, usize)>,
}

impl Survey {
    pub(super) fn new(back: bool, window: Option<window::Id>) -> Self {
        Self {
            back,
            cards: Cards::of(window.map(window_marker)),
            window,
            fields: Vec::new(),
            focused: None,
        }
    }
}

impl Operation for Survey {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let (outer, card) = self.cards.enter();
        if card {
            self.fields.push(0);
        }
        operate(self);
        self.cards.leave(outer);
    }

    fn container(&mut self, id: Option<&Id>, _bounds: Rectangle) {
        self.cards.container(id);
    }

    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        let Some(card) = self.cards.inside else {
            return;
        };
        let Some(count) = self.fields.get_mut(card - 1) else {
            return;
        };
        if state.is_focused() {
            self.focused = Some((card, *count));
        }
        *count += 1;
    }

    fn finish(&self) -> Outcome<()> {
        let card = self.fields.len();
        let Some(&total) = self.fields.last() else {
            return Outcome::None;
        };
        let focused = self
            .focused
            .filter(|(at, _)| *at == card)
            .map(|(_, field)| field);
        match next(total, focused, self.back) {
            Some(to) => Outcome::Chain(Box::new(Move {
                cards: Cards::of(self.window.map(window_marker)),
                card,
                to,
                seen: 0,
            })),
            None => Outcome::None,
        }
    }
}

/// The second pass: the keyboard to field `to` of card `card`, away from every other field.
struct Move {
    cards: Cards,
    card: usize,
    to: usize,
    seen: usize,
}

impl Operation for Move {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let (outer, _) = self.cards.enter();
        operate(self);
        self.cards.leave(outer);
    }

    fn container(&mut self, id: Option<&Id>, _bounds: Rectangle) {
        self.cards.container(id);
    }

    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        if self.cards.inside == Some(self.card) {
            if self.seen == self.to {
                state.focus();
            } else {
                state.unfocus();
            }
            self.seen += 1;
        } else if state.is_focused() {
            state.unfocus();
        }
    }
}

/// The search behind [`focused`]: the focused stop of each card, kept for the last card.
struct Focused {
    cards: Cards,
    /// The card of the stop with the keyboard, and its id.
    found: Option<(usize, Option<Id>)>,
}

impl Focused {
    fn new(window: Option<window::Id>) -> Self {
        Self {
            cards: Cards::of(window.map(window_marker)),
            found: None,
        }
    }
}

impl Operation<Option<Id>> for Focused {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Option<Id>>)) {
        let (outer, _) = self.cards.enter();
        operate(self);
        self.cards.leave(outer);
    }

    fn container(&mut self, id: Option<&Id>, _bounds: Rectangle) {
        self.cards.container(id);
    }

    fn focusable(&mut self, id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        if let Some(card) = self.cards.inside
            && state.is_focused()
        {
            self.found = Some((card, id.cloned()));
        }
    }

    fn finish(&self) -> Outcome<Option<Id>> {
        let top = self.cards.entered;
        Outcome::Some(
            self.found
                .clone()
                .filter(|(card, _)| *card == top)
                .and_then(|(_, id)| id),
        )
    }
}

/// The operation behind [`focus_in`].
struct FocusIn {
    cards: Cards,
    id: Id,
}

impl FocusIn {
    fn new(window: Option<window::Id>, id: &'static str) -> Self {
        Self {
            cards: Cards::of(window.map(window_marker)),
            id: Id::new(id),
        }
    }
}

impl Operation for FocusIn {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let (outer, _) = self.cards.enter();
        operate(self);
        self.cards.leave(outer);
    }

    fn container(&mut self, id: Option<&Id>, _bounds: Rectangle) {
        self.cards.container(id);
    }

    fn focusable(&mut self, id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        if self.cards.here() && id == Some(&self.id) {
            state.focus();
        } else {
            state.unfocus();
        }
    }
}

#[cfg(test)]
#[path = "field_walk_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "focus_probe.rs"]
pub(super) mod probe;

#[cfg(test)]
#[path = "mark_probe.rs"]
mod mark_probe;
#[cfg(test)]
#[path = "scroll_probe.rs"]
pub(super) mod scroll_probe;

#[cfg(test)]
#[path = "settle_probe.rs"]
pub(super) mod settle_probe;

#[cfg(test)]
#[path = "settle_hotlist_tests.rs"]
mod settle_hotlist_tests;

#[cfg(test)]
#[path = "focus_ring_beside_tests.rs"]
pub(super) mod ring_beside_tests;

#[cfg(test)]
#[path = "focus_ring_tests.rs"]
mod ring_tests;

#[cfg(test)]
#[path = "focus_ring_file_ops_tests.rs"]
mod ring_file_ops_tests;

#[cfg(test)]
#[path = "focus_ring_tools_tests.rs"]
mod ring_tools_tests;

#[cfg(test)]
#[path = "focus_ring_questions_tests.rs"]
mod ring_questions_tests;

#[cfg(test)]
#[path = "focus_ring_settings_tests.rs"]
pub(super) mod ring_settings_tests;

#[cfg(test)]
#[path = "focus_ring_windows_tests.rs"]
mod ring_windows_tests;

#[cfg(test)]
#[path = "focus_ring_question_windows_tests.rs"]
mod ring_question_windows_tests;

#[cfg(test)]
#[path = "focus_ring_exchange_tests.rs"]
mod ring_exchange_tests;

#[cfg(test)]
#[path = "focus_ring_mnemonics_tests.rs"]
mod ring_mnemonics_tests;

#[cfg(test)]
#[path = "focus_ring_access_tests.rs"]
mod ring_access_tests;

#[cfg(test)]
#[path = "focus_ring_arrows_tests.rs"]
mod ring_arrows_tests;

#[cfg(test)]
#[path = "focus_ring_unasked_tests.rs"]
pub(super) mod ring_unasked_tests;

#[cfg(test)]
#[path = "focus_ring_filters_tests.rs"]
mod ring_filters_tests;
