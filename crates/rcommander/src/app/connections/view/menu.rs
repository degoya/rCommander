//! Drawing the tree's context menu (RC-100-63, `tree_menu.rs`): a card of entries, each with its
//! key on the right as in a Windows menu, an entry that cannot run greyed out; over the tree's
//! side, so that a click beside it closes it. The card, the faces and the layer are every drawn
//! menu's (`app/popup.rs`), the card as wide as its entries (`app/popup/columns.rs`).

use iced::{
    Element,
    mouse::Interaction,
    widget::{column, mouse_area, stack},
};

use super::wrap;
use crate::{
    app::{
        Message,
        connections::{
            ConnMsg, ConnectionManager,
            tree_edit::{TreeAction, TreeMsg},
        },
        context_menu::keys,
        popup::{self, Columns},
    },
    keymap,
    theme::{Tokens, fit::line},
};

/// `side` with the open menu over it, once its place is known.
pub(super) fn over<'a>(
    manager: &'a ConnectionManager,
    side: Element<'a, Message>,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let Some((cursor, at)) = manager
        .edit
        .menu
        .as_ref()
        .and_then(|menu| menu.at.map(|at| (menu.cursor, at)))
    else {
        return side;
    };
    let columns = Columns::of(TreeAction::MENU.map(|action| (action.label(), key_text(action))));
    let card = popup::pinned(at, columns.width(), move |width| {
        let columns = columns.within(width);
        let entries = TreeAction::MENU
            .into_iter()
            .enumerate()
            .map(|(index, action)| {
                let face = (index == cursor, manager.can(action));
                entry(action, index, face, columns, tokens)
            });
        popup::card(column(entries), width, tokens).into()
    });
    let layer = popup::layer(card, wrap(ConnMsg::Tree(TreeMsg::MenuClose)));
    stack![side, layer].into()
}

/// The key beside `action`; empty while the menus show none.
fn key_text(action: TreeAction) -> String {
    if keys::shown() {
        keymap::label_text(action.keys())
    } else {
        String::new()
    }
}

/// One entry: its name, its key (while the menus show keys) on the right; filled while the
/// keyboard or the pointer is on it (`cursor`), dimmed when it cannot run (not `enabled`).
fn entry<'a>(
    action: TreeAction,
    index: usize,
    (cursor, enabled): (bool, bool),
    columns: Columns,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let color = (!enabled).then_some(tokens.text_secondary);
    let label = action.label();
    let words = columns.row(
        label,
        line(label).color_maybe(color),
        &key_text(action),
        color,
        tokens,
    );
    let face = popup::face(words, cursor && enabled, tokens);
    // focus-ring: pointer only (an entry of the menu, worked by the menu's own keys)
    let mut area = mouse_area(face)
        .on_enter(wrap(ConnMsg::Tree(TreeMsg::MenuHover(index))))
        .interaction(Interaction::Pointer);
    if enabled {
        area = area.on_press(wrap(ConnMsg::Tree(TreeMsg::Action(action))));
    }
    area.into()
}
