//! Drawing the open drive menu: a card under the button it was opened from, or where it always
//! stood when the keyboard opened it (`place.rs`), with the lines its scope lists (`menu.rs`). An
//! open connection's row shows the plug and "Connected"; its context menu is this card too, with
//! "Disconnect" under the connection (RC-110-38).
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
    widget::{column, container, mouse_area, row, scrollable, stack},
};
use rc_engine::{Drive, DriveGroup, PanelId};
use rc_vfs::BackendId;

use super::{
    DOCK_SCROLL_ID, DriveMenu, DriveMessage, MENU_SCROLL_ID,
    favorites::FavoritesMessage,
    menu::{MenuLine, Scope, lines},
    network_view,
    place::{self, Anchor},
    places::Place,
    sections_view::sectioned,
    view::{CONNECTED, SMALL, button_style, display_name, kind_symbol, line_text, small},
};
use crate::{
    app::{App, Message, popup, viewer::FAVORITES_WIDTH},
    i18n::t,
    theme::{self, Tokens, fit},
};

const MENU_WIDTH: f32 = 360.0;
const MENU_MAX_HEIGHT: f32 = 440.0;
/// How far a server in a folder of the menu stands in from the folder's heading.
pub(super) const FOLDER_INDENT: f32 = 16.0;

/// `base` with the open drive menu over it, a click beside the menu closing it.
pub(super) fn menu_layer<'a>(
    app: &'a App,
    base: Element<'a, Message>,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let Some(menu) = &app.drive_bar.menu else {
        return base;
    };
    let layer = match app.drive_bar.anchor {
        // The button is measured in a moment; the card shows there, not here first.
        Anchor::Measuring => return base,
        Anchor::Under(button) => {
            let count = lines(&app.drive_bar.drives, menu).len();
            let size = Size::new(MENU_WIDTH, place::card_height(count, MENU_MAX_HEIGHT));
            place::layer(button, size, move |at| {
                menu_card(app, menu, at.size(), tokens)
            })
        }
        Anchor::Fixed => {
            let size = Size::new(MENU_WIDTH, MENU_MAX_HEIGHT);
            place::fixed(menu.panel, menu_card(app, menu, size, tokens))
        }
    };
    stack![base, layer].into()
}

fn menu_card<'a>(
    app: &'a App,
    menu: &'a DriveMenu,
    size: Size,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let drives = &app.drive_bar.drives;
    let mut items: Vec<Element<'a, Message>> = lines(drives, menu)
        .into_iter()
        .map(|line| match line {
            MenuLine::Favorites => heading(t!("drives.group_favorites"), tokens),
            MenuLine::Place { stop, place } => {
                let place = &menu.places[place];
                place_menu_row(place, menu.panel, stop == menu.cursor, tokens)
            }
            MenuLine::Group(group) => group_header(group, tokens),
            MenuLine::Folder(folder) => folder_header(folder, tokens),
            MenuLine::Entry {
                stop,
                drive,
                indent,
            } => menu_row(
                &drives[drive],
                menu.panel,
                stop == menu.cursor,
                indent,
                app.drive_bar.is_open(&drives[drive].id),
                tokens,
            ),
            MenuLine::Disconnect { stop, drive } => {
                disconnect_row(&drives[drive], menu.panel, stop == menu.cursor, tokens)
            }
            MenuLine::Actions => {
                container(small(t!("drives.group_network")).color(tokens.text_secondary))
                    .padding([4, 8])
                    .into()
            }
            MenuLine::Action(stop, action) => {
                network_view::action_row(action, menu.panel, None, stop == menu.cursor, tokens)
            }
        })
        .collect();
    if items.is_empty() {
        items.push(
            container(small(t!("drives.menu_empty")).color(tokens.text_secondary))
                .padding([6, 10])
                .into(),
        );
    }
    popup::card(
        scrollable(column(items)).id(MENU_SCROLL_ID),
        size.width,
        tokens,
    )
    .max_height(size.height)
    .into()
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
    // The whole list without the network actions; the column draws no cursor.
    let menu = DriveMenu {
        panel,
        cursor: 0,
        actions: Vec::new(),
        places: app.drive_bar.favorites.places().to_vec(),
        scope: Scope::All,
    };
    let current = app.current_drive(panel).map(|drive| drive.id.as_str());
    lines(drives, &menu)
        .into_iter()
        .filter_map(|line| match line {
            MenuLine::Favorites => Some(heading(t!("drives.group_favorites"), tokens)),
            MenuLine::Place { place, .. } => {
                let place = &app.drive_bar.favorites.places()[place];
                Some(place_row(app, panel, place, tokens))
            }
            MenuLine::Group(group) => Some(group_header(group, tokens)),
            MenuLine::Folder(folder) => Some(folder_header(folder, tokens)),
            MenuLine::Entry { drive, indent, .. } => {
                let drive = &drives[drive];
                let open = app.drive_bar.is_open(&drive.id);
                let shown = current == Some(drive.id.as_str());
                Some(dock_row(drive, panel, indent, open, shown, tokens))
            }
            // The whole list without actions has neither actions nor "Disconnect".
            MenuLine::Actions | MenuLine::Action(..) | MenuLine::Disconnect { .. } => None,
        })
        .collect()
}

