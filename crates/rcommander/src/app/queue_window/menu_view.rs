//! Drawing the queue window's context menu (`menu.rs`): its entries, each with its key, at the top
//! right of the job list; an entry that does not apply to the selection is dimmed.

use iced::{
    Element, Point,
    widget::{container, stack},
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
    i18n::t,
    theme::Tokens,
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
    // A stack without the menu too: a list whose place in the window changes is a new list to
    // iced and starts at its top (RC-130-107).
    let Some(menu) = &window.menu else {
        return stack![list].into();
    };
    let columns = Columns::of(
        menu.iter()
            .map(|item| (item.label.as_str(), key_text(item))),
    );
    let entries = menu.iter().map(|item| {
        let pick = item.enabled.then(|| msg(MenuMsg::Pick(item.action)));
        popup::entry(&item.label, pick)
            .shortcut(key_text(item))
            .into()
    });
    let menu = popup::drawn(
        t!("keys.panel.context_menu"),
        // Past every width: the card ends at the list's right edge.
        Point::new(f32::INFINITY, 0.0),
        columns.width(),
        entries.collect(),
        msg(MenuMsg::Close),
        tokens,
    );
    stack![list, container(menu).padding(MARGIN)].into()
}

/// The key beside `item`; empty for none.
fn key_text(item: &MenuItem) -> &'static str {
    keys::of_text(item.key).unwrap_or_default()
}

#[cfg(test)]
#[path = "menu_view_tests.rs"]
mod tests;
