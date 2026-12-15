//! The building block of the popup menus rCommander draws itself (RC-120-30): the file list's
//! context menu, the drive menu and a drive's context menu, a bar's menus, the queue's menu, a
//! theme's menu, the connection tree's menu and the tabs' popups.
//!
//! [`Menu`] is the keyboard every one of them shares, as a Win32 menu and Total Commander's
//! popups take it (`docs/design.md`, Keyboard first): the arrows move to the next entry that
//! runs and **wrap round the menu's end** - Down on the last entry goes to the first, Up on the
//! first to the last (owner, 2026-12-09) -, Home and Page Up go to the first, End and Page Down
//! to the last, an entry that does not run (greyed out, a heading) is passed; Enter or Space
//! take the entry, Escape, Shift+F10 and the context-menu key close the menu, and a letter takes
//! the one entry starting with it or moves to the next of several ([`Menu::letter`],
//! `menu_letter`). A key the block does not know is [`Key::Pass`]: the menu decides - most
//! swallow it, as a Win32 menu does. [`card`] and [`layer`] are the card the entries stand on
//! and the layer under it that closes the menu at a click, left or right, beside it. A menu that
//! shows keys is as wide as its content (`popup/columns.rs`, RC-120-66): [`Columns`], [`pinned`].

pub mod columns;

use iced::{
    Alignment, Element, Length,
    widget::{Container, MouseArea, container, mouse_area},
};
use rc_engine::Chord;

pub use self::columns::{Columns, caption_width, pinned};
use crate::{
    app::{
        Message,
        menu_letter::{self, Letter},
    },
    theme::{self, Tokens},
};

/// The width of the menus without keys: a bar's and a theme's. They shorten their own labels.
pub const WIDTH: f32 = 280.0;
/// The space between a card's border and its entries.
pub const PADDING: f32 = 4.0;
/// A card's padding and border above and below its entries.
pub const CARD_FRAME: f32 = 2.0 * PADDING + 2.0;

/// The height of a card of `entries` rows.
pub fn card_height(entries: usize) -> f32 {
    entries as f32 * theme::ROW_HEIGHT + CARD_FRAME
}

/// An entry of a [`Menu`].
pub trait Entry {
    /// Whether the cursor stops on it and it can be taken; a greyed-out entry or a heading
    /// cannot.
    fn enabled(&self) -> bool {
        true
    }

    /// The words a letter is matched against (`menu_letter`); `None` for an entry letters pass.
    fn label(&self) -> Option<&str> {
        None
    }
}

/// A menu over entries it borrows: one its owner builds afresh from what it shows.
impl<E: Entry> Entry for &E {
    fn enabled(&self) -> bool {
        E::enabled(self)
    }

    fn label(&self) -> Option<&str> {
        E::label(self)
    }
}

/// The entries of an open menu and the one the keyboard or the pointer is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu<E> {
    pub entries: Vec<E>,
    pub cursor: usize,
}

/// What a key does to a [`Menu`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// The menu stays open; the cursor may have moved.
    Stay,
    Close,
    /// The entry at this index is taken.
    Take(usize),
    /// Not a key of the menu's: its owner decides.
    Pass,
}

impl<E: Entry> Menu<E> {
    /// The menu of `entries`, on the first one that runs.
    pub fn new(entries: Vec<E>) -> Self {
        Self::at(entries, 0)
    }

    /// The menu of `entries`, on `cursor` when that entry runs, else on the first one that does.
    pub fn at(entries: Vec<E>, cursor: usize) -> Self {
        let mut menu = Self { entries, cursor };
        if !menu.runs(cursor) {
            menu.cursor = menu.first().unwrap_or(0);
        }
        menu
    }

    /// The entry at the cursor.
    pub fn current(&self) -> Option<&E> {
        self.entries.get(self.cursor)
    }

    /// Whether the entry at `index` runs.
    pub fn runs(&self, index: usize) -> bool {
        self.entries.get(index).is_some_and(Entry::enabled)
    }

    /// The first entry that runs.
    pub fn first(&self) -> Option<usize> {
        (0..self.entries.len()).find(|&at| self.runs(at))
    }