fn group_header<'a>(group: DriveGroup, tokens: &'static Tokens) -> Element<'a, Message> {
    let title = match group {
        DriveGroup::Drives => t!("drives.group_drives"),
        DriveGroup::Devices => t!("drives.group_devices"),
        DriveGroup::Wsl => t!("drives.group_wsl"),
        DriveGroup::Servers => t!("drives.group_servers"),
        DriveGroup::Plugins => t!("drives.group_plugins"),
    };
    heading(title, tokens)
}

pub(super) fn heading<'a>(title: &'a str, tokens: &'static Tokens) -> Element<'a, Message> {
    container(small(title).color(tokens.text_secondary))
        .padding([4, 8])
        .into()
}

/// A folder's servers in the menu stand indented under its path (`Work / Staging`), which lines
/// up with the group headings.
fn folder_header<'a>(folder: &[String], tokens: &'static Tokens) -> Element<'a, Message> {
    let title = format!("\u{1f4c1} {}", folder.join(" / "));
    container(fit::name_line(
        title,
        SMALL,
        Some(tokens.text_secondary),
        tokens,
    ))
    .padding([4, 8])
    .into()
}

/// A drive's line: its symbol and name, and in the menu (`detail`) what it holds or that it is
/// connected, which keeps its room - a long name is shortened beside it; a server in a folder
/// stands indented under the folder's heading.
fn entry_line<'a>(
    drive: &'a Drive,
    indent: bool,
    open: bool,
    detail: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let symbol = if open {
        CONNECTED
    } else {
        kind_symbol(drive.kind)
    };
    let mut line = row![
        fit::line(symbol).width(22),
        fit::name_line(display_name(drive), theme::TEXT_SIZE, None, tokens),
    ];
    if detail {
        let info = if open {
            t!("drives.connected").to_owned()
        } else {
            line_text(drive)
        };
        line = line.push(fit::line(info).color(tokens.text_secondary));
    }
    line.spacing(6)
        .padding(Padding::from([0, 8]).left(if indent { 8.0 + FOLDER_INDENT } else { 8.0 }))
        .align_y(Alignment::Center)
        .into()
}

fn menu_row<'a>(
    drive: &'a Drive,
    panel: PanelId,
    cursor: bool,
    indent: bool,
    open: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let face = container(entry_line(drive, indent, open, true, tokens))
        .height(theme::ROW_HEIGHT)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .clip(true)
        .style(move |_| theme::row(tokens, cursor, true, false));
    // focus-ring: pointer only (a row of the menu, which the keyboard runs as one list)
    mouse_area(face)
        .on_press(Message::Drive(DriveMessage::Pick(panel, drive.id.clone())))
        .on_right_press(Message::Drive(DriveMessage::Context(
            panel,
            drive.id.clone(),
        )))
        .interaction(Interaction::Pointer)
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
    let line = entry_line(drive, indent, open, false, tokens);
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

/// A standard folder's row in the drive menu, the cursor's marked.
fn place_menu_row<'a>(
    place: &'a Place,
    panel: PanelId,
    cursor: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let face = container(place_line(place, tokens))
        .height(theme::ROW_HEIGHT)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .clip(true)
        .style(move |_| theme::row(tokens, cursor, true, false));
    // focus-ring: pointer only (a row of the menu, which the keyboard runs as one list)
    mouse_area(face)
        .on_press(Message::Drive(DriveMessage::Favorites(
            FavoritesMessage::Go(panel, place.path.clone()),
        )))
        .interaction(Interaction::Pointer)
        .into()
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

/// "Disconnect" under an open connection in its context menu: its session ends.
fn disconnect_row<'a>(
    drive: &'a Drive,
    panel: PanelId,
    cursor: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let line = row![
        fit::line("\u{23cf}").width(22),
        fit::line(t!("drives.action_disconnect")).width(Length::Fill),
    ]
    .spacing(6)
    .padding([0, 8])
    .align_y(Alignment::Center);
    let face = container(line)
        .height(theme::ROW_HEIGHT)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .clip(true)
        .style(move |_| theme::row(tokens, cursor, true, false));
    // focus-ring: pointer only (a row of the menu, which the keyboard runs as one list)
    mouse_area(face)
        .on_press(Message::Drive(DriveMessage::Disconnect(
            panel,
            drive.id.clone(),
        )))
        .interaction(Interaction::Pointer)
        .into()
}

#[cfg(test)]
#[path = "menu_view_tests.rs"]
mod tests;
