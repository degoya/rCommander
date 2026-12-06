//! Drawing the open drive menu: a card under the button it was opened from, or where it always
//! stood when the keyboard opened it (`place.rs`), with the lines its scope lists (`menu.rs`). An
//! open connection's row shows the plug and "Connected"; its context menu is this card too, with
//! "Disconnect" under the connection (RC-110-38).

use iced::{
    Alignment, Background, Border, Element, Length, Padding, Size,
    mouse::Interaction,
    widget::{column, container, mouse_area, row, scrollable, stack},
};
use rc_engine::{Drive, DriveGroup, PanelId};

use super::{
    DOCK_SCROLL_ID, DriveMenu, DriveMessage, MENU_SCROLL_ID,
    menu::{MenuLine, Scope, lines},
    network_view,
    place::{self, Anchor},
    view::{CONNECTED, card_style, display_name, kind_symbol, line_text, small},
};
use crate::{
    app::{App, Message},
    i18n::t,
    theme::{self, Tokens, fit},
};

const MENU_WIDTH: f32 = 360.0;
const MENU_MAX_HEIGHT: f32 = 440.0;
/// How far a server in a folder of the menu stands in from the folder's heading.
const FOLDER_INDENT: f32 = 16.0;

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
                menu_card(app, menu, at.size(), false, tokens)
            })
        }
        Anchor::Fixed => {
            let size = Size::new(MENU_WIDTH, MENU_MAX_HEIGHT);
            place::fixed(menu.panel, menu_card(app, menu, size, false, tokens))
        }
    };
    stack![base, layer].into()
}

/// The favorites column's width: the drive menu's list, standing beside the panels.
const DOCK_WIDTH: f32 = 240.0;

/// The drive menu's list as a column that stays open, picking into the active panel.
pub(in crate::app) fn dock<'a>(
    app: &'a App,
    tokens: &'static Tokens,
) -> Option<Element<'a, Message>> {
    if !app.viewers.dock.favorites {
        return None;
    }
    let menu = DriveMenu {
        panel: app.active,
        cursor: usize::MAX,
        actions: Vec::new(),
        scope: Scope::All,
    };
    let card = menu_card(app, &menu, Size::new(DOCK_WIDTH, 100_000.0), true, tokens);
    Some(container(card).height(Length::Fill).into())
}

fn menu_card<'a>(
    app: &'a App,
    menu: &DriveMenu,
    size: Size,
    compact: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let drives = &app.drive_bar.drives;
    let current = compact.then(|| app.current_drive(menu.panel).map(|drive| &drive.id));
    let mut items: Vec<Element<'a, Message>> = lines(drives, menu)
        .into_iter()
        .map(|line| match line {
            MenuLine::Group(group) => group_header(group, compact, tokens),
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
                current.map_or(Look::Popup, |current| Look::Dock {
                    current: current == Some(&drives[drive].id),
                }),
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
    let scroll_id = if compact {
        DOCK_SCROLL_ID
    } else {
        MENU_SCROLL_ID
    };
    let card = container(scrollable(column(items).padding(4)).id(scroll_id)).width(size.width);
    // The docked list fills the column's height; the popup is as tall as its lines.
    let card = if compact {
        card.height(Length::Fill)
    } else {
        card.max_height(size.height)
    };
    card.style(move |_| {
        if compact {
            sidebar_style(tokens)
        } else {
            card_style(tokens)
        }
    })
    .into()
}

/// The docked list: flat on the window's tone, a quiet outline, no shadow.
fn sidebar_style(tokens: &Tokens) -> container::Style {
    container::Style {
        background: Some(Background::Color(tokens.window)),
        border: Border::default()
            .rounded(8.0)
            .width(1.0)
            .color(tokens.stroke),
        text_color: Some(tokens.text),
        ..container::Style::default()
    }
}

fn group_header<'a>(
    group: DriveGroup,
    compact: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let title = match group {
        DriveGroup::Drives => t!("drives.group_drives"),
        DriveGroup::Devices => t!("drives.group_devices"),
        DriveGroup::Wsl => t!("drives.group_wsl"),
        DriveGroup::Servers => t!("drives.group_servers"),
    };
    let padding = if compact {
        Padding::from([4, 8]).top(14.0)
    } else {
        Padding::from([4, 8])
    };
    container(small(title).color(tokens.text_secondary))
        .padding(padding)
        .into()
}

/// A folder's servers in the menu stand indented under its path (`Work / Staging`), which lines
/// up with the group headings.
fn folder_header<'a>(folder: &[String], tokens: &'static Tokens) -> Element<'a, Message> {
    let title = format!("\u{1f4c1} {}", folder.join(" / "));
    container(small(title).color(tokens.text_secondary))
        .padding([4, 8])
        .into()
}

/// Where a menu row is drawn: the popup, or the docked list with whether it is the panel's drive.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    Popup,
    Dock { current: bool },
}

fn menu_row<'a>(
    drive: &'a Drive,
    panel: PanelId,
    cursor: bool,
    indent: bool,
    open: bool,
    look: Look,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let compact = look != Look::Popup;
    let current = look == Look::Dock { current: true };
    let (symbol, info) = if open {
        (CONNECTED, t!("drives.connected").to_owned())
    } else {
        (kind_symbol(drive.kind), line_text(drive))
    };
    let symbol = fit::line(symbol).width(22);
    let mut line = row![
        if compact {
            symbol.color(tokens.accent)
        } else {
            symbol
        },
        fit::line(display_name(drive)).width(Length::Fill),
    ];
    if !compact {
        line = line.push(fit::line(info).color(tokens.text_secondary));
    }
    let line = line
        .spacing(6)
        .padding(Padding::from([0, 8]).left(if indent { 8.0 + FOLDER_INDENT } else { 8.0 }))
        .align_y(Alignment::Center);
    let height = if compact {
        theme::ROW_HEIGHT + 6.0
    } else {
        theme::ROW_HEIGHT
    };
    let face = container(line)
        .height(height)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .clip(true)
        .style(move |_| theme::row(tokens, cursor, true, current));
    // focus-ring: pointer only (the popup's keyboard runs its rows as one list; the docked list has none)
    let row = mouse_area(face)
        .on_press(Message::Drive(DriveMessage::Pick(panel, drive.id.clone())))
        .interaction(Interaction::Pointer);
    // The context menu anchors at a drive-bar button, so the docked list leaves it out.
    if compact {
        row.into()
    } else {
        row.on_right_press(Message::Drive(DriveMessage::Context(
            panel,
            drive.id.clone(),
        )))
        .into()
    }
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
