//! Drawing the bars' menus over the window (RC-100-87): a sub-bar's or `»`'s items with their
//! symbols and words under the button they opened from (`menu.rs`), a sub-bar among them as a menu
//! beside it, and the bar's context menu (`context_view.rs`, RC-110-15). The block has the keys and
//! the pointer while the menu is open.

use iced::{
    Element, Point,
    widget::{Space, responsive, stack},
};
use rc_engine::{BarItem, ButtonAction, ButtonBar, button_bars::MAX_SUB_BAR_DEPTH};
use rcubes::float::{Entry, Item, Menu};

use super::{BbMsg, MenuMsg, context_view, view, view::Symbol, wrap};
use crate::{
    app::{
        App, Message,
        popup::{self, WIDTH as MENU_WIDTH},
    },
    theme::{Tokens, cubes::bars},
};

/// `base` with the open menus over it: a sub-bar's once its button is measured, the context
/// menu once placed.
pub fn with_menu<'a>(
    app: &'a App,
    base: Element<'a, Message>,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let base = context_view::with_context(app, base, tokens);
    let ui = &app.button_bar;
    let Some((menu, under)) = ui.menu.and_then(|menu| Some((menu, menu.under?))) else {
        return base;
    };
    let Some(bar) = ui.bar(menu.bar) else {
        return base;
    };
    let items = items(app, bar, menu.from, 0);
    let icon = f32::from(ui.settings.icon_size);
    // `\u{bb}` stands at the window's right edge: the menu moves left to stay inside.
    let layer = responsive(move |area| {
        let at = Point::new(
            under.x.min(area.width - MENU_WIDTH).max(0.0),
            under.y + under.height + 2.0,
        );
        let look = bars::bar_menu(tokens, icon).width(MENU_WIDTH, MENU_WIDTH);
        let close = wrap(BbMsg::Menu(MenuMsg::Close));
        let menu = Menu::new(Space::new(), bar.name.as_str(), Some(items.clone()), close)
            .pictures(view::pictures(app))
            .look(look);
        popup::at(at, menu)
    });
    stack![base, layer].into()
}

/// The items of `bar` from `from` on as the block has them, `depth` menus deep.
fn items(app: &App, bar: &ButtonBar, from: usize, depth: usize) -> Vec<Item<Message>> {
    let one = |(index, item): (usize, &BarItem)| {
        let Some(button) = item.button() else {
            return Item::Line;
        };
        let words = view::label_of(button, app);
        let inner = match button.action {
            ButtonAction::SubBar(sub) if depth <= MAX_SUB_BAR_DEPTH => app.button_bar.bar(sub),
            _ => None,
        };
        let entry = match (inner, &button.action) {
            (Some(inner), _) => {
                Entry::submenu(words.replace('&', "&&"), items(app, inner, 0, depth + 1))
            }
            (None, ButtonAction::SubBar(_)) => popup::entry(&words, None),
            (None, ButtonAction::Command(_)) => {
                let run = MenuMsg::Run(bar.id, index);
                popup::entry(&words, Some(wrap(BbMsg::Menu(run))))
            }
        };
        match view::symbol(button, app) {
            Some(Symbol::Glyph(glyph)) => entry.icon(glyph),
            Some(Symbol::Picture(number)) => entry.picture(number),
            None => entry,
        }
        .into()
    };
    bar.spec
        .items
        .iter()
        .enumerate()
        .skip(from)
        .map(one)
        .collect()
}
