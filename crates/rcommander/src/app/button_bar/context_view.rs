//! Drawing a bar's context menu (RC-110-15, `context.rs`) over the window: a check mark before
//! flat buttons and the size in force, the sizes in a menu beside Symbol size.

use iced::{Element, widget::stack};
use rcubes::float::{self, Entry};

use super::{
    BbMsg,
    context::{BarMenu, CtxMsg, Item},
    wrap,
};
use crate::{
    app::{
        App, Message,
        popup::{self, WIDTH as MENU_WIDTH},
    },
    i18n::t,
    theme::Tokens,
};

/// `base` with the open context menu over it, once its place is known.
pub fn with_context<'a>(
    app: &'a App,
    base: Element<'a, Message>,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let ui = &app.button_bar;
    let Some((menu, at)) = ui.context.and_then(|menu| Some((menu, menu.at?))) else {
        return base;
    };
    let menu = popup::drawn(
        t!("keys.panel.context_menu"),
        at,
        MENU_WIDTH,
        entries(menu, menu.items(&ui.settings)),
        wrap(BbMsg::Ctx(CtxMsg::Close)),
        tokens,
    );
    stack![base, menu].into()
}

/// `items` of `menu` as the block has them.
fn entries(menu: BarMenu, items: Vec<Item>) -> Vec<float::Item<Message>> {
    items
        .into_iter()
        .map(|item| {
            if !item.inside.is_empty() {
                let label = item.label.replace('&', "&&");
                return Entry::submenu(label, entries(menu, item.inside)).into();
            }
            let pick = wrap(BbMsg::Ctx(CtxMsg::Pick(menu, item.entry)));
            let entry = popup::entry(&item.label, Some(pick));
            match item.checked {
                Some(checked) => entry.checked(checked).into(),
                None => entry.into(),
            }
        })
        .collect()
}
