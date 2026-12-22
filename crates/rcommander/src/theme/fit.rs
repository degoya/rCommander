//! Text that stays in its container (`docs/design.md`, "Text never leaves its container"): one
//! line that never wraps, prose and help lines that wrap, a path shortened in the middle to the
//! width it is given, the one-line cells and rows of a dialog's table and a status line's message
//! cut at its end, each with the whole value in a tooltip.
//!
//! Every text here shows the characters a person cannot see spelled out
//! (`ellipsis::visible_lines`, RC-110-62): a name with a direction override in a dialog reads as
//! it is stored, not turned around.

use std::{borrow::Cow, time::Duration};

use iced::{
    Alignment, Color, Element, Font, Length,
    widget::{Row, Tooltip, container, responsive, text, tooltip},
};

use super::{
    ROW_HEIGHT, TEXT_SIZE, Tokens, UI_FONT, dialog,
    ellipsis::{end_ellipsis_by, estimate_width, middle_ellipsis, visible_lines, visible_text},
    striped_row,
};

/// How wide a tooltip holding a long text gets before it wraps: a status line's whole message
/// (RC-110-17).
pub const TIP_WIDTH: f32 = 420.0;

/// One line at [`TEXT_SIZE`] in the interface font that never wraps: a label, a title, a value.
pub fn line<'a>(content: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(shown(content))
        .size(TEXT_SIZE)
        .font(UI_FONT)
        .wrapping(text::Wrapping::None)
}

/// Prose - an explanation, a note, an error: wraps by word in the width it has, a word wider
/// than the line - a path - between glyphs.
pub fn prose<'a>(content: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(shown(content))
        .size(TEXT_SIZE)
        .font(UI_FONT)
        .wrapping(text::Wrapping::WordOrGlyph)
        .width(Length::Fill)
}

/// A label beside a control, a line of a question: wraps by word, as wide as its content.
pub fn label<'a>(content: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(shown(content)).size(TEXT_SIZE).font(UI_FONT)
}

/// `content` with what cannot be seen spelled out; its line breaks stay. Borrowed stays borrowed
/// and owned stays owned when there is nothing to spell out.
fn shown<'a>(content: impl text::IntoFragment<'a>) -> Cow<'a, str> {
    visible_text(content.into_fragment(), true)
}

/// [`label`] that breaks a word wider than its line between glyphs: a command, an argument, a
/// note with a path in it.
pub fn label_or_glyph<'a>(content: impl text::IntoFragment<'a>) -> text::Text<'a> {
    label(content).wrapping(text::Wrapping::WordOrGlyph)
}

/// A quiet line under a control: [`label`] at 12 in the secondary colour.
pub fn hint<'a>(content: impl text::IntoFragment<'a>, tokens: &Tokens) -> text::Text<'a> {
    label(content).size(12).color(tokens.text_secondary)
}

/// A dialog's keyboard help line: 12 in the secondary colour, wrapping, never cut.
pub fn help_line<'a>(content: impl text::IntoFragment<'a>, tokens: &Tokens) -> text::Text<'a> {
    prose(content).size(12).color(tokens.text_secondary)
}

/// `content` with `full` in a tooltip under it, in the dialog card's look.
pub fn tip<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    full: String,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    tip_after(content, full, Duration::ZERO, tokens)
}

/// [`tip`] once the pointer has rested on `content` for `delay`.
pub fn tip_after<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    full: String,
    delay: Duration,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    Tooltip::new(content, line(full), tooltip::Position::Bottom)
        .gap(4)
        .padding(6)
        .delay(delay)
        .style(move |_| dialog(tokens))
        .into()
}

/// A path or a file name on one line in `color`, as wide as its container lets it be: shortened
/// in the middle when it does not fit, then the whole value in a tooltip.
pub fn path_line<'a, Message: 'a>(
    value: impl Into<String>,
    color: Color,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let value = value.into();
    responsive(move |size| fitted(&value, size.width, TEXT_SIZE, Some(color), tokens))
        .height(Length::Shrink)
        .into()
}

/// [`path_line`] at `size`, in the colour round it without a `color`: a name in a menu's row,
/// which the cursor's row tints.
pub fn name_line<'a, Message: 'a>(
    value: impl Into<String>,
    size: f32,
    color: Option<Color>,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let value = value.into();
    responsive(move |room| fitted(&value, room.width, size, color, tokens))
        .height(Length::Shrink)
        .into()
}

/// A table cell holding a path, a file name or a host: [`path_line`] in a column of `portion`.
pub fn path_cell<'a, Message: 'a>(
    value: impl Into<String>,
    portion: u16,
    secondary: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let value = value.into();
    let color = cell_color(secondary, tokens);
    responsive(move |size| fitted(&value, size.width, TEXT_SIZE, Some(color), tokens))
        .width(Length::FillPortion(portion))
        .height(Length::Shrink)
        .into()
}

