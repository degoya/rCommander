//! Drawing the menu bar rCommander draws itself (RC-080-33, `drawn.rs`): the titles in a row at
//! the window's top, and the open menu on a layer over the whole window - the titles again, so
//! the pointer moves from one menu to the next, and the menu's card under its title - so that a
//! click beside it closes it. The card is as wide as its entries and stays inside the window
//! (`app/popup/columns.rs`, RC-120-66).

use std::borrow::Cow;

use iced::{
    Alignment, Element, Length, Point,
    mouse::Interaction,
    widget::{Space, column, container, mouse_area, row, stack},
};

use super::{
    MenuBarMsg, PaletteMsg,
    rows::{Line, lines},
};
use crate::{
    app::{
        App, Message,
        context_menu::keys,
        popup::{self, Columns},
    },
    platform::menu_bar::{BarItem, BarMenu},
    theme::{self, Tokens, layout, mnemonic::Label},
};

/// The space left and right of a title's words.
const TITLE_PADDING: f32 = 10.0;
/// The window's padding round its content (`app/view.rs`), which the layer repeats.
const WINDOW_PADDING: f32 = 8.0;

fn message(message: MenuBarMsg) -> Message {
    Message::Palette(PaletteMsg::MenuBar(message))
}

/// The bar above the drive bar, while it is drawn and shown.
pub(in crate::app) fn bar<'a>(
    app: &'a App,
    tokens: &'static Tokens,
) -> Option<Element<'a, Message>> {
    if !app.drawn_bar_shown() {
        return None;
    }
    let bar = &app.dialog_windows.menu_bar;
    let enabled = bar.open.is_some() || !app.dialog_open();
    let open = bar.open.map(|open| open.menu);
    let titles = bar.menus.iter().enumerate().map(|(index, menu)| {
        let face = title(menu, open == Some(index), enabled, tokens);
        if enabled {
            mouse_area(face)
                .on_press(message(MenuBarMsg::Title(index)))
                .interaction(Interaction::Pointer)
                .into()
        } else {
            face
        }
    });
    Some(row(titles).into())
}

/// One title: its label with its access key, filled while its menu is open.
fn title<'a>(
    menu: &'a BarMenu,
    open: bool,
    enabled: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let color = (!enabled).then_some(tokens.text_secondary);
    container(layout::caption(&menu.title, color))
        .padding([0.0, TITLE_PADDING])
        .height(theme::ROW_HEIGHT)
        .align_y(Alignment::Center)
        .style(move |_| theme::row(tokens, open, true, false))
        .into()
}

/// The window with the open menu over it.
pub(in crate::app) fn with_menu<'a>(
    app: &'a App,
    base: Element<'a, Message>,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let bar = &app.dialog_windows.menu_bar;
    let Some(open) = bar.open.filter(|_| app.drawn_bar_shown()) else {
        return base;
    };
    let Some(menu) = bar.menus.get(open.menu) else {
        return base;
    };
    let titles = bar.menus.iter().enumerate().map(|(index, menu)| {
        mouse_area(title(menu, index == open.menu, true, tokens))
            .on_press(message(MenuBarMsg::Title(index)))
            .on_enter(message(MenuBarMsg::HoverTitle(index)))
            .interaction(Interaction::Pointer)
            .into()
    });
    // The card starts where its title does, or ends at the window's edge.
    let before: f32 = bar.menus[..open.menu]
        .iter()
        .map(|menu| popup::caption_width(&menu.title) + 2.0 * TITLE_PADDING)
        .sum();
    let shown = lines(&menu.items, open.opened);
    let columns = Columns::of(shown.iter().filter_map(words));
    let card = popup::pinned(Point::new(before, 0.0), columns.width(), move |width| {
        let columns = columns.within(width);
        let entries = shown
            .iter()
            .map(|line| entry(*line, open.cursor == Some(line.number), columns, tokens));
        popup::card(column(entries), width, tokens).into()
    });
    let layer = column![row(titles), card];
    let close = message(MenuBarMsg::Close);
    let layer = mouse_area(
        container(layer)
            .padding(WINDOW_PADDING)
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .on_press(close.clone())
    .on_right_press(close);
    stack![base, layer].into()
}

/// The words of `line` as the menu draws them, none of a separator: the label without its access
/// key's mark, moved in by its depth, and the key while the menus show keys - a submenu's sign.
fn words<'a>(line: &Line<'a>) -> Option<(Cow<'a, str>, &'a str)> {
    let (text, sign) = match line.item {
        BarItem::Entry { text, .. } => (text, None),
        BarItem::Submenu { text, items } => (text, (!items.is_empty()).then(|| sign(line.open))),
        BarItem::Separator => return None,
    };
    let (label, key) = split(text);
    let shown = Label::parse(label).text;
    let shown = match line.depth {
        0 => shown,
        depth => Cow::Owned(format!("{}{shown}", indent(depth))),
    };
    Some((shown, sign.unwrap_or(key)))
}

/// What stands before the words of a line in `depth` submenus: an em space each.
fn indent(depth: usize) -> String {
    "\u{2003}".repeat(depth)
}

/// The sign at the right of a submenu's title.
fn sign(open: bool) -> &'static str {
    if open { "\u{25BE}" } else { "\u{25B8}" }
}

/// An item's label and its key, which stands after a tab; no key while the menus show none.
fn split(text: &str) -> (&str, &str) {
    let (label, key) = text.split_once('\t').unwrap_or((text, ""));
    (label, if keys::shown() { key } else { "" })
}

/// One line: its label with its access key, its key on the right while the menus show keys, a
/// submenu's sign there; a separator a line, a title without items grey.
fn entry<'a>(
    line: Line<'a>,
    cursor: bool,
    columns: Columns,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let (text, press) = match line.item {
        BarItem::Entry { id, text } => (text, Some(MenuBarMsg::Chosen((*id).to_owned()))),
        BarItem::Submenu { text, items } => (
            text,
            (!items.is_empty()).then_some(MenuBarMsg::Submenu(line.number)),
        ),
        BarItem::Separator => {
            let line = container(Space::new().height(1)).width(Length::Fill);
            return container(line.style(move |_| theme::divider(tokens)))
                .padding([4, 6])
                .into();
        }
    };
    let color = press.is_none().then_some(tokens.text_secondary);
    let (shown, key) = words(&line).unwrap_or_default();
    let label = layout::caption(split(text).0, color);
    let label = if line.depth == 0 {
        label
    } else {
        let before = popup::columns::measured(&indent(line.depth));
        row![Space::new().width(before), label].into()
    };
    let face = columns.row(&shown, label, key, color, tokens);
    let Some(press) = press else {
        return container(face)
            .height(theme::ROW_HEIGHT)
            .align_y(Alignment::Center)
            .into();
    };
    mouse_area(popup::face(face, cursor, tokens))
        .on_press(message(press))
        .on_enter(message(MenuBarMsg::HoverEntry(line.number)))
        .interaction(Interaction::Pointer)
        .into()
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
