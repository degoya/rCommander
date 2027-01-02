//! A menu as rCubes draws it (RC-130-109), at a place the program has measured. The block has the
//! keyboard and the pointer while it is open - the arrows, Home and End, Enter and Space, Escape
//! and the menu keys, the first letter of an entry - and closes itself: `on_close` comes first,
//! then the entry's own message, which therefore says all it needs. The handler of `on_close` sets
//! `App::menu_shut`, so that the key goes no further (`App::closing_key`).

use iced::{
    Element, Point,
    widget::{Space, pin, responsive},
};
use rcubes::{
    float::{Entry, Item, Menu},
    look,
};

use crate::{
    app::Message,
    theme::{
        TEXT_SIZE, Tokens, cubes,
        ellipsis::{middle_ellipsis, visible},
    },
};

/// The block stands this far below what it belongs to, here a point.
const BELOW: f32 = 4.0;

/// The menu `label` of `items`, `width` wide, with its top-left corner at `at` in the area it is
/// laid out in: moved left where it would pass the area's right edge.
pub fn drawn<'a>(
    label: &'a str,
    at: Point,
    width: f32,
    items: Vec<Item<Message>>,
    on_close: Message,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    responsive(move |area| {
        let look = cubes::menu(tokens).width(width, width);
        let at = Point::new(at.x.min(area.width - width).max(0.0), at.y);
        placed(label, at, look, items.clone(), on_close.clone())
    })
    .into()
}

/// The menu `label` of `items` in `look`, with its top-left corner at `at`.
pub fn placed<'a>(
    label: &'a str,
    at: Point,
    look: look::Menu,
    items: Vec<Item<Message>>,
    on_close: Message,
) -> Element<'a, Message> {
    self::at(
        at,
        Menu::new(Space::new(), label, Some(items), on_close).look(look),
    )
}

/// `menu`, which opens under nothing, with its top-left corner at `at`.
pub fn at(at: Point, menu: Menu<'_, Message>) -> Element<'_, Message> {
    pin(menu).x(at.x).y(at.y - BELOW).into()
}

/// The entry `label`, taken as it is written: a `&` in it marks nothing.
pub fn entry(label: &str, on_press: Option<Message>) -> Entry<Message> {
    Entry::new(label.replace('&', "&&"), on_press)
}

/// `text` in `room`, its middle left out where it is longer: a path or a name keeps its start and
/// its end. What does not show in a text is spelled out.
pub fn short(text: &str, room: f32) -> String {
    middle_ellipsis(&visible(text), room, TEXT_SIZE).into_owned()
}

#[cfg(test)]
#[path = "menu_tests.rs"]
mod tests;
