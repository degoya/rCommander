//! Drawing rCommander's own menu: a card of entries, each with its key, under the row it was
//! opened for, on a layer over the whole window so that a click beside it closes it.

use iced::{
    Alignment, Element, Length,
    mouse::Interaction,
    widget::{column, mouse_area, pin, row, stack},
};

use super::{
    ContextMessage, keys,
    menu::{self, Item},
};
use crate::{
    app::{App, Message, popup},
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
    let at = menu::place(entries.len(), app.pane(open.panel), open.row, list);
    let rows = entries
        .iter()
        .enumerate()
        .map(|(index, item)| entry(item, index, index == open.items.cursor, tokens));
    let card = popup::card(column(rows), popup::WIDTH, tokens);
    let close = Message::ContextMenu(ContextMessage::Close);
    let layer = popup::layer(pin(card).x(at.x).y(at.y), close);
    stack![base, layer].into()
}

/// One entry: its label, its key (if any) on the right; filled while the keyboard or the pointer
/// is on it.
fn entry<'a>(
    item: &'a Item,
    index: usize,
    cursor: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let line = row![
        line(item.label.as_str()).width(Length::Fill),
        line(item.key().and_then(keys::of_chord).unwrap_or_default()).color(tokens.text_secondary),
    ]
    .spacing(16)
    .padding([0, 10])
    .align_y(Alignment::Center);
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
