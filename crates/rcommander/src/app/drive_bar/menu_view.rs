//! Drawing the open drive menu, rCubes' menu with the lines its scope lists (`menu.rs`): under the
//! button it was opened from, or where it always stood when the keyboard opened it (`place.rs`).
//! An open connection's entry shows the plug and "Connected"; its context menu is this menu too,
//! with "Disconnect" under the connection (RC-110-38).
//!
//! The menu has the keyboard, as Total Commander's Alt+F1 menu and every drawn menu; besides, a
//! drive's letter takes that drive at once, Alt+F1 and Alt+F2 close the menu of their own panel or
//! move to the other panel's, and Shift+F10, the context-menu key and a right click open the context
//! menu of a drive (RC-080-16).
//!
//! The same entries stand as the favorites column left of the panels while it is shown
//! ([`dock`], RC-120-39, from public pull request degoya/rCommander#27 by jheaton141): a card of
//! its own on the panels' look, without the network actions, without a cursor and without the
//! detail column; a click shows the entry in the active panel, and the panel's current drive is
//! marked as its drive button is. The keyboard has these entries in the drive menu (Alt+F1,
//! Alt+F2), with their context menus. With `panels.favorites_places` the column and the menu start
//! with the standard folders (`places.rs`, `favorites.rs`); the column's rows are for the pointer.

use iced::{
    Alignment, Element, Length, Padding, Size,
    mouse::Interaction,
    widget::{Space, column, container, mouse_area, responsive, row, scrollable, stack},
};
use rc_engine::{Drive, DriveGroup, PanelId};
use rc_vfs::BackendId;
use rcubes::{
    float::{Entry, Item, Menu},
    shortcut::Chord,
};

use super::{
    DOCK_SCROLL_ID, DriveMenu, DriveMessage,
    actions::DriveAction,
    favorites::FavoritesMessage,
    menu::{MenuLine, Scope, lines},
    network_view::action_symbol,
    place::{self, Anchor},
    places::Place,
    sections_view::sectioned,
    view::{CONNECTED, SMALL, button_style, display_name, kind_symbol, line_text, small},
};
use crate::{
    app::{App, Message, popup, viewer::FAVORITES_WIDTH},
    i18n::t,
    theme::{self, Tokens, cubes, ellipsis::estimate_width, fit},
};

const MENU_WIDTH: f32 = 360.0;
const MENU_MAX_HEIGHT: f32 = 440.0;
/// Between an entry's words and what it says at its right edge.
const DETAIL_GAP: f32 = 12.0;
/// How far a server in a folder of the column stands in from the folder's heading.
pub(super) const FOLDER_INDENT: f32 = 16.0;

/// `base` with the open drive menu over it.
pub(super) fn menu_layer<'a>(
    app: &'a App,
    base: Element<'a, Message>,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let Some(menu) = &app.drive_bar.menu else {
        return base;
    };
    let anchor = app.drive_bar.anchor;
    // The button is measured in a moment; the menu shows there, not here first.
    if anchor == Anchor::Measuring {
        return base;
    }
    let layer = responsive(move |area| {
        let drives = &app.drive_bar.drives;
        let count = lines(drives, menu).len();
        let at = match anchor {
            Anchor::Under(button) => {
                let size = Size::new(MENU_WIDTH, place::card_height(count, MENU_MAX_HEIGHT));
                place::place(button, size, area)
            }
            _ => place::fixed(menu.panel, Size::new(MENU_WIDTH, MENU_MAX_HEIGHT), area),
        };
        let look = cubes::drive_menu(tokens)
            .heading(SMALL, theme::UI_FONT)
            .width(at.width, at.width)
            .highest(at.height);
        let items = items(
            app,
            menu,
            popup::words_room(count, at.size()) - cubes::DRIVE_SIGN,
        );
        let close = Message::Drive(DriveMessage::CloseMenu);
        let drawn = Menu::new(Space::new(), name(menu.panel), Some(items), close)
            .page(page(menu))
            .look(look);
        popup::at(at.position(), drawn)
    });
    stack![base, layer].into()
}

/// What a screen reader calls the menu of `panel`.
fn name(panel: PanelId) -> &'static str {
    match panel {
        PanelId::Left => t!("keys.drive_menu_left"),
        PanelId::Right => t!("keys.drive_menu_right"),
    }
}

