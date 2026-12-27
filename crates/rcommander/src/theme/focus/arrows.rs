//! The arrow keys between the buttons of a dialog (RC-130-90): while a button of a marked group has
//! the focus ring, Left and Right move the ring to the button before and after it in reading
//! order, round the end, and Up and Down to the nearest button of the row above and below. A group
//! is a dialog's row of buttons (`theme::layout::button_row`) or a whole question whose answers
//! stand in several rows ([`group`]). The arrows only move the ring; Enter and Space press.
//!
//! - A text field, a pick list, an option group, a list and a checkbox keep their arrows: only a
//!   focused button gives them away. Where there is no button to go to - Up and Down in a single
//!   row - the key goes on to the dialog, whose list may use it.
//! - Nothing has the ring: the first arrow puts it on the question's safe answer
//!   (`Stop::safe`), so a key pressed blindly never comes to rest on "Overwrite". A dialog without
//!   such an answer gets the key.
//! - The repeats of a held arrow move nothing. A question that comes unasked ([`group_unasked`])
//!   ignores the arrows altogether until they have paused.
//!
//! The scope round each window's content (`theme::mnemonic::Scope`) asks [`Find`] before any
//! control sees the key and moves the ring as it does for an access key.

use std::any::Any;

use iced::{
    Element, Rectangle,
    advanced::widget::{Id, Operation, operation::Focusable},
    event::Event,
    keyboard::{self, Key, key::Named},
    widget::container,
};

use super::{Kind, State, unasked::Unasked};
use crate::theme::layout::Cards;

/// The id that marks a group of buttons.
const GROUP_ID: &str = "rcommander.dialog.buttons";
/// How far rows may overlap, by rounding, and still be two rows.
const SLACK: f32 = 0.5;

/// `content` as one group: the arrows walk all its buttons, those of a row of buttons inside it
/// too.
pub fn group<'a, Message: 'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).id(GROUP_ID).into()
}

/// [`group`] for a question that comes unasked, such as a job's: it ignores the arrows that still
/// belong to the file list as it opens (`theme::focus::unasked`).
pub fn group_unasked<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Unasked::new(group(content)).into()
}

/// An arrow key without a modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrow {
    Left,
    Right,
    Up,
    Down,
}

/// The arrow `event` presses; `None` for any other key, one with a modifier, and the repeats of a
/// held one.
pub fn pressed(event: &Event) -> Option<Arrow> {
    let Event::Keyboard(keyboard::Event::KeyPressed {
        key: Key::Named(key),
        modifiers,
        repeat: false,
        ..
    }) = event
    else {
        return None;
    };
    if !modifiers.is_empty() {
        return None;
    }
    match key {
        Named::ArrowLeft => Some(Arrow::Left),
        Named::ArrowRight => Some(Arrow::Right),
        Named::ArrowUp => Some(Arrow::Up),
        Named::ArrowDown => Some(Arrow::Down),
        _ => None,
    }
}

/// The button `arrow` goes to from the one at `from` among `places`, in reading order; `None`
/// where there is none.
pub fn next(places: &[Rectangle], from: usize, arrow: Arrow) -> Option<usize> {
    let count = places.len();
    let own = places.get(from)?;
    if count < 2 {
        return None;
    }
    let below = match arrow {
        Arrow::Right => return Some((from + 1) % count),
        Arrow::Left => return Some((from + count - 1) % count),
        Arrow::Down => true,
        Arrow::Up => false,
    };
    // The space between the two rows; negative for a button beside this one or the other way.
    let gap = |place: &Rectangle| {
        if below {
            place.y - (own.y + own.height)
        } else {
            own.y - (place.y + place.height)
        }
    };
    let nearest = places
        .iter()
        .map(gap)
        .filter(|gap| *gap >= -SLACK)
        .min_by(f32::total_cmp)?;
    let row = -SLACK..nearest + own.height / 2.0;
    let aside = |place: &Rectangle| (place.center_x() - own.center_x()).abs();
    places
        .iter()
        .enumerate()
        .filter(|&(_, place)| row.contains(&gap(place)))
        .min_by(|&(_, one), &(_, other)| aside(one).total_cmp(&aside(other)))
        .map(|(at, _)| at)
}

/// A button of a group: its group, its place among the card's focusables and in the window.
#[derive(Debug)]
struct Button {
    group: usize,
    at: usize,
    bounds: Rectangle,
}

/// What one card holds for an arrow.
#[derive(Debug, Default)]
struct Seen {
    count: usize,
    /// Its focusable with the keyboard, a text field too.
    focused: Option<usize>,
    safe: Option<usize>,
    buttons: Vec<Button>,
}

/// The search for the stop an arrow moves the ring to, in the top dialog card.
pub struct Find {
    arrow: Arrow,
    cards: Cards,
    /// Card `n` at `n - 1`.
    seen: Vec<Seen>,
    /// The groups entered so far, and the one the traversal is in: the outer one of two.
    groups: usize,
    group: Option<usize>,
    /// The container just reported is a group; its children come next.
    entering: bool,
}

impl Find {
    pub fn new(arrow: Arrow) -> Self {
        Self {
            arrow,
            cards: Cards::default(),
            seen: Vec::new(),
            groups: 0,
            group: None,
            entering: false,
        }
    }

    fn here(&mut self) -> Option<&mut Seen> {
        let card = self.cards.inside?;
        self.seen.get_mut(card - 1)
    }

    /// The number of the top card and the place of the stop among its focusables.
    pub fn target(&self) -> Option<(usize, usize)> {
        let seen = self.seen.last()?;
        let to = match seen.focused {
            None => seen.safe?,
            Some(focused) => {
                let group = seen.buttons.iter().find(|one| one.at == focused)?.group;
                let (stops, places): (Vec<usize>, Vec<Rectangle>) = seen
                    .buttons
                    .iter()
                    .filter(|one| one.group == group)
                    .map(|one| (one.at, one.bounds))
                    .unzip();
                let from = stops.iter().position(|at| *at == focused)?;
                stops[next(&places, from, self.arrow)?]
            }
        };
        Some((self.seen.len(), to))
    }
}

impl Operation for Find {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let (outer, card) = self.cards.enter();
        let group = self.group;
        if card {
            self.seen.push(Seen::default());
            self.group = None;
        }
        if std::mem::take(&mut self.entering) && self.group.is_none() {
            self.groups += 1;
            self.group = Some(self.groups);
        }
        operate(self);
        self.group = group;
        self.cards.leave(outer);
    }

    fn container(&mut self, id: Option<&Id>, _bounds: Rectangle) {
        self.cards.container(id);
        self.entering = id == Some(&Id::new(GROUP_ID));
    }

    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        let Some(seen) = self.here() else {
            return;
        };
        if state.is_focused() {
            seen.focused = Some(seen.count);
        }
        seen.count += 1;
    }

    fn custom(&mut self, _id: Option<&Id>, bounds: Rectangle, state: &mut dyn Any) {
        let group = self.group;
        let Some(stop) = state.downcast_ref::<State>() else {
            return;
        };
        let Some(seen) = self.here() else {
            return;
        };
        if stop.kind() != Kind::Button {
            return;
        }
        // The stop's own focusable was the last one counted.
        let at = seen.count.saturating_sub(1);
        if stop.is_safe() {
            seen.safe = Some(at);
        }
        if let Some(group) = group {
            seen.buttons.push(Button { group, at, bounds });
        }
    }
}

#[cfg(test)]
#[path = "arrows_tests.rs"]
mod tests;
