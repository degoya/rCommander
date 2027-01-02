//! The popup menus: rCubes' menu in rCommander's look (`popup/menu.rs`, RC-130-109), which has the
//! keyboard and the pointer while it is open. A menu that shows keys is as wide as its content
//! (`popup/columns.rs`, RC-120-66): [`Columns`].

pub mod columns;
mod menu;

pub use self::{
    columns::Columns,
    menu::{at, drawn, entry, placed, short},
};
use crate::theme::{self, cubes};
use iced::Size;

/// The width of the menus without keys: a bar's and a theme's. They shorten their own labels.
pub const WIDTH: f32 = 280.0;
/// The space between a card's border and its entries.
pub const PADDING: f32 = 4.0;
/// A card's padding and border above and below its entries.
pub const CARD_FRAME: f32 = 2.0 * PADDING + 2.0;

/// The bar of a menu longer than its card, with the space beside it.
const BAR: f32 = 12.0;

/// The room for the words of a menu of drives, tabs or folders: `rows` rows in a card of `size`,
/// whose bar shows once they are too many.
pub fn words_room(rows: usize, size: Size) -> f32 {
    let bar = if card_height(rows) > size.height {
        BAR
    } else {
        0.0
    };
    size.width - 2.0 * (PADDING + cubes::PLACE_SIDES) - bar
}

/// The height of a card of `entries` rows.
pub fn card_height(entries: usize) -> f32 {
    entries as f32 * theme::ROW_HEIGHT + CARD_FRAME
}
