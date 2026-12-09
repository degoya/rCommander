use rc_engine::Chord;

use super::{Entry, Key, Menu, card_height};
use crate::theme::ROW_HEIGHT;

/// A test entry: its label and whether it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Item(&'static str, bool);

impl Entry for Item {
    fn enabled(&self) -> bool {
        self.1
    }

    fn label(&self) -> Option<&str> {
        Some(self.0)
    }
}

/// Copy, (Move greyed out), Delete, Rename, (Paste greyed out).
fn menu() -> Menu<Item> {
    Menu::new(vec![
        Item("Copy", true),
        Item("Move", false),
        Item("Delete", true),
        Item("Rename", true),
        Item("Paste", false),
    ])
}

fn key(menu: &mut Menu<Item>, keys: &str) -> Key {
    let chord: Chord = keys.parse().expect("a chord");
    menu.letter(&chord).unwrap_or_else(|| menu.key(&chord))
}

#[test]
fn the_arrows_pass_entries_that_do_not_run() {
    let mut menu = menu();
    assert_eq!(menu.cursor, 0);
    assert_eq!(key(&mut menu, "ArrowDown"), Key::Stay);
    assert_eq!(menu.cursor, 2, "past Move");
    key(&mut menu, "ArrowDown");
    assert_eq!(menu.cursor, 3);
    key(&mut menu, "ArrowUp");
    key(&mut menu, "ArrowUp");
    assert_eq!(menu.cursor, 0);
}

/// The owner's rule (2026-12-09), as Total Commander: the arrows wrap round the menu's end.
#[test]
fn the_arrows_wrap_round_the_end() {
    let mut menu = menu();
    key(&mut menu, "ArrowUp");
    assert_eq!(menu.cursor, 3, "Up on the first goes to the last that runs");
    key(&mut menu, "ArrowDown");
    assert_eq!(menu.cursor, 0, "Down on the last goes to the first");
}

#[test]
fn home_and_end_go_to_the_ends_that_run() {
    let mut menu = Menu::new(vec![
        Item("a", false),
        Item("b", true),
        Item("c", true),
        Item("d", false),
    ]);
    assert_eq!(menu.cursor, 1, "opens on the first that runs");
    key(&mut menu, "End");
    assert_eq!(menu.cursor, 2);
    key(&mut menu, "PageUp");
    assert_eq!(menu.cursor, 1);
    key(&mut menu, "PageDown");
    assert_eq!(menu.cursor, 2);
    key(&mut menu, "Home");
    assert_eq!(menu.cursor, 1);
}

#[test]
fn enter_and_space_take_escape_and_the_menu_keys_close() {
    let mut menu = menu();
    assert_eq!(key(&mut menu, "Enter"), Key::Take(0));
    key(&mut menu, "End");
    assert_eq!(key(&mut menu, "Space"), Key::Take(3));
    assert_eq!(key(&mut menu, "Escape"), Key::Close);
    assert_eq!(key(&mut menu, "Shift+F10"), Key::Close);
    assert_eq!(key(&mut menu, "ContextMenu"), Key::Close);
    assert_eq!(key(&mut menu, "F5"), Key::Pass, "the owner decides");
    assert_eq!(key(&mut menu, "Ctrl+ArrowDown"), Key::Pass);
    assert_eq!(menu.cursor, 3);
}

#[test]
fn a_menu_without_an_entry_that_runs_stays_put_and_closes_on_enter() {
    let mut none = Menu::new(vec![Item("a", false), Item("b", false)]);
    assert_eq!(none.cursor, 0);
    assert_eq!(key(&mut none, "ArrowDown"), Key::Stay);
    assert_eq!(none.cursor, 0);
    assert_eq!(key(&mut none, "Enter"), Key::Close);
    let mut empty: Menu<Item> = Menu::new(Vec::new());
    assert_eq!(key(&mut empty, "ArrowUp"), Key::Stay);
    assert_eq!(key(&mut empty, "End"), Key::Stay);
    assert_eq!(key(&mut empty, "Enter"), Key::Close);
}

#[test]
fn a_letter_takes_the_only_entry_or_moves_among_several() {
    let mut menu = menu();
    assert_eq!(key(&mut menu, "d"), Key::Take(2));
    assert_eq!(key(&mut menu, "m"), Key::Stay, "Move does not run");
    assert_eq!(menu.cursor, 0);
    let mut two = Menu::new(vec![Item("Rename", true), Item("Refresh", true)]);
    assert_eq!(key(&mut two, "r"), Key::Stay);
    assert_eq!(two.cursor, 1);
    assert_eq!(key(&mut two, "r"), Key::Stay);
    assert_eq!(two.cursor, 0, "round the end");
}

#[test]
fn a_click_takes_only_an_entry_that_runs_and_the_pointer_moves_onto_one() {
    let mut menu = menu();
    assert_eq!(menu.take(2), Some(Key::Take(2)));
    assert_eq!(menu.take(1), None);
    assert_eq!(menu.take(9), None);
    menu.hover(1);
    assert_eq!(menu.cursor, 0, "not onto Move");
    menu.hover(3);
    assert_eq!(menu.cursor, 3);
    let at = Menu::at(menu.entries.clone(), 4);
    assert_eq!(at.cursor, 0, "Paste does not run");
    assert_eq!(Menu::at(menu.entries, 2).cursor, 2);
}

#[test]
fn a_card_is_its_rows_and_its_frame() {
    assert_eq!(card_height(3), 3.0 * ROW_HEIGHT + 10.0);
}
