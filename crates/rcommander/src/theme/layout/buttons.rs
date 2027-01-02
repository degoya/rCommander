//! A dialog's row of buttons and the safe answer of a question (RC-130-90).

use iced::{
    Alignment, Element, Length, Theme,
    widget::{Row, Space, button},
};

use super::{BUTTON_SPACING, dialog_stop};
use crate::theme::{cubes, focus::arrows, icon::Icon};

/// [`super::secondary_button`] with the id `id`: the safe answer a question opens with the ring on.
pub fn secondary_button_with_id<'a, Message: Clone + 'a>(
    id: &'static str,
    label: &'a str,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    dialog_stop(None, label, cubes::button(button::secondary), on_press)
        .id(id)
        .safe()
        .into()
}

/// The safe answer - Cancel, Keep - of a question that opens without the ring, in `style`
/// (`button::primary` where Enter takes it): the first arrow puts the ring here.
pub fn safe_button<'a, Message: Clone + 'a>(
    icon: impl Into<Option<Icon>>,
    label: &'a str,
    style: fn(&Theme, button::Status) -> button::Style,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    dialog_stop(icon, label, cubes::button(style), on_press)
        .safe()
        .into()
}

/// A dialog's one row of buttons: `extra` on the left, then the space, then `primary` and the
/// `secondary` buttons at the right - `[Compare]      [Overwrite] [Cancel]`, `[OK] [Cancel]
/// [Apply]` as Windows and Total Commander order them. The arrows walk its buttons
/// (`theme::focus::arrows`).
pub fn button_row<'a, Message: 'a>(
    primary: Option<Element<'a, Message>>,
    secondary: impl IntoIterator<Item = Element<'a, Message>>,
    extra: impl IntoIterator<Item = Element<'a, Message>>,
) -> Element<'a, Message> {
    arrows::group(deliberate_button_row(primary, secondary, extra))
}

/// [`button_row`] whose buttons the arrows do not reach: a question that comes unasked and grants
/// something - an MCP call's, a plugin's. The arrows are the file list's most used keys; Tab and a
/// click stay the deliberate ways to its yes. The host-key and certificate questions walk theirs
/// themselves (`app/trust.rs`).
pub fn deliberate_button_row<'a, Message: 'a>(
    primary: Option<Element<'a, Message>>,
    secondary: impl IntoIterator<Item = Element<'a, Message>>,
    extra: impl IntoIterator<Item = Element<'a, Message>>,
) -> Element<'a, Message> {
    Row::with_children(extra)
        .push(Space::new().width(Length::Fill))
        .extend(primary)
        .extend(secondary)
        .spacing(BUTTON_SPACING)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .into()
}
