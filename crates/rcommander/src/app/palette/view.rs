//! Drawing the command palette: rCubes' palette in the look of [`cubes::bars::palette`] - a card at
//! the window's top over the dimmed window, its field and a page of rows, each with its name and its
//! keys - and the mark of a theme a mode draws with.

use iced::Element;

use super::{FIELD_ID, Palette, PaletteMsg};
use crate::{
    app::Message,
    i18n::t,
    theme::{Tokens, cubes},
};

/// The palette over the window.
pub fn overlay<'a>(palette: &'a Palette, tokens: &'static Tokens) -> Element<'a, Message> {
    let sent = |event| Message::Palette(PaletteMsg::Find(event));
    rcubes::palette::Palette::new(t!("palette.placeholder"), &palette.finder, sent)
        .placeholder(t!("palette.placeholder"))
        .empty(t!("palette.empty"))
        .id(FIELD_ID)
        .look(cubes::bars::palette(tokens))
        .into()
}
