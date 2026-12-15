//! Drawing rCommander's own menu: a card of entries, each with its key, under the row it was
//! opened for, on a layer over the whole window so that a click beside it closes it.

use iced::{
    Element,
    mouse::Interaction,
    widget::{column, mouse_area, stack},
};

use super::{
    ContextMessage, keys,
    menu::{self, Item},
};
use crate::{
    app::{
        App, Message,
        popup::{self, Columns},
    },
    theme::{Tokens, fit::line},
};

/// The window with rCommander's menu over it, once its place is known.
pub(in crate::app) fn with_menu<'a>(
    app: &'a App,
    base: Element<'a, Message>,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let Some(open) = &app.context_menu else {
        return base;
    };
    let Some(list) = open.list.filter(|_| !open.shell) else {
        return base;
    };
    let entries = &open.items.entries;
    let columns = Columns::of(
        entries
            .iter()
            .map(|item| (item.label.as_str(), key_text(item))),
    );
    let pane = app.pane(open.panel);
    let at = menu::place(entries.len(), columns.width(), pane, open.row, list);
    let card = popup::pinned(at, columns.width(), move |width| {
        let columns = columns.within(width);
        let rows = entries
            .iter()
            .enumerate()
            .map(|(index, item)| entry(item, index, index == open.items.cursor, columns, tokens));
        popup::card(column(rows), width, tokens).into()
    });
    let layer = popup::layer(card, Message::ContextMenu(ContextMessage::Close));
    stack![base, layer].into()
}

/// The key beside `item`; empty for none.
fn key_text(item: &Item) -> String {
    item.key().and_then(keys::of_chord).unwrap_or_default()
}

/// One entry: its label, its key (if any) on the right; filled while the keyboard or the pointer
/// is on it.
fn entry<'a>(
    item: &'a Item,
    index: usize,
    cursor: bool,
    columns: Columns,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let label = item.label.as_str();
    let line = columns.row(label, line(label), &key_text(item), None, tokens);
    let face = popup::face(line, cursor, tokens);
    // focus-ring: pointer only (an entry of the menu, worked by the menu's own keys)
    mouse_area(face)
        .on_press(Message::ContextMenu(ContextMessage::Pick(
            item.choice.clone(),
        )))
        .on_enter(Message::ContextMenu(ContextMessage::Hover(index)))
        .interaction(Interaction::Pointer)
        .into()
}
