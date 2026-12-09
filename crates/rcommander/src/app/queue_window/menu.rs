//! The queue window's context menu (RC-010-15, owner 2026-10-18): a right click on a job,
//! Shift+F10 or the context-menu key open it over the job list, for the selection. It offers
//! every action on the selected jobs - up, down, to the front, to the end, into another list or a
//! new one, remove -, marks every job, and clears the list or every list; an entry that does not
//! apply to the selection is dimmed - a move for a job run at once too (RC-010-25). Its keys are
//! every drawn menu's (`app/popup.rs`): the arrows, Home and End move past the dimmed entries and
//! wrap at the end, Enter or Space takes one, Escape closes. Pure data, so the keys are tested
//! without a window.

use rc_engine::{Chord, QueueListId, Reorder};

use super::{QueueWindow, lists::list_choices};
use crate::{
    app::popup::{Entry, Key, Menu},
    i18n::t,
};

/// What an entry does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    Move(Reorder),
    /// Into another list.
    Assign(QueueListId),
    /// Into a new list, after its name.
    Gather,
    Remove,
    SelectAll,
    Clear {
        all_lists: bool,
    },
}

/// One entry: its label, its key, what it does and whether it applies now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    pub label: String,
    pub key: Option<&'static str>,
    pub action: MenuAction,
    pub enabled: bool,
}

impl Entry for MenuItem {
    fn enabled(&self) -> bool {
        self.enabled
    }
}

/// The open menu.
pub type QueueMenu = Menu<MenuItem>;

#[derive(Debug, Clone)]
pub enum MenuMsg {
    /// A click on entry `index`.
    Pick(usize),
    /// The pointer on entry `index`.
    Hover(usize),
    Close,
}

/// What a key or a click does to the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKey {
    Stay,
    Close,
    /// The entry's action is taken; the menu closes.
    Take(MenuAction),
}

/// The menu for the selection of `window`, the cursor on the first entry that applies.
pub fn open(window: &QueueWindow) -> QueueMenu {
    let chosen = window.chosen_entries();
    let any = !chosen.is_empty();
    let waiting = chosen.iter().any(|entry| entry.place.is_some());
    // A job run at once goes into no list (RC-010-25); the engine would refuse the move.
    let movable = any && chosen.iter().all(|entry| !entry.at_once);
    let listed = !window.entries.is_empty();
    let item = |label: String, key, action, enabled| MenuItem {
        label,
        key,
        action,
        enabled,
    };
    let moves = [
        (t!("queue.menu.up"), "Ctrl+Up", Reorder::Up),
        (t!("queue.menu.down"), "Ctrl+Down", Reorder::Down),
        (t!("queue.menu.front"), "Ctrl+Home", Reorder::Front),
        (t!("queue.menu.back"), "Ctrl+End", Reorder::Back),
    ];
    let mut items: Vec<MenuItem> = moves
        .into_iter()
        .map(|(label, key, step)| {
            item(label.to_owned(), Some(key), MenuAction::Move(step), waiting)
        })
        .collect();
    for choice in list_choices(&window.lists) {
        if choice.id != window.list {
            let label = t!("queue.menu.assign", list = choice);
            items.push(item(label, None, MenuAction::Assign(choice.id), movable));
        }
    }
    let rest = [
        (t!("queue.menu.gather"), None, MenuAction::Gather, movable),
        (
            t!("queue.menu.remove"),
            Some("Delete"),
            MenuAction::Remove,
            any,
        ),
        (
            t!("queue.menu.select_all"),
            Some("Ctrl+A"),
            MenuAction::SelectAll,
            listed,
        ),
        (
            t!("queue.menu.clear"),
            None,
            MenuAction::Clear { all_lists: false },
            listed,
        ),
        (
            t!("queue.menu.clear_all"),
            None,
            MenuAction::Clear { all_lists: true },
            true,
        ),
    ];
    items.extend(
        rest.into_iter()
            .map(|(label, key, action, enabled)| item(label.to_owned(), key, action, enabled)),
    );
    Menu::new(items)
}

/// What `chord` does to `menu`: its keys (`popup`); every other key is swallowed.
pub fn key(menu: &mut QueueMenu, chord: &Chord) -> MenuKey {
    let key = menu.key(chord);
    outcome(menu, key)
}

/// A click on entry `index`: a dimmed one does nothing.
pub fn take(menu: &QueueMenu, index: usize) -> MenuKey {
    outcome(menu, menu.take(index).unwrap_or(Key::Stay))
}

fn outcome(menu: &QueueMenu, key: Key) -> MenuKey {
    match key {
        Key::Stay | Key::Pass => MenuKey::Stay,
        Key::Close => MenuKey::Close,
        Key::Take(at) => menu
            .entries
            .get(at)
            .map_or(MenuKey::Close, |item| MenuKey::Take(item.action)),
    }
}

#[cfg(test)]
#[path = "menu_tests.rs"]
mod tests;
