//! The dialog's small widgets: buttons, labelled rows, text fields, switches, one-line texts.

use iced::{
    Alignment, Element,
    widget::{row, text},
};
use rcubes::input;

use super::{Field, Flag, MrMsg};
use crate::{
    app::Message,
    theme::{self, ellipsis::estimate_width, fit::line, icon::Icon, layout},
};

/// The labels' column at its narrowest.
const LABEL_WIDTH: f32 = 150.0;

/// The labels' column: as wide as the longest of its labels in the language shown, never below
/// [`LABEL_WIDTH`] (RC-120-21) - a German label is longer than the English one the width was
/// made for. One width for the whole dialog, so the fields below each other stay aligned.
pub(super) fn label_width() -> f32 {
    widest(LABELS.map(crate::i18n::lookup))
}

/// The keys of the labels in the labels' column.
pub(super) const LABELS: [&str; 4] = [
    "multi_rename.name_mask",
    "multi_rename.find",
    "multi_rename.case",
    "multi_rename.presets",
];

/// The column for `labels`: the estimated width of the longest, never below [`LABEL_WIDTH`].
pub(super) fn widest<'a>(labels: impl IntoIterator<Item = &'a str>) -> f32 {
    labels
        .into_iter()
        .map(|label| estimate_width(label, theme::TEXT_SIZE).ceil())
        .fold(LABEL_WIDTH, f32::max)
}

pub(super) fn wrap(message: MrMsg) -> Message {
    Message::MultiRename(message)
}

/// A dialog button with its action's `icon`, if it has one (`docs/design.md`); `None` draws it
/// disabled.
pub(super) fn small_button<'a>(
    icon: impl Into<Option<Icon>>,
    label: &'a str,
    message: Option<MrMsg>,
) -> Element<'a, Message> {
    layout::secondary_icon_button(icon, label, message.map(wrap))
}

pub(super) fn labelled<'a>(
    label: &'static str,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    // A form label wraps by word, should the estimate fall short (`docs/design.md`).
    let label = line(label)
        .width(label_width())
        .wrapping(text::Wrapping::Word);
    row![label, content.into()]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
}

pub(super) fn indented<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    layout::indented(label_width(), content)
}

pub(super) fn field<'a>(
    label: &str,
    value: &'a str,
    field: Field,
    placeholder: &'a str,
) -> Element<'a, Message> {
    // field-label: each call names its field; `placeholder` is an example or a hint
    input::field(label, value)
        .placeholder(placeholder)
        .look(theme::cubes::field())
        .id(field.id())
        .on_input(move |text| wrap(MrMsg::Text(field, text)))
        .into()
}

/// A mask's field; read-only while `locked` (a name list stands in for the masks).
pub(super) fn mask_field<'a>(
    label: &str,
    value: &'a str,
    field: Field,
    placeholder: &'a str,
    locked: bool,
) -> Element<'a, Message> {
    // field-label: each call names its field; `placeholder` is an example
    let input = input::field(label, value)
        .placeholder(placeholder)
        .look(theme::cubes::field())
        .id(field.id());
    if locked {
        return input.into();
    }
    input
        .on_input(move |text| wrap(MrMsg::Text(field, text)))
        .into()
}

pub(super) fn field_sized<'a>(
    label: &str,
    value: &'a str,
    field: Field,
    width: f32,
) -> Element<'a, Message> {
    // field-label: each call names its field
    input::field(label, value)
        .look(theme::cubes::field())
        .id(field.id())
        .on_input(move |text| wrap(MrMsg::Text(field, text)))
        .width(width)
        .into()
}

pub(super) fn flag<'a>(label: &'static str, on: bool, flag: Flag) -> Element<'a, Message> {
    layout::check(label, on, true, move |on| wrap(MrMsg::Flag(flag, on)))
}

#[cfg(test)]
#[path = "controls_tests.rs"]
mod tests;
