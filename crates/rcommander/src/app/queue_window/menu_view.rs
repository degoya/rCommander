//! Drawing the queue window's context menu (`menu.rs`): a card of entries, each with its key, at
//! the top right of the job list, on a layer over the list so that a click beside it closes it;
//! an entry that does not apply to the selection is dimmed. The card is as wide as its entries
//! (`app/popup/columns.rs`).

use iced::{
    Element, Point,
    mouse::Interaction,
    widget::{column, container, mouse_area, stack},
};

use super::{
    QueueMsg, QueueWindow,
    menu::{MenuItem, MenuMsg},
};
use crate::{
    app::{
        Message,
        context_menu::keys,
        popup::{self, Columns},
    },
    theme::{Tokens, fit::line},
};

/// The space the card keeps from the list's edges.
const MARGIN: f32 = 8.0;

fn msg(message: MenuMsg) -> Message {
    Message::Queue(QueueMsg::Menu(message))
}

/// `list` with the open menu over it.
pub(super) fn with_menu<'a>(
    list: Element<'a, Message>,
    window: &'a QueueWindow,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let Some(menu) = &window.menu else {
        return list;
    };
    let columns = Columns::of(
        menu.entries
            .iter()
            .map(|item| (item.label.as_str(), key_text(item))),
    );
    // Past every width: the card ends at the list's right edge.
    let corner = Point::new(f32::INFINITY, 0.0);
    let card = popup::pinned(corner, columns.width(), move |width| {
        let columns = columns.within(width);
        let entries = menu
            .entries
            .iter()
            .enumerate()
            .map(|(index, item)| entry(item, index, index == menu.cursor, columns, tokens));
        popup::card(column(entries), width, tokens).into()
    });
    let layer = popup::layer(container(card).padding(MARGIN), msg(MenuMsg::Close));
    stack![list, layer].into()
}

/// The key beside `item`; empty for none.
fn key_text(item: &MenuItem) -> &'static str {
    keys::of_text(item.key).unwrap_or_default()
}

/// One entry: its label, its key (if any) on the right; filled while the keyboard or the pointer
/// is on it, dimmed where it does not apply.
fn entry<'a>(
    item: &'a MenuItem,
    index: usize,
    cursor: bool,
    columns: Columns,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let color = if item.enabled {
        tokens.text
    } else {
        tokens.text_secondary
    };
    let label = item.label.as_str();
    let words = columns.row(
        label,
        line(label).color(color),
        key_text(item),
        Some(color),
        tokens,
    );
    let face = popup::face(words, cursor, tokens);
    // focus-ring: pointer only (an entry of the menu, worked by the menu's own keys)
    mouse_area(face)
        .on_press(msg(MenuMsg::Pick(index)))
        .on_enter(msg(MenuMsg::Hover(index)))
        .interaction(if item.enabled {
            Interaction::Pointer
        } else {
            Interaction::Idle
        })
        .into()
}
