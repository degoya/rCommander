//! Drawing the context menu of a theme's row (RC-110-09, `menu.rs`) over the Themes tab's scrolled
//! area: a check mark before an environment the theme is used for already, an entry that cannot
//! run greyed out.

use iced::{Element, widget::stack};
use rcubes::float;

use super::{
    ThemesMsg, ThemesPage,
    menu::{Entry, Item, MenuMsg},
    page_message,
};
use crate::{
    app::{Message, popup},
    i18n::t,
    theme::{TEXT_SIZE, Tokens, ellipsis::middle_ellipsis},
};

/// The space a label has: the card less its padding, the check mark and the space behind it.
const LABEL_WIDTH: f32 = popup::WIDTH - 2.0 * popup::PADDING - 2.0 * 10.0 - 16.0 - 6.0;

fn menu_message(message: MenuMsg) -> Message {
    page_message(ThemesMsg::Menu(message))
}

/// `area`, the tab's scrolled area, with the open menu over it once its place is known.
pub(in crate::app::settings) fn with_menu<'a>(
    page: &'a ThemesPage,
    area: Element<'a, Message>,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    // A stack without the menu too, or the list would start at its top each time the menu opens or
    // closes (RC-130-107).
    let Some((menu, at)) = page
        .menu
        .as_ref()
        .filter(|_| page.editor.is_none())
        .and_then(|menu| menu.at.map(|at| (menu, at)))
    else {
        return stack![area].into();
    };
    let entries = menu.items.iter().map(|item| entry(&menu.theme, item));
    let menu = popup::drawn(
        t!("keys.panel.context_menu"),
        at,
        popup::WIDTH,
        entries.collect(),
        menu_message(MenuMsg::Close),
        tokens,
    );
    stack![area, menu].into()
}

/// The entry `item` of the menu of `theme`.
fn entry(theme: &str, item: &Item) -> float::Item<Message> {
    let label = middle_ellipsis(&item.label, LABEL_WIDTH, TEXT_SIZE);
    let pick = || menu_message(MenuMsg::Pick(theme.to_owned(), item.entry.clone()));
    let entry = popup::entry(&label, item.enabled.then(pick));
    match item.entry {
        Entry::Use(_) => entry.checked(item.checked).into(),
        _ => entry.into(),
    }
}