/// The number of `menu`'s page: another panel's and a connection's context menu begin anew.
fn page(menu: &DriveMenu) -> usize {
    let scope = usize::from(matches!(menu.scope, Scope::Connection(_)));
    2 * menu.panel.index() + scope
}

/// The lines of `menu` as the block has them, their words in `room`.
fn items(app: &App, menu: &DriveMenu, room: f32) -> Vec<Item<Message>> {
    let drives = &app.drive_bar.drives;
    let lines = lines(drives, menu);
    if lines.is_empty() {
        return vec![popup::entry(t!("drives.menu_empty"), None).into()];
    }
    // Each entry has them: a key belongs to the one the keyboard is on.
    let keys = keys(menu, drives, &lines);
    let entry = |entry: Entry<Message>| {
        let keys = keys.iter().cloned();
        Item::from(keys.fold(entry, |entry, (key, message)| entry.on_key(key, message)))
    };
    lines
        .iter()
        .map(|line| match *line {
            MenuLine::Favorites => Item::Heading(t!("drives.group_favorites").to_owned()),
            MenuLine::Place(place) => entry(place_entry(&menu.places[place], menu.panel, room)),
            MenuLine::Group(group) => Item::Heading(group_title(group).to_owned()),
            MenuLine::Folder(folder) => Item::Heading(popup::short(&folder_title(folder), room)),
            MenuLine::Entry { drive, indent } => {
                let drive = &drives[drive];
                let open = app.drive_bar.is_open(&drive.id);
                entry(drive_entry(menu, drive, indent, open, room))
            }
            MenuLine::Disconnect(drive) => {
                let end = DriveMessage::Disconnect(menu.panel, drives[drive].id.clone());
                let words = t!("drives.action_disconnect");
                entry(popup::entry(words, Some(Message::Drive(end))).icon(cubes::sign('\u{23cf}')))
            }
            MenuLine::Actions => Item::Heading(t!("drives.group_network").to_owned()),
            MenuLine::Action(action) => entry(action_entry(action, menu.panel)),
        })
        .collect()
}

/// The keys that work on every entry of `menu`: the letters of the listed drives, and Alt+F1 and
/// Alt+F2.
fn keys(menu: &DriveMenu, drives: &[Drive], lines: &[MenuLine]) -> Vec<(Chord, Message)> {
    let letters = lines.iter().filter_map(|line| match line {
        MenuLine::Entry { drive, .. } => letter(&drives[*drive]),
        _ => None,
    });
    let letters = letters.flat_map(|(letter, id)| {
        let pick = Message::Drive(DriveMessage::Pick(menu.panel, id.to_owned()));
        [letter.to_string(), format!("Shift+{letter}")].map(|key| (key, pick.clone()))
    });
    let panels = [(PanelId::Left, "Alt+F1"), (PanelId::Right, "Alt+F2")];
    let panels = panels.map(|(panel, key)| {
        let message = if panel == menu.panel {
            DriveMessage::CloseMenu
        } else {
            DriveMessage::Switch(panel)
        };
        (key.to_owned(), Message::Drive(message))
    });
    letters
        .chain(panels)
        .filter_map(|(key, message)| Some((key.parse().ok()?, message)))
        .collect()
}

/// The letter and the id of `drive` when it is a drive with a letter.
fn letter(drive: &Drive) -> Option<(char, &str)> {
    let mut signs = drive.id.chars();
    let letter = signs.next().filter(char::is_ascii_alphabetic)?;
    let is_drive = drive.group == DriveGroup::Drives && signs.as_str() == ":";
    is_drive.then_some((letter.to_ascii_uppercase(), drive.id.as_str()))
}