    /// The last entry that runs.
    pub fn last(&self) -> Option<usize> {
        (0..self.entries.len()).rev().find(|&at| self.runs(at))
    }

    /// The entry that runs after (`forward`) or before the cursor, round the menu's end; `None`
    /// when no other one runs.
    pub fn step(&self, forward: bool) -> Option<usize> {
        let count = self.entries.len();
        (1..count)
            .map(|by| {
                if forward {
                    (self.cursor + by) % count
                } else {
                    (self.cursor + count - by) % count
                }
            })
            .find(|&at| self.runs(at))
    }

    /// The cursor on `index`, when it is an entry; nothing else.
    fn go(&mut self, index: Option<usize>) -> Key {
        if let Some(index) = index {
            self.cursor = index;
        }
        Key::Stay
    }

    /// A key while the menu is open: the arrows wrap, Home and End go to the ends, Enter or Space
    /// take the entry (close a menu with none that runs), Escape and the menu keys close it.
    /// Everything else, a letter too, is [`Key::Pass`].
    pub fn key(&mut self, chord: &Chord) -> Key {
        let plain = chord.is_plain();
        match chord.key.as_str() {
            "Escape" => Key::Close,
            "ContextMenu" if plain => Key::Close,
            "F10" if chord.shift && !chord.ctrl && !chord.alt => Key::Close,
            "ArrowDown" if plain => self.go(self.step(true)),
            "ArrowUp" if plain => self.go(self.step(false)),
            "Home" | "PageUp" if plain => self.go(self.first()),
            "End" | "PageDown" if plain => self.go(self.last()),
            "Enter" | "Space" if plain => self.take(self.cursor).unwrap_or(Key::Close),
            _ => Key::Pass,
        }
    }

    /// A letter (`menu_letter::is_letter`): the one entry that runs and starts with it is taken,
    /// of several the cursor goes to the next; `None` for a key that is no letter.
    pub fn letter(&mut self, chord: &Chord) -> Option<Key> {
        if !menu_letter::is_letter(chord) {
            return None;
        }
        let labels = self
            .entries
            .iter()
            .map(|entry| entry.label().filter(|_| entry.enabled()));
        Some(match menu_letter::letter(&chord.key, labels, self.cursor) {
            Letter::None => Key::Stay,
            Letter::Move(at) => self.go(Some(at)),
            Letter::Take(at) => Key::Take(at),
        })
    }

    /// A click on the entry at `index`: taken when it runs; `None` when it does not.
    pub fn take(&self, index: usize) -> Option<Key> {
        self.runs(index).then_some(Key::Take(index))
    }

    /// The pointer on the entry at `index`: the cursor follows it onto an entry that runs.
    pub fn hover(&mut self, index: usize) {
        if self.runs(index) {
            self.cursor = index;
        }
    }
}

/// The card a menu's entries stand on, `width` wide: the dialog's surface, border and shadow.
pub fn card<'a>(
    entries: impl Into<Element<'a, Message>>,
    width: f32,
    tokens: &'static Tokens,
) -> Container<'a, Message> {
    container(entries)
        .padding(PADDING)
        .width(width)
        .style(move |_| theme::dialog(tokens))
}

/// The face of an entry: `content` on a row, filled while the keyboard or the pointer is on it
/// (`cursor`).
pub fn face<'a>(
    content: impl Into<Element<'a, Message>>,
    cursor: bool,
    tokens: &'static Tokens,
) -> Container<'a, Message> {
    container(content)
        .height(theme::ROW_HEIGHT)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .style(move |_| theme::row(tokens, cursor, true, false))
}

/// The layer `placed` (the card at its place over the area it covers) stands on: a click beside
/// the card, left or right, sends `close`.
pub fn layer<'a>(
    placed: impl Into<Element<'a, Message>>,
    close: Message,
) -> MouseArea<'a, Message> {
    // focus-ring: pointer only (the layer that closes the menu)
    mouse_area(placed)
        .on_press(close.clone())
        .on_right_press(close)
}

#[cfg(test)]
#[path = "popup_tests.rs"]
mod tests;
