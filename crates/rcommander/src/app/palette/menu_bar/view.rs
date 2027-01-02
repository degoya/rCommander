//! Drawing the menu bar rCommander draws itself (RC-080-33, `drawn.rs`): rCubes' menu bar
//! (RC-130-109) at the window's top, with the menus of [`super::build`]. The block has the pointer
//! and, while a menu is open, the keyboard; its menus stand over the whole window, are as wide as
//! their entries and stay inside the window.

use iced::Element;
use rcubes::{
    float::{Entry, Item},
    menu_bar::{self, Lead, Title},
};

use super::{MenuBarMsg, PaletteMsg};
use crate::{
    app::{App, Message, context_menu::keys},
    i18n::t,
    platform::menu_bar::BarItem,
    theme::{Tokens, cubes},
};

fn message(message: MenuBarMsg) -> Message {
    Message::Palette(PaletteMsg::MenuBar(message))
}

/// The bar above the drive bar, while it is drawn and shown: grey while a dialog is open, and
/// without its letters while the quick search or a terminal wants Alt with them.
pub(in crate::app) fn bar<'a>(
    app: &'a App,
    tokens: &'static Tokens,
) -> Option<Element<'a, Message>> {
    if !app.drawn_bar_shown() {
        return None;
    }
    let bar = &app.dialog_windows.menu_bar;
    let titles = bar
        .menus
        .iter()
        .map(|menu| Title::new(&menu.title, items(&menu.items)))
        .collect();
    let lead = if app.alt_letters_free() {
        Lead::Letters
    } else {
        Lead::Pointer
    };
    let change = |state| message(MenuBarMsg::State(state));
    let bar = menu_bar::MenuBar::new(t!("menu_bar.name"), titles, bar.open, change)
        .more(t!("menu_bar.more"))
        .enabled(bar.open.is_open() || !app.dialog_open())
        .led_by(lead)
        .in_place()
        .look(cubes::menu_bar(tokens));
    Some(bar.into())
}

/// The entries of a menu, with their keys while the menus show keys; a title without items grey.
fn items(all: &[BarItem]) -> Vec<Item<Message>> {
    all.iter()
        .map(|item| match item {
            BarItem::Entry { id, text } => {
                let (label, key) = text.split_once('\t').unwrap_or((text, ""));
                let chosen = message(MenuBarMsg::Chosen((*id).to_owned()));
                let key = if keys::shown() { key } else { "" };
                Entry::new(label, Some(chosen)).shortcut(key).into()
            }
            BarItem::Submenu { text, items: inner } => {
                let (label, key) = text.split_once('\t').unwrap_or((text, ""));
                let key = if keys::shown() { key } else { "" };
                Entry::submenu(label, items(inner)).shortcut(key).into()
            }
            BarItem::Separator => Item::Line,
        })
        .collect()
}