/// A drive: its symbol and name, and at the right edge what it holds or that it is connected,
/// which keeps its room; a server in a folder stands in under the folder's heading.
fn drive_entry(
    menu: &DriveMenu,
    drive: &Drive,
    indent: bool,
    open: bool,
    room: f32,
) -> Entry<Message> {
    let (symbol, info) = if open {
        (CONNECTED, t!("drives.connected").to_owned())
    } else {
        (kind_symbol(drive.kind), line_text(drive))
    };
    let inward = if indent { FOLDER_INDENT } else { 0.0 };
    let detail = if info.is_empty() {
        0.0
    } else {
        DETAIL_GAP + estimate_width(&info, theme::TEXT_SIZE)
    };
    let name = popup::short(&display_name(drive), room - inward - detail);
    let pick = DriveMessage::Pick(menu.panel, drive.id.clone());
    let mut entry = with_symbol(popup::entry(&name, Some(Message::Drive(pick))), symbol)
        .inward(usize::from(indent))
        .detail(info)
        .detail_right();
    if menu.current.as_ref() == Some(&drive.id) {
        entry = entry.checked(true);
    }
    // A connection's context menu closes on these keys, as a drive's does.
    if matches!(menu.scope, Scope::Connection(_)) {
        return entry;
    }
    let context = Message::Drive(DriveMessage::Context(menu.panel, drive.id.clone()));
    ["Shift+F10", "ContextMenu"]
        .into_iter()
        .filter_map(|key| key.parse().ok())
        .fold(entry, |entry, key| entry.on_key(key, context.clone()))
        .on_right_click(context)
}

/// A standard folder: a click shows it in `panel`.
fn place_entry(place: &Place, panel: PanelId, room: f32) -> Entry<Message> {
    let go = DriveMessage::Favorites(FavoritesMessage::Go(panel, place.path.clone()));
    let name = popup::short(&place.name, room);
    with_symbol(popup::entry(&name, Some(Message::Drive(go))), place.symbol)
}

fn action_entry(action: DriveAction, panel: PanelId) -> Entry<Message> {
    let run = Message::Drive(DriveMessage::Run(panel, action, None));
    popup::entry(action.label(), Some(run)).icon(cubes::sign(action_symbol(action)))
}

fn with_symbol(entry: Entry<Message>, symbol: &str) -> Entry<Message> {
    match symbol.chars().next() {
        Some(symbol) => entry.icon(cubes::sign(symbol)),
        None => entry,
    }
}

/// The favorites column while it stands (RC-120-39): the drive menu's entries for the active
/// panel; `None` while it does not.
pub(in crate::app) fn dock<'a>(
    app: &'a App,
    tokens: &'static Tokens,
) -> Option<Element<'a, Message>> {
    app.dock_shown()
        .favorites
        .then(|| dock_card(app, app.active, tokens))
}

/// The favorites column's card for `panel`: every entry of the drive menu under the headings of
/// its groups and folders.
fn dock_card<'a>(app: &'a App, panel: PanelId, tokens: &'static Tokens) -> Element<'a, Message> {
    let mut items = column_items(app, panel, tokens);
    if items.is_empty() {
        items.push(
            container(small(t!("drives.menu_empty")).color(tokens.text_secondary))
                .padding([6, 10])
                .into(),
        );
    }
    let list = scrollable(column(items).padding(popup::PADDING)).id(DOCK_SCROLL_ID);
    container(list)
        .padding(1)
        .width(FAVORITES_WIDTH)
        .height(Length::Fill)
        .clip(true)
        .style(move |_| theme::panel(tokens, false))
        .into()
}

/// The rows of the favorites column for `panel`: the sections with `panels.favorites_sections`,
/// else the drive menu's groups.
pub(super) fn column_items<'a>(
    app: &'a App,
    panel: PanelId,
    tokens: &'static Tokens,
) -> Vec<Element<'a, Message>> {
    if app.drive_bar.favorites.sections() {
        return sectioned(app, panel, tokens);
    }
    let drives = &app.drive_bar.drives;
    // The whole list without the network actions.
    let menu = DriveMenu {
        panel,
        current: None,
        actions: Vec::new(),
        places: app.drive_bar.favorites.places().to_vec(),
        scope: Scope::All,
    };
    let current = app.current_drive(panel).map(|drive| drive.id.as_str());
    lines(drives, &menu)
        .into_iter()
        .filter_map(|line| match line {
            MenuLine::Favorites => Some(heading(t!("drives.group_favorites"), tokens)),
            MenuLine::Place(place) => {
                let place = &app.drive_bar.favorites.places()[place];
                Some(place_row(app, panel, place, tokens))
            }
            MenuLine::Group(group) => Some(group_header(group, tokens)),
            MenuLine::Folder(folder) => Some(folder_header(folder, tokens)),
            MenuLine::Entry { drive, indent } => {
                let drive = &drives[drive];
                let open = app.drive_bar.is_open(&drive.id);
                let shown = current == Some(drive.id.as_str());
                Some(dock_row(drive, panel, indent, open, shown, tokens))
            }
            // The whole list without actions has neither actions nor "Disconnect".
            MenuLine::Actions | MenuLine::Action(_) | MenuLine::Disconnect(_) => None,
        })
        .collect()
}

