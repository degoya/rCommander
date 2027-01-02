//! Drawing the tree's context menu (RC-100-63, `tree_menu.rs`): its entries, each with its key, an
//! entry that cannot run greyed out; over the tree's side.

use iced::{Element, widget::stack};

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
    i18n::t,
    keymap,
    theme::Tokens,
};

/// `side` with the open menu over it, once its place is known.
pub(super) fn over<'a>(
    manager: &'a ConnectionManager,
    side: Element<'a, Message>,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    // A stack without the menu too, or the list would start at its top each time the menu opens or
    // closes (RC-130-107).
    let Some(at) = manager.edit.menu.as_ref().and_then(|menu| menu.at) else {
        return stack![side].into();
    };
    let columns = Columns::of(TreeAction::MENU.map(|action| (action.label(), key_text(action))));
    let entries = TreeAction::MENU.into_iter().map(|action| {
        let run = wrap(ConnMsg::Tree(TreeMsg::Action(action)));
        popup::entry(action.label(), manager.can(action).then_some(run))
            .shortcut(key_text(action))
            .into()
    });
    let menu = popup::drawn(
        t!("keys.panel.context_menu"),
        at,
        columns.width(),
        entries.collect(),
        wrap(ConnMsg::Tree(TreeMsg::MenuClose)),
        tokens,
    );
    stack![side, menu].into()
}

/// The key beside `action`; empty while the menus show none.
fn key_text(action: TreeAction) -> String {
    if keys::shown() {
        keymap::label_text(action.keys())
    } else {
        String::new()
    }
}
