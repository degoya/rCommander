//! The favorites column in sections (`panels.favorites_sections`): Favorites (the standard folders
//! when `panels.favorites_places` is on), Devices, Connections and Shares by server, in the order
//! kept (`arrangement.rs`), each under a heading that folds it or, held, moves it (`reorder.rs`).
//! The rows keep the column's look (`menu_view::dock_button`); a share shows its free space at
//! the right, and a server's row only names the server. The rows are for the pointer, as the
//! drive rows are; the drive menu (Alt+F1, Alt+F2) has the entries for the keyboard. Where
//! the platform maps network drives, a share has a disconnect button at the right: on Windows it
//! opens the drive menu's disconnect dialog on that share, elsewhere it runs the dialog's command
//! at once (`share_button.rs`).

use iced::{
    Alignment, Background, Element, Length, Padding,
    mouse::Interaction,
    widget::{container, mouse_area, row},
};
use rc_engine::{Drive, DriveKind, PanelId};

use super::{
    DriveMessage,
    arrangement::SectionId,
    favorites::FavoritesMessage,
    menu_view::{FOLDER_INDENT, dock_button, dock_pick, place_row},
    reorder::Mark,
    sections::{self, Host, Named, free_text},
    view::{CONNECTED, FOLDER_ARROW, kind_symbol, line_text, small, tooltip_text, with_tooltip},
};
use crate::{
    app::{App, Message},
    i18n::t,
    theme::{self, Tokens, fit},
};

/// The column in sections, in the order kept: each section is its heading, which folds it, and
/// its rows unless it is folded; a section with nothing to list has neither.
pub(super) fn sectioned<'a>(
    app: &'a App,
    panel: PanelId,
    tokens: &'static Tokens,
) -> Vec<Element<'a, Message>> {
    let found = sections::build(&app.drive_bar.drives);
    let current = app.current_drive(panel).map(|drive| drive.id.as_str());
    let places = app.drive_bar.favorites.places();
    let mut items = Vec::new();
    for id in app.drive_bar.favorites.arrangement.order() {
        let (title, rows): (&str, Vec<Element<'a, Message>>) = match id {
            SectionId::Favorites => (
                t!("drives.group_favorites"),
                places
                    .iter()
                    .map(|place| place_row(app, panel, place, tokens))
                    .collect(),
            ),
            SectionId::Devices => (
                t!("drives.section_devices"),
                found
                    .devices
                    .iter()
                    .map(|Named { drive, name }| {
                        let mut face = Face::new(kind_symbol(drive.kind), name.clone());
                        face.tip = tooltip_text(drive);
                        face.pick(panel, drive, current).row(tokens)
                    })
                    .collect(),
            ),
            SectionId::Connections => (
                t!("drives.section_connections"),
                found
                    .connections
                    .iter()
                    .map(|drive| connection_row(app, drive, panel, current, tokens))
                    .collect(),
            ),
            SectionId::Shares => (
                t!("drives.section_shares"),
                found
                    .hosts
                    .iter()
                    .flat_map(|host| host_rows(app, host, panel, current, tokens))
                    .collect(),
            ),
        };
        if rows.is_empty() {
            continue;
        }
        let favorites = &app.drive_bar.favorites;
        let open = favorites.arrangement.is_open(*id);
        items.push(fold_header(*id, title, !open, favorites.mark(*id), tokens));
        if open {
            items.extend(rows);
        }
    }
    items
}

/// A heading that folds the rows under it: a chevron, open or folded, before the title. Pressed
/// and held, it is dragged to another heading's place.
fn fold_header<'a>(
    id: SectionId,
    title: &'a str,
    folded: bool,
    mark: Mark,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let chevron = if folded { "\u{25b8}" } else { FOLDER_ARROW };
    let colour = match mark {
        Mark::Plain => tokens.text_secondary,
        Mark::Lifted | Mark::Target => tokens.accent_text,
    };
    let label = container(small(format!("{chevron} {title}")).color(colour))
        .width(Length::Fill)
        .padding([4, 8])
        .style(move |_| container::Style {
            background: (mark == Mark::Target).then_some(Background::Color(tokens.selected_fill)),
            ..container::Style::default()
        });
    let interaction = if mark == Mark::Plain {
        Interaction::Pointer
    } else {
        Interaction::Grabbing
    };
    let message = |message| Message::Drive(DriveMessage::Favorites(message));
    // focus-ring: pointer only (the drive menu, Alt+F1 and Alt+F2, has the entries for the keyboard)
    mouse_area(label)
        .on_press(message(FavoritesMessage::HeadPress(id)))
        // A click quicker than the pointer's subscription still ends here.
        .on_release(message(FavoritesMessage::HeadReleased))
        .on_enter(message(FavoritesMessage::HeadOver(id)))
        .on_exit(message(FavoritesMessage::HeadLeft(id)))
        .interaction(interaction)
        .into()
}

