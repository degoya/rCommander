//! The looks of what stands over a page or the window: the tabs of a page, the
//! command palette and an edge that is dragged.

use std::time::Duration;

use iced::{
    Background, Border, Color, Padding, Theme,
    widget::{
        button::{Status, Style},
        container,
    },
};
use rcubes::{
    look::{
        self, Focus, PaletteStyle, RowStatus, RowStyle, SignStyle, TabStatus, TabStyle, TabsStyle,
    },
    text::Cut,
};

use super::{field, menu, tip};
use crate::theme::{self, STATUS_SIZE, TEXT_SIZE, Tokens, UI_FONT, fit::TIP_WIDTH};

/// The space between two tabs of a page, and the height of the bar under the chosen one.
const TAB_SPACING: f32 = 2.0;
const TAB_BAR: f32 = 2.0;
/// The words of the button bar.
const SMALL: f32 = 12.0;
/// From an icon of a button bar's menu to the words.
const BAR_MENU_CELL: f32 = 38.0;
/// The command palette's width, and the room over it.
const PALETTE_WIDTH: f32 = 560.0;
const PALETTE_TOP: f32 = 48.0;
/// A row of the palette: a line of text with 4 over and under it.
const PALETTE_ROW: f32 = TEXT_SIZE * 1.3 + 8.0;

/// The tabs over a page, without the line under them: that is as wide as the page, and the ring
/// goes round the tabs alone (`theme::page_tabs`).
pub fn page_tabs(tokens: &'static Tokens) -> look::Tabs {
    let row = move |_: &Theme| TabsStyle {
        line: tokens.stroke,
        place: tokens.accent,
    };
    look::Tabs::new(move |_: &Theme, status| page_tab(tokens, status), row)
        .text(TEXT_SIZE)
        .font(UI_FONT)
        .widest(f32::INFINITY, Cut::End)
        .padding([6, 12])
        .spacing(TAB_SPACING)
        .mark(TAB_BAR)
        .line(0.0)
        .tip(tip(tokens, Duration::ZERO))
        .focus(Focus::Program)
}

/// A tab of a page: the chosen one in the text colour with the accent under it and never filled,
/// the others in `text_secondary` and filled while the pointer is on them.
fn page_tab(tokens: &Tokens, status: TabStatus) -> TabStyle {
    let lit = status.hovered && !status.chosen;
    TabStyle {
        ground: lit.then_some(Background::Color(tokens.cursor_fill_inactive)),
        border: Border::default().rounded(4.0),
        text: if status.chosen {
            tokens.text
        } else {
            tokens.text_secondary
        },
        mark: status.chosen.then_some(tokens.accent),
        ..TabStyle::default()
    }
}

/// The command palette: the dialog's card at the window's top over the dimmed window, a row in the
/// panels' look that acts when the button goes down. The program has the keys, a click beside it
/// does nothing, and the wheel leaves the rows where they are.
pub fn palette(tokens: &'static Tokens) -> look::Palette {
    let style = move |theme: &Theme| PaletteStyle {
        backdrop: match theme::backdrop(tokens).background {
            Some(Background::Color(color)) => color,
            _ => Color::TRANSPARENT,
        },
        card: theme::dialog(tokens),
        quiet: tokens.text_secondary,
        disabled: tokens.text_secondary,
        ..PaletteStyle::of(theme)
    };
    let row = move |_: &Theme, status: RowStatus| {
        let row = theme::row(tokens, status.chosen, true, false);
        RowStyle {
            ground: row.background,
            text: row.text_color,
            border: row.border,
            pill: None,
        }
    };
    look::Palette::new(style, row, field().padding([6, 8]))
        .width(PALETTE_WIDTH)
        .margin(Padding::ZERO.top(PALETTE_TOP))
        .padding(12)
        .spacing(6.0, 6.0)
        .row(PALETTE_ROW, 8.0, 6.0)
        .columns(12.0)
        .text(TEXT_SIZE, UI_FONT)
        .click_beside_stays()
        .still()
        .on_press()
        .focus(Focus::Program)
}

/// The room between two parts, `gap` wide, that is dragged: only the pointer shows it, and it takes
/// no keys.
pub fn edge(gap: f32) -> look::Split {
    look::Split::new(|_: &Theme, _| None)
        .gap(gap)
        .focus(Focus::Program)
}

/// A button of the button bar round an icon of `icon`, `padding` from its edges, in the
/// `style` that hears whether the pointer is on it.
pub fn button(
    icon: f32,
    padding: f32,
    style: impl Fn(bool) -> container::Style + 'static,
) -> look::Button {
    bar_button(move |status| style(matches!(status, Status::Hovered | Status::Pressed)))
        .padding(padding)
        .icon(icon, 2.0)
        .whole_icon()
}

/// The button behind which those are that a bar has no room for.
pub fn more(style: impl Fn() -> container::Style + 'static) -> look::Button {
    bar_button(move |_| style()).padding([2, 7])
}

/// A button that looks as `style` says, in the small text of the bars.
fn bar_button(style: impl Fn(Status) -> container::Style + 'static) -> look::Button {
    look::Button::new(move |_: &Theme, status| {
        let style = style(status);
        Style {
            background: style.background,
            text_color: style.text_color.unwrap_or_default(),
            border: style.border,
            shadow: style.shadow,
            ..Style::default()
        }
    })
    .text(SMALL)
    .font(UI_FONT)
    .focus(Focus::Program)
}

/// The menu of a button bar's items, whose icons are of the bar's size.
pub fn bar_menu(tokens: &'static Tokens, icon: f32) -> look::Menu {
    let cell = BAR_MENU_CELL.max(icon + 6.0);
    menu(tokens)
        .row((icon + 6.0).max(theme::ROW_HEIGHT), 8.0)
        .text(SMALL)
        .icon(icon, cell - icon)
}

/// The line at the window's bottom with its message in `message`, whose whole words show above it
/// where they are cut.
pub fn status(tokens: &'static Tokens, message: Color) -> look::StatusBar {
    let words = look::Sign::new(move |_: &Theme, _| SignStyle {
        sign: Color::TRANSPARENT,
        words: Some(message),
    })
    .text(STATUS_SIZE)
    .font(UI_FONT)
    .no_kerning()
    // The edge and the padding count.
    .tip(tip(tokens, Duration::ZERO).widest(TIP_WIDTH + 12.0));
    look::StatusBar::new(words, |_: &Theme| container::Style::default()).spacing(16.0, [0, 4])
}

#[cfg(test)]
#[path = "bars_tests.rs"]
mod tests;
