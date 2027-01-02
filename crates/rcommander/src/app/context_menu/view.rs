//! Drawing rCommander's own menu: its entries, each with its key, under the row it was opened for
//! (`popup::drawn`).

use iced::{Element, widget::stack};

use super::{
    ContextMessage, keys,
    menu::{self, Item},
};
use crate::{
    app::{
        App, Message,
        popup::{self, Columns},
    },
    i18n::t,
    theme::Tokens,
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
    let columns = Columns::of(
        open.items
            .iter()
            .map(|item| (item.label.as_str(), key_text(item))),
    );
    let pane = app.pane(open.panel);
    let at = menu::place(open.items.len(), columns.width(), pane, open.row, list);
    let entries = open.items.iter().map(|item| {
        let pick = ContextMessage::Pick(open.panel, item.choice.clone());
        popup::entry(&item.label, Some(Message::ContextMenu(pick)))
            .shortcut(key_text(item))
            .into()
    });
    let menu = popup::drawn(
        t!("keys.panel.context_menu"),
        at,
        columns.width(),
        entries.collect(),
        Message::ContextMenu(ContextMessage::Close),
        tokens,
    );
    stack![base, menu].into()
}

/// The key beside `item`; empty for none.
fn key_text(item: &Item) -> String {
    item.key().and_then(keys::of_chord).unwrap_or_default()
}