/// A saved server's row: the plug while it is open; its folders are its tooltip.
fn connection_row<'a>(
    app: &App,
    drive: &Drive,
    panel: PanelId,
    current: Option<&str>,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let symbol = if app.drive_bar.is_open(&drive.id) {
        CONNECTED
    } else {
        kind_symbol(drive.kind)
    };
    let mut face = Face::new(symbol, drive.label.clone());
    face.tip = drive.folder.join(" / ");
    face.pick(panel, drive, current).row(tokens)
}

/// A server's row, when its remote is known, and a row for each of its shares under it.
fn host_rows<'a>(
    app: &App,
    host: &Host<'_>,
    panel: PanelId,
    current: Option<&str>,
    tokens: &'static Tokens,
) -> Vec<Element<'a, Message>> {
    let mut rows = Vec::new();
    if !host.host.is_empty() {
        let face = Face::new(kind_symbol(DriveKind::Server), host.host.clone());
        rows.push(face.row(tokens));
    }
    rows.extend(
        share_faces(app, host)
            .into_iter()
            .map(|(drive, face)| face.pick(panel, drive, current).row(tokens)),
    );
    rows
}

/// The faces of a server's shares, each with the drive it shows; they have the eject where the
/// platform maps network drives (`app.drive_bar.network`).
fn share_faces<'a>(app: &App, host: &Host<'a>) -> Vec<(&'a Drive, Face)> {
    let indent = if host.host.is_empty() {
        0.0
    } else {
        FOLDER_INDENT
    };
    host.shares
        .iter()
        .map(|Named { drive, name }| {
            (
                *drive,
                share_face(drive, name, indent, app.drive_bar.network),
            )
        })
        .collect()
}

/// The face of a share's row; with `network` (the platform maps network drives) it has the eject.
fn share_face(drive: &Drive, name: &str, indent: f32, network: bool) -> Face {
    let mut face = Face::new(kind_symbol(drive.kind), name.to_owned());
    face.indent = indent;
    face.info = free_text(drive);
    face.tip = line_text(drive);
    face.eject = network.then(|| drive.id.clone());
    face
}

/// What a row of the sectioned column shows and does.
struct Face {
    symbol: &'static str,
    name: String,
    /// The free amount, quiet at the right; empty for none.
    info: String,
    /// The full text of the free space, the name's tooltip; empty for none.
    tip: String,
    indent: f32,
    current: bool,
    /// The drive an eject button at the right disconnects; `None` for no button.
    eject: Option<String>,
    /// What a click sends; `None` for a row that only names a server.
    press: Option<Message>,
}

impl Face {
    fn new(symbol: &'static str, name: String) -> Self {
        Self {
            symbol,
            name,
            info: String::new(),
            tip: String::new(),
            indent: 0.0,
            current: false,
            eject: None,
            press: None,
        }
    }

    /// A click shows `drive` in `panel`; the row is marked while it is the panel's `current` one.
    fn pick(mut self, panel: PanelId, drive: &Drive, current: Option<&str>) -> Self {
        self.current = current == Some(drive.id.as_str());
        self.press = Some(dock_pick(panel, drive));
        self
    }

    /// The row: symbol, name, free space and the eject button.
    fn row<'a>(self, tokens: &'static Tokens) -> Element<'a, Message> {
        // A row that only names a server is quiet: a click does nothing there.
        let colour = if self.press.is_some() {
            tokens.text
        } else {
            tokens.text_secondary
        };
        let name: Element<'a, Message> = container(fit::line(self.name).color(colour))
            .width(Length::Fill)
            .clip(true)
            .into();
        let name = if self.tip.is_empty() {
            name
        } else {
            with_tooltip(name, self.tip, tokens)
        };
        let mut line = row![fit::line(self.symbol).width(22), name];
        if !self.info.is_empty() {
            line = line.push(small(self.info).color(tokens.text_secondary));
        }
        if let Some(id) = self.eject {
            // padding 2: no theme token fits; the drive bar's own buttons pad 2 vertically
            // focus-ring: pointer only (the drive menu has Disconnect for the keyboard)
            let eject = mouse_area(container(fit::line("\u{23cf}")).padding(2))
                .on_press(Message::Drive(DriveMessage::Favorites(
                    FavoritesMessage::Eject(id),
                )))
                .interaction(Interaction::Pointer);
            line = line.push(with_tooltip(
                eject.into(),
                t!("network.disconnect").to_owned(),
                tokens,
            ));
        }
        let line = line
            .spacing(6)
            .padding(Padding::from([0, 8]).left(8.0 + self.indent))
            .align_y(Alignment::Center)
            .into();
        match self.press {
            Some(press) => dock_button(line, press, self.current, tokens),
            None => container(line)
                .height(theme::ROW_HEIGHT)
                .width(Length::Fill)
                .align_y(Alignment::Center)
                .clip(true)
                .into(),
        }
    }
}

#[cfg(test)]
#[path = "sections_view_tests.rs"]
mod tests;
