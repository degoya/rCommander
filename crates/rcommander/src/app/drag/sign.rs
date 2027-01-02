//! The sign at the pointer while entries are dragged inside the window (RC-130-110): what letting go
//! does here - copy or move, how many, where to -, or that nothing happens. Shift turns it over at
//! once; the panel that takes the drop has a stronger border, and the status bar names the key.
//!
//! On Windows the system runs the drag of local entries (`drag/own.rs`) and the window stands still
//! meanwhile: there the drop target puts a sign of its own beside the pointer
//! (`platform/windows/drop_target/label.rs`), and this one is for entries of a server.

use iced::{
    Element, Length, Padding, Point, Size,
    alignment::{Horizontal, Vertical},
    widget::{Space, column, container, responsive, row, text},
};
use rc_engine::{PanelId, PanelView};

use super::gesture::Gesture;
use crate::{
    app::{App, Message},
    i18n::t,
    theme::{self, Tokens, ellipsis, fit, icon},
};

/// The widest line of the sign, in logical pixels.
const WIDEST: f32 = 320.0;
/// The room between the pointer and the sign.
const BESIDE: f32 = 18.0;

/// What letting go of the drag does now.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Drop {
    Nothing,
    /// The dialog that opens moves (Shift) or copies, to the folder.
    Dialog {
        moves: bool,
        folder: String,
    },
}

impl App {
    /// Whether a drag from `from` let go on panel `to` opens its dialog: the other panel, with its
    /// file list.
    pub(super) fn takes_drop(&self, from: PanelId, to: Option<PanelId>) -> bool {
        to.is_some_and(|to| to != from && self.pane(to).state.view == PanelView::Files)
    }

    /// What letting go does now; `None` while nothing is dragged inside the window.
    pub(super) fn drop_now(&self) -> Option<Drop> {
        let Gesture::Dragging { panel } = self.drag.gesture else {
            return None;
        };
        let to = self.hovered.filter(|to| self.takes_drop(panel, Some(*to)));
        Some(to.map_or(Drop::Nothing, |to| Drop::Dialog {
            moves: self.modifiers_held().shift,
            folder: self.location_text(&self.pane(to).state.path),
        }))
    }

    /// Whether `side` takes the drag if it is let go now.
    pub(in crate::app) fn takes_drag(&self, side: PanelId) -> bool {
        self.hovered == Some(side) && matches!(self.drop_now(), Some(Drop::Dialog { .. }))
    }

    /// What the status bar says during a drag: what Shift does.
    pub(in crate::app) fn drag_hint(&self) -> Option<&'static str> {
        self.drop_now()?;
        Some(if self.modifiers_held().shift {
            t!("drag.without_shift")
        } else {
            t!("drag.with_shift")
        })
    }

    /// The sign beside the pointer, over the whole window; an empty layer otherwise, so the window
    /// below keeps its widgets' states when a drag begins.
    pub(super) fn drag_sign(&self, tokens: &'static Tokens) -> Element<'_, Message> {
        let Some(drop) = self.drop_now() else {
            return Space::new().into();
        };
        let at = self.drag.at;
        let what = match self.drag.names.as_slice() {
            [name] => t!("drag.sign_entry", name = ellipsis::visible(name)),
            names => t!("drag.sign_entries", count = names.len()),
        };
        responsive(move |window| {
            let sign = container(face(&drop, &what, tokens))
                .padding([6, 10])
                .style(move |_| theme::dialog(tokens));
            let (padding, across, down) = place(at, window);
            container(sign)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(across)
                .align_y(down)
                .padding(padding)
                .into()
        })
        .into()
    }
}

/// The icon and the words of the sign.
fn face<'a>(drop: &Drop, what: &str, tokens: &'static Tokens) -> Element<'a, Message> {
    let line = |words: String| {
        let size = theme::STATUS_SIZE;
        let cut = ellipsis::middle_ellipsis(&words, WIDEST, size).into_owned();
        fit::line(cut).size(size)
    };
    let (glyph, color, words): (_, _, Element<'a, Message>) = match drop {
        Drop::Nothing => (
            icon::Icon::Close,
            tokens.text_secondary,
            column![
                line(what.to_owned()),
                line(t!("drag.sign_nothing").to_owned()).color(tokens.text_secondary)
            ]
            .into(),
        ),
        Drop::Dialog { moves, folder } => {
            let (glyph, does) = if *moves {
                (icon::Icon::Move, t!("drag.sign_move", what = what))
            } else {
                (icon::Icon::Copy, t!("drag.sign_copy", what = what))
            };
            let folder = ellipsis::visible(folder).into_owned();
            let to = line(folder).color(tokens.text_secondary);
            (glyph, tokens.accent_text, column![line(does), to].into())
        }
    };
    let glyph = text(glyph.glyph().to_string())
        .font(icon::FONT)
        .size(icon::SIZE)
        .color(color);
    row![glyph, words]
        .spacing(8)
        .align_y(Vertical::Center)
        .into()
}

/// The sign's room across with its icon and edges, for a line of the [`WIDEST`].
const ACROSS: f32 = WIDEST + 60.0;

/// Where the sign lies for a pointer `at` in a `window`: right below it, and on its other side where
/// the room there is too small and at the window's lower edge, so it never leaves the window.
fn place(at: Point, window: Size) -> (Padding, Horizontal, Vertical) {
    let mut padding = Padding::ZERO;
    let room = at.x + BESIDE + ACROSS <= window.width;
    let across = if room || at.x < window.width / 2.0 {
        padding.left = (at.x + BESIDE).max(0.0);
        Horizontal::Left
    } else {
        padding.right = (window.width - at.x + BESIDE / 2.0).max(0.0);
        Horizontal::Right
    };
    let down = if at.y < window.height * 0.8 {
        padding.top = (at.y + BESIDE).max(0.0);
        Vertical::Top
    } else {
        padding.bottom = (window.height - at.y + BESIDE / 2.0).max(0.0);
        Vertical::Bottom
    };
    (padding, across, down)
}

#[cfg(test)]
#[path = "sign_tests.rs"]
mod tests;
