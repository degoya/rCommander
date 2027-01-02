//! The queue window's context menu (RC-010-15, owner 2026-10-18): a right click on a job,
//! Shift+F10 or the context-menu key open it over the job list, for the selection. It offers
//! every action on the selected jobs - up, down, to the front, to the end, into another list or a
//! new one, remove -, marks every job, and clears the list or every list; an entry that does not
//! apply to the selection is dimmed - a move for a job run at once too (RC-010-25). Its keys are
//! every drawn menu's (`app/popup/menu.rs`).

use rc_engine::{QueueListId, Reorder};

use super::{QueueWindow, lists::list_choices};
use crate::i18n::t;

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

/// The open menu.
pub type QueueMenu = Vec<MenuItem>;

#[derive(Debug, Clone)]
pub enum MenuMsg {
    /// An entry was taken; the menu has closed before it.
    Pick(MenuAction),
    /// The menu closed itself.
    Close,
}

/// The menu for the selection of `window`.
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
    items
}

#[cfg(test)]
#[path = "menu_tests.rs"]
mod tests;
