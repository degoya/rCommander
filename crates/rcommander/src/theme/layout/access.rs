//! The access keys of a dialog's controls beside its buttons (RC-080-16), marked in the catalogue
//! as the buttons' are (`&` before the letter, `theme::mnemonic`): a checkbox underlines the key
//! in its label while it shows and toggles on it ([`check`]); a text field, a pick list or an
//! option group answers to the key of the caption beside it ([`caption`], [`keyed`]) - the key
//! gives it the keyboard, as in Windows. Only catalogue texts come here, never a name from the
//! user's data (a connection, a script), so no `&` of a name becomes a key.

use iced::{
    Alignment, Color, Element,
    widget::{column, row},
};
use rcubes::{focus::Marked, input};

use super::tinted_label;
use crate::theme::{
    cubes, focus,
    mnemonic::{self, Label},
};

/// A dialog's checkbox, a stop of the ring, with `label` beside it read for its access key: the
/// key toggles it, as Space does. `toggle` makes the message of a value; while not `enabled` the
/// checkbox is greyed out and no stop.
pub fn check<'a, Message: Clone + 'a>(
    label: &'a str,
    on: bool,
    enabled: bool,
    toggle: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    let marked = Marked::parse(label);
    let letter = marked.letter;
    let toggled = enabled.then(|| toggle(!on));
    let content = input::checkbox(marked, on, toggled.clone()).look(cubes::check());
    focus::Stop::toggle(content, label, toggled)
        .letter(letter)
        .into()
}

/// The caption of a text field, a pick list or an option group: `label` without its mark, in
/// `color` (the text colour round it without one), its access key underlined while it shows. The
/// control answers to the key through [`keyed`].
pub fn caption<'a, Message: 'a>(label: &'a str, color: Option<Color>) -> Element<'a, Message> {
    tinted_label(Label::parse(label), mnemonic::shown(), color)
}

/// `stop` answering to the access key that `label` - its caption - marks: a text field
/// ([`focus::Stop::field`]), a pick list or an option group ([`focus::Stop::choice`]) gets the
/// keyboard by it; a button ([`focus::Stop::button`]) is pressed.
pub fn keyed<'a, Message: Clone + 'a>(
    stop: focus::Stop<'a, Message>,
    label: &str,
) -> Element<'a, Message> {
    stop.letter(Label::parse(label).letter).into()
}

/// The space between a caption and the field under it (`docs/design.md`, a compact group).
const CAPTION_SPACING: f32 = 6.0;
/// The space between a caption and the field beside it (`docs/design.md`, a form label).
const BESIDE_SPACING: f32 = 8.0;

/// A text field under its caption `label` (RC-110-78): the caption names the field and stays
/// while it is typed in - a placeholder is no label, it is gone with the first letter - and its
/// access key gives the field the keyboard ([`keyed`]). The field's placeholder, if any, is an
/// example (`theme::text_field`).
pub fn captioned<'a, Message: Clone + 'a>(
    label: &'a str,
    field: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    column![
        caption(label, None),
        keyed(focus::Stop::field(field, label), label)
    ]
    .spacing(CAPTION_SPACING)
    .into()
}

/// [`captioned`] on one line: the caption, then the field - for a field in a row of others.
pub fn captioned_beside<'a, Message: Clone + 'a>(
    label: &'a str,
    field: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    row![
        caption(label, None),
        keyed(focus::Stop::field(field, label), label)
    ]
    .spacing(BESIDE_SPACING)
    .align_y(Alignment::Center)
    .into()
}

#[cfg(test)]
#[path = "access_tests.rs"]
mod tests;