/// A table cell of any other value: one line, cut at the column's end, the whole value in a
/// tooltip.
pub fn cell<'a, Message: 'a>(
    value: impl Into<String>,
    portion: u16,
    secondary: bool,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let color = cell_color(secondary, tokens);
    cut(value, UI_FONT, Some(color), portion, tokens)
}

/// `value` on one line in `font` in a column of `portion`, cut at its width; the whole value in
/// a tooltip only when it does not fit (owner 2026-10-18: no tooltip that repeats what is shown).
pub fn cut<'a, Message: 'a>(
    value: impl Into<String>,
    font: Font,
    color: Option<Color>,
    portion: u16,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let value = value.into();
    responsive(move |size| {
        let mut shown = line(value.clone()).font(font);
        if let Some(color) = color {
            shown = shown.color(color);
        }
        let shown = container(shown).width(Length::Fill).clip(true);
        if overflows(&value, size.width) {
            tip(shown, value.clone(), tokens)
        } else {
            shown.into()
        }
    })
    .width(Length::FillPortion(portion))
    .height(Length::Shrink)
    .into()
}

/// A status line's message (RC-110-17): one line at `size` in `color` in the width the line's
/// other parts leave it (they keep theirs), cut at its end with an ellipsis when it does not
/// fit - a message is a sentence, its start says what matters. Only then the whole message shows
/// in a tooltip above the line, wrapped at [`TIP_WIDTH`]. The container clips what the estimate
/// of the width missed.
pub fn status_message<'a, Message: 'a>(
    value: impl Into<String>,
    size: f32,
    color: Color,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let value = value.into();
    responsive(move |room| {
        let (shown, full) = status_parts(&value, room.width, size);
        let shown = container(line(shown).size(size).color(color))
            .width(Length::Fill)
            .clip(true);
        match full {
            Some(full) => wrapped_tip(shown, full, tokens),
            None => shown.into(),
        }
    })
    .width(Length::Fill)
    .height(Length::Shrink)
    .into()
}

/// What a status line shows of `value` in `width` at `size` and its tooltip: the whole value and
/// none, or its start with an ellipsis and the whole value.
fn status_parts(value: &str, width: f32, size: f32) -> (String, Option<String>) {
    match end_ellipsis_by(value, width, |part| estimate_width(part, size)) {
        Cow::Borrowed(_) => (value.to_owned(), None),
        Cow::Owned(shown) => (shown, Some(value.to_owned())),
    }
}

/// [`tip`] for a long text: above `content`, since a status line sits at the bottom of its
/// panel or window, wrapped at [`TIP_WIDTH`] (a word longer than that by glyph).
fn wrapped_tip<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    full: String,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let full = container(label_or_glyph(full)).max_width(TIP_WIDTH);
    Tooltip::new(content, full, tooltip::Position::Top)
        .gap(4)
        .padding(6)
        .style(move |_| dialog(tokens))
        .into()
}

/// Whether `value` at [`TEXT_SIZE`] is wider than `width` by the estimate (which errs wide), as
/// shown: with what cannot be seen spelled out.
pub fn overflows(value: &str, width: f32) -> bool {
    !value.is_empty() && estimate_width(&visible_lines(value), TEXT_SIZE) > width
}

/// A row of a dialog's table: one line of [`ROW_HEIGHT`], its cells side by side 8 apart, on
/// the stripe's colour when `alternate` (`theme::alternate` of its index).
pub fn table_row<'a, Message: 'a>(
    alternate: bool,
    tokens: &'static Tokens,
    cells: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(
        Row::with_children(cells)
            .spacing(8)
            .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .height(ROW_HEIGHT)
    .align_y(Alignment::Center)
    .clip(true)
    .style(move |_| striped_row(tokens, false, true, false, alternate))
    .into()
}

fn cell_color(secondary: bool, tokens: &Tokens) -> Color {
    if secondary {
        tokens.text_secondary
    } else {
        tokens.text
    }
}

/// `value` in `width`: the whole of it, or shortened with the whole value in a tooltip. The
/// container clips what the estimate of the width missed.
fn fitted<'a, Message: 'a>(
    value: &str,
    width: f32,
    size: f32,
    color: Option<Color>,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let (shown, full) = match shortened(value, width, size) {
        Some(shown) => (shown, Some(value.to_owned())),
        None => (value.to_owned(), None),
    };
    let shown = container(line(shown).size(size).color_maybe(color))
        .width(Length::Fill)
        .clip(true);
    match full {
        Some(full) => tip(shown, full, tokens),
        None => shown.into(),
    }
}

/// `value` shortened in the middle to `width` at `size`, or `None` when it fits.
fn shortened(value: &str, width: f32, size: f32) -> Option<String> {
    let shown = middle_ellipsis(value, width, size);
    (shown != value).then(|| shown.into_owned())
}

#[cfg(test)]
#[path = "fit_tests.rs"]
mod tests;
