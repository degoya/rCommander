//! Drawing the open popup of the tabs (`popup.rs`) as rCubes' menu: over its panel's half of the
//! window, under the bars. The menu has the keyboard and closes itself; [`TabsMessage::ClosePopup`]
//! comes first, then what the row says.
//!
//! The row shown - the folder, the tab, the session, the view - has a ground of its own, and the
//! keyboard begins on it. In the lists of tabs and sessions Delete closes the row's tab or session
//! (RC-080-16), and Shift+F10 or the context-menu key open a tab's own menu; in the list of tabs
//! Ctrl+Up and Ctrl+Down move the row's tab one place, as dragging it in the tab bar does
//! (RC-010-24). Letters search the history (RC-100-92), and the question of "Close all tabs" takes
//! no click in its first moment: the second one of a double click is no answer.

use iced::{
    Element, Point, Size,
    widget::{Space, responsive, stack},
};
use rc_engine::PanelId;
use rcubes::{
    float::{Entry, Item, Menu},
    shortcut::Chord,
};

use super::{
    TabsMessage,
    popup::{Kind, Popup, PopupAction, PopupRow},
};
use crate::{
    app::{Message, popup},
    i18n::t,
    theme::{
        TEXT_SIZE, Tokens, cubes,
        ellipsis::{estimate_width, visible},
    },
};

/// Where a popup starts below the window's top: under the drive bar, the drive line and the tabs.
const TOP: f32 = 92.0;
/// Its space to the window's other edges.
const SIDE: f32 = 16.0;
const WIDTH: f32 = 420.0;
const MAX_HEIGHT: f32 = 440.0;
/// Between a tab's title and its path.
const GAP: f32 = 12.0;

fn wrap(message: TabsMessage) -> Message {
    Message::Tabs(message)
}

/// `base` with `popup` over it.
pub(super) fn over<'a>(
    base: Element<'a, Message>,
    popup: &'a Popup,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let layer = responsive(move |area| {
        let (at, size) = place(popup.panel, area);
        let look = cubes::place_menu(tokens)
            .width(size.width, size.width)
            .highest(size.height);
        let close = wrap(TabsMessage::ClosePopup);
        let items = Some(items(popup, popup::words_room(popup.rows.len(), size)));
        let menu = Menu::new(Space::new(), name(popup.kind), items, close)
            .page(popup.kind as usize)
            .asks(popup.kind == Kind::CloseAll)
            .look(look);
        let menu = if popup.kind == Kind::History {
            menu.on_type(&popup.typed, |typed| wrap(TabsMessage::Typed(typed)))
        } else {
            menu
        };
        popup::at(at, menu)
    });
    stack![base, layer].into()
}

/// The corner and the most room of a popup of `panel` in a window of `area` size.
fn place(panel: PanelId, area: Size) -> (Point, Size) {
    let half = (area.width - 2.0 * SIDE) / 2.0;
    let x = match panel {
        PanelId::Left => SIDE,
        PanelId::Right => SIDE + half,
    };
    let size = Size::new(
        WIDTH.min(half).max(0.0),
        MAX_HEIGHT.min(area.height - TOP - SIDE).max(0.0),
    );
    (Point::new(x, TOP), size)
}

/// What the menu is called for whoever cannot see it.
fn name(kind: Kind) -> &'static str {
    match kind {
        Kind::History => t!("keys.history.list"),
        Kind::Hotlist => t!("hotlist.dialog_title"),
        Kind::Tab | Kind::Views => t!("keys.panel.context_menu"),
        Kind::CloseAll => t!("tabs.menu_close_all"),
        Kind::Tabs | Kind::Sessions => t!("keys.tab_list"),
    }
}

/// The rows of `popup` as the block has them, their words in `room`.
fn items(popup: &Popup, room: f32) -> Vec<Item<Message>> {
    let rows = popup.shown().into_iter().enumerate();
    rows.map(|(index, row)| item(popup, index, row, room).into())
        .collect()
}

fn item(popup: &Popup, index: usize, row: &PopupRow, room: f32) -> Entry<Message> {
    let press = row.action.clone().map(|action| take(popup.panel, action));
    let (label, detail) = words(popup.kind, row, room);
    let mut entry = popup::entry(&label, press).inward(row.depth);
    if row.current {
        entry = entry.checked(true);
    }
    if let Some(key) = &row.key {
        entry = entry.shortcut(key);
    }
    if !detail.is_empty() {
        entry = entry.detail(detail);
        if popup.kind == Kind::History {
            entry = entry.detail_right();
        }
    }
    keys(popup, index, row)
        .into_iter()
        .filter_map(|(key, message)| Some((key.parse::<Chord>().ok()?, message)))
        .fold(entry, |entry, (key, message)| entry.on_key(key, message))
}

/// The label and the detail of `row`, shortened in the middle where `room` is too narrow: a path
/// keeps its start and its end. A tab's path has at least two thirds of the row.
fn words(kind: Kind, row: &PopupRow, room: f32) -> (String, String) {
    let size = TEXT_SIZE;
    let (label, detail) = (&row.label, visible(&row.detail));
    if detail.is_empty() {
        let key = row
            .key
            .as_deref()
            .map_or(0.0, |key| estimate_width(key, size) + GAP);
        return (popup::short(label, room - key), String::new());
    }
    if kind == Kind::History {
        let own = estimate_width(&detail, size) + GAP;
        return (popup::short(label, room - own), detail.into_owned());
    }
    let wide = estimate_width(&detail, size).min((room - GAP) * 2.0 / 3.0);
    let label = popup::short(label, room - GAP - wide);
    let left = room - GAP - estimate_width(&label, size);
    let detail = popup::short(&detail, left);
    (label, detail)
}

/// What the keyboard does with `row`, at `index` of the rows, besides taking it.
fn keys(popup: &Popup, index: usize, row: &PopupRow) -> Vec<(&'static str, Message)> {
    let panel = popup.panel;
    match row.action {
        Some(PopupAction::SelectTab(tab)) => {
            let menu = wrap(TabsMessage::Menu(panel, tab));
            let last = popup.rows.len().saturating_sub(1);
            let shift = |to| wrap(TabsMessage::Shift(panel, tab, to));
            vec![
                ("Delete", take(panel, PopupAction::CloseTab(tab))),
                ("ContextMenu", menu.clone()),
                ("Shift+F10", menu),
                ("Ctrl+ArrowUp", shift(index.saturating_sub(1))),
                ("Ctrl+ArrowDown", shift((index + 1).min(last))),
            ]
        }
        Some(PopupAction::ShowTerminal(terminal)) => {
            vec![("Delete", take(panel, PopupAction::CloseTerminal(terminal)))]
        }
        // Alt+Down again closes the history, as it opened it.
        _ if popup.kind == Kind::History => {
            vec![("Alt+ArrowDown", wrap(TabsMessage::ClosePopup))]
        }
        _ => Vec::new(),
    }
}

fn take(panel: PanelId, action: PopupAction) -> Message {
    wrap(TabsMessage::Take(panel, action))
}

#[cfg(test)]
#[path = "popup_view_tests.rs"]
mod tests;
