//! The breadcrumb path bar (`panels.path_breadcrumbs`): a panel's folders as buttons
//! separated by `›`, and under them the folder's item count and the volume's free space. A click
//! on a folder goes there, a click on the empty rest of the row opens the path prompt. A path too
//! long for the panel is cut at its start by `…`, which goes to the nearest folder that was cut,
//! and its last name is shortened in the middle. The folder buttons are pointer-only. The
//! buttons are measured in the list's font, the info line in the interface font.

use std::path::PathBuf;

use iced::{
    Element, Length,
    mouse::Interaction,
    widget::{Space, container, mouse_area, responsive, row, text},
};
use rc_engine::PanelId;

use crate::{
    app::{Message, drive_bar::SMALL},
    format,
    i18n::t,
    theme::{
        self, Tokens,
        ellipsis::{ELLIPSIS, estimate_width, middle_ellipsis},
        fonts::AreaFont,
    },
};

/// The room left and right of a folder's name inside its button: the path prompt's field has
/// the same in this header (`docs/design.md`: spacing in steps of 2 px).
const BUTTON_PAD: f32 = 4.0;
/// The room left and right of a separator: no theme token is this small.
const SEPARATOR_GAP: f32 = 2.0;
/// The room between the folders and the info line under them: the queue rows' spacing.
pub(super) const LINE_GAP: f32 = 2.0;
/// What stands between two folders.
const SEPARATOR: &str = "\u{203a}";

/// One button of the bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Cell {
    /// A folder by its name, possibly shortened, with the directory a click goes to.
    Folder { label: String, target: PathBuf },
    /// `…` for the folders cut off at the start, with the nearest one of them.
    Cut { target: PathBuf },
}

/// What the info line says of a panel's folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Info {
    /// The entries the panel lists, the `..` row not among them.
    pub items: usize,
    /// The listing is still arriving: `items` is what came so far.
    pub reading: bool,
    /// The tab is not connected yet (RC-130-14): nothing was read.
    pub unconnected: bool,
    /// The free bytes of the folder's volume.
    pub free: Option<u64>,
}

fn button_width(label: &str, font: AreaFont) -> f32 {
    font.width(label) + 2.0 * BUTTON_PAD
}

fn separator_width(font: AreaFont) -> f32 {
    font.width(SEPARATOR) + 2.0 * SEPARATOR_GAP
}

/// The buttons of `crumbs` in `width` in the list font `font`: all of them when they fit.
/// Otherwise the start is cut by `…`, as few folders as it takes, and when even the last folder
/// alone does not fit beside it, its name is shortened in the middle.
pub(super) fn fit(crumbs: &[(String, PathBuf)], width: f32, font: AreaFont) -> Vec<Cell> {
    let folder = |(label, target): &(String, PathBuf)| Cell::Folder {
        label: label.clone(),
        target: target.clone(),
    };
    let widths: Vec<f32> = crumbs
        .iter()
        .map(|(label, _)| button_width(label, font))
        .collect();
    let separator = separator_width(font);
    // The width of the buttons from `first` on, with the separators between them.
    let from = |first: usize| {
        widths[first..].iter().sum::<f32>() + separator * (widths.len() - first - 1) as f32
    };
    let Some(last) = crumbs.last() else {
        return Vec::new();
    };
    if from(0) <= width {
        return crumbs.iter().map(folder).collect();
    }
    let cut = button_width(ELLIPSIS, font) + separator;
    let start = (1..crumbs.len()).find(|&first| cut + from(first) <= width);
    let Some(first) = start else {
        let cut_off = crumbs.len() > 1;
        let room = width - 2.0 * BUTTON_PAD - if cut_off { cut } else { 0.0 };
        let label = font.shorten(&last.0, room);
        let mut cells = Vec::new();
        if let [.., (_, nearest), _] = crumbs {
            cells.push(Cell::Cut {
                target: nearest.clone(),
            });
        }
        cells.push(Cell::Folder {
            label: label.into_owned(),
            target: last.1.clone(),
        });
        return cells;
    };
    let mut cells = vec![Cell::Cut {
        target: crumbs[first - 1].1.clone(),
    }];
    cells.extend(crumbs[first..].iter().map(folder));
    cells
}

/// The buttons of `crumbs` fitted to `width`, each as its label and what a click on it sends,
/// and the message of a click on the empty rest of the row.
pub(super) fn buttons(
    crumbs: &[(String, PathBuf)],
    width: f32,
    font: AreaFont,
    side: PanelId,
) -> (Vec<(String, Message)>, Message) {
    let cells = fit(crumbs, width, font)
        .into_iter()
        .map(|cell| {
            let (label, target) = match cell {
                Cell::Folder { label, target } => (label, target),
                Cell::Cut { target } => (ELLIPSIS.to_owned(), target),
            };
            (label, Message::PathSegment(side, target))
        })
        .collect();
    (cells, Message::EditPath(side))
}

/// The line under the folders: "6 items, 15 GiB available", or the count alone when that is
/// wider than `width`, shortened in the middle when even it is; while the listing arrives, the
/// panel's "Reading the folder" count instead.
pub(super) fn info_line(info: Info, width: f32, size: f32) -> String {
    let items = format::count(info.items as u64);
    let count = if info.unconnected {
        t!("panel.not_connected").to_owned()
    } else if info.reading {
        t!("panel.reading", count = items)
    } else {
        t!("path_bar.items", count = items)
    };
    let full = match info.free {
        Some(bytes) if !info.reading && !info.unconnected => t!(
            "path_bar.items_free",
            items = count,
            free = format::size(bytes)
        ),
        _ => count.clone(),
    };
    if estimate_width(&full, size) <= width {
        full
    } else {
        middle_ellipsis(&count, width, size).into_owned()
    }
}

/// The row of folder buttons of `side` for the folders `crumbs`, fitted to the room it is given.
pub(super) fn folders(
    crumbs: Vec<(String, PathBuf)>,
    side: PanelId,
    active: bool,
    tokens: &'static Tokens,
) -> Element<'static, Message> {
    responsive(move |room| {
        let list = theme::fonts::list();
        let (font, color) = super::look(list, active, tokens);
        let (cells, filler) = buttons(&crumbs, room.width, list, side);
        let mut parts: Vec<Element<'static, Message>> = Vec::new();
        for (index, (label, press)) in cells.into_iter().enumerate() {
            if index > 0 {
                parts.push(
                    container(super::line(
                        SEPARATOR.to_owned(),
                        list.size,
                        font,
                        tokens.text_secondary,
                    ))
                    .padding([0.0, SEPARATOR_GAP])
                    .into(),
                );
            }
            parts.push(
                mouse_area(
                    container(super::line(label, list.size, font, color))
                        .padding([0.0, BUTTON_PAD]),
                )
                .interaction(Interaction::Pointer)
                .on_press(press)
                .into(),
            );
        }
        parts.push(
            mouse_area(Space::new().width(Length::Fill).height(list.size))
                .on_press(filler)
                .into(),
        );
        row(parts).into()
    })
    .width(Length::Fill)
    .height(Length::Shrink)
    .into()
}

/// The info line of `info` in the room it is given.
pub(super) fn info(info: Info, tokens: &'static Tokens) -> Element<'static, Message> {
    responsive(move |room| {
        text(info_line(info, room.width, SMALL))
            .size(SMALL)
            .font(theme::UI_FONT)
            .color(tokens.text_secondary)
            .wrapping(text::Wrapping::None)
            .into()
    })
    .width(Length::Fill)
    .height(Length::Shrink)
    .into()
}

#[cfg(test)]
#[path = "crumbs_tests.rs"]
mod tests;