fn group_header<'a>(group: DriveGroup, tokens: &'static Tokens) -> Element<'a, Message> {
    heading(group_title(group), tokens)
}

fn group_title(group: DriveGroup) -> &'static str {
    match group {
        DriveGroup::Drives => t!("drives.group_drives"),
        DriveGroup::Devices => t!("drives.group_devices"),
        DriveGroup::Wsl => t!("drives.group_wsl"),
        DriveGroup::Servers => t!("drives.group_servers"),
        DriveGroup::Plugins => t!("drives.group_plugins"),
    }
}

/// The heading over a folder's servers: its path (`Work / Staging`).
fn folder_title(folder: &[String]) -> String {
    format!("\u{1f4c1} {}", folder.join(" / "))
}

pub(super) fn heading<'a>(title: &'a str, tokens: &'static Tokens) -> Element<'a, Message> {
    container(small(title).color(tokens.text_secondary))
        .padding([4, 8])
        .into()
}

/// A folder's servers in the column stand indented under its path (`Work / Staging`), which lines
/// up with the group headings.
fn folder_header<'a>(folder: &[String], tokens: &'static Tokens) -> Element<'a, Message> {
    container(fit::name_line(
        folder_title(folder),
        SMALL,
        Some(tokens.text_secondary),
        tokens,
    ))
    .padding([4, 8])
    .into()
}

/// A drive's line in the column: its symbol and name; a server in a folder stands indented under
/// the folder's heading.
fn entry_line<'a>(
    drive: &'a Drive,
    indent: bool,
    open: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let symbol = if open {
        CONNECTED
    } else {
        kind_symbol(drive.kind)
    };
    row![
        fit::line(symbol).width(22),
        fit::name_line(display_name(drive), theme::TEXT_SIZE, None, tokens),
    ]
    .spacing(6)
    .padding(Padding::from([0, 8]).left(if indent { 8.0 + FOLDER_INDENT } else { 8.0 }))
    .align_y(Alignment::Center)
    .into()
}

/// A drive's row in the favorites column: a click shows it in `panel`, the active one; the
/// panel's current drive (`current`) is marked as its drive button is.
fn dock_row<'a>(
    drive: &'a Drive,
    panel: PanelId,
    indent: bool,
    open: bool,
    current: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let line = entry_line(drive, indent, open, tokens);
    dock_button(line, dock_pick(panel, drive), current, tokens)
}

/// A row of the favorites column: `line` marked as `current`, a click sending `press`.
pub(super) fn dock_button<'a>(
    line: Element<'a, Message>,
    press: Message,
    current: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let face = container(line)
        .height(theme::ROW_HEIGHT)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .clip(true)
        .style(move |_| {
            if current {
                button_style(tokens, true)
            } else {
                theme::row(tokens, false, true, false)
            }
        });
    // focus-ring: pointer only (the drive menu, Alt+F1 and Alt+F2, has them for the keyboard)
    mouse_area(face)
        .on_press(press)
        .interaction(Interaction::Pointer)
        .into()
}

/// A standard folder's row in the favorites column: a click shows it in `panel`; the folder the
/// panel shows is marked.
pub(super) fn place_row<'a>(
    app: &App,
    panel: PanelId,
    place: &'a Place,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let here = &app.pane(panel).state.path;
    let current = here.backend == BackendId::Local && here.path == place.path;
    let press = Message::Drive(DriveMessage::Favorites(FavoritesMessage::Go(
        panel,
        place.path.clone(),
    )));
    dock_button(place_line(place, tokens), press, current, tokens)
}

/// A standard folder's symbol and name.
fn place_line<'a>(place: &'a Place, tokens: &'static Tokens) -> Element<'a, Message> {
    row![
        fit::line(place.symbol).width(22),
        fit::name_line(place.name.as_str(), theme::TEXT_SIZE, None, tokens),
    ]
    .spacing(6)
    .padding([0, 8])
    .align_y(Alignment::Center)
    .into()
}

/// What a click on `drive` in the favorites column sends: the drive shown in `panel`.
pub(super) fn dock_pick(panel: PanelId, drive: &Drive) -> Message {
    Message::Drive(DriveMessage::Pick(panel, drive.id.clone()))
}

#[cfg(test)]
#[path = "menu_view_tests.rs"]
mod tests;
