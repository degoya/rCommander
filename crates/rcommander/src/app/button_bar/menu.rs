//! The menus of a bar (RC-100-87): a sub-bar opens as a menu under its button with its symbols
//! and names, `»` the items the bar has no room for; the button's own menu is the bar's context
//! menu (`context.rs`, RC-110-15). A sub-bar's sub-bar opens beside it. The block has the keys
//! (`menu_view.rs`). Deviation from Total Commander, reasoned in the job file: a sub-bar always
//! opens as a menu, TC's switch of the whole bar to it (and back) is not made.

use iced::{Rectangle, advanced::widget::Id};
use rc_engine::{BarPlace, ButtonBarId, Chord, Command};

use super::{App, BarFocus, Effect, drop, view};
use crate::app::escape::escape;

/// An open menu: the items of bar `bar` from `from` on, a sub-bar's from 0, `»`'s from the first
/// hidden one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpenMenu {
    pub bar: ButtonBarId,
    pub from: usize,
    /// Under the button it opened from; `None` while that button is measured.
    pub under: Option<Rectangle>,
}

impl OpenMenu {
    fn new(bar: ButtonBarId, from: usize) -> Self {
        Self {
            bar,
            from,
            under: None,
        }
    }

    /// The button it opens under was measured: the menu shows there, or under the bar's start.
    pub fn anchor(&mut self, bounds: Option<Rectangle>) {
        self.under = Some(bounds.unwrap_or(Rectangle::new(
            iced::Point::new(8.0, 40.0),
            iced::Size::new(1.0, 1.0),
        )));
    }
}

/// What the menu says.
#[derive(Debug, Clone, PartialEq)]
pub enum MenuMsg {
    /// The button at this place of this bar was chosen.
    Run(ButtonBarId, usize),
    Close,
}

impl App {
    /// The sub-bar `sub` of the button at `index` of the bar at `place`, as a menu under it.
    pub(super) fn open_sub_bar(
        &mut self,
        place: BarPlace,
        index: usize,
        sub: ButtonBarId,
    ) -> Vec<Effect> {
        if self.button_bar.bar(sub).is_none() {
            return Vec::new();
        }
        self.show_menu(OpenMenu::new(sub, 0), view::item_id(place, index))
    }

    /// `»`: the bar's items from `from` on.
    pub(super) fn open_more(&mut self, place: BarPlace, from: usize) -> Vec<Effect> {
        let Some(bar) = self.button_bar.shown(place) else {
            return Vec::new();
        };
        let menu = OpenMenu::new(bar.id, from);
        self.show_menu(menu, view::more_id(place))
    }

    /// `menu` open under the container `under`, once that is measured.
    fn show_menu(&mut self, menu: OpenMenu, under: Id) -> Vec<Effect> {
        self.button_bar.context = None;
        self.button_bar.menu = Some(menu);
        vec![Effect::Task(drop::measure(under))]
    }

    /// The menu closed itself, or a button in it was chosen.
    pub(super) fn on_bar_menu(&mut self, message: MenuMsg) -> Vec<Effect> {
        match message {
            MenuMsg::Close => {
                self.menu_shut |= self.button_bar.menu.take().is_some();
                Vec::new()
            }
            MenuMsg::Run(bar, index) => {
                self.button_bar.focus = None;
                vec![self.run_button(bar, index, Vec::new())]
            }
        }
    }

    /// A key that the open menu did not take itself: before it is drawn, or F10 as Escape.
    pub(super) fn bar_menu_key(&mut self, chord: &Chord) -> Vec<Effect> {
        if *chord == escape() {
            self.button_bar.menu = None;
        }
        Vec::new()
    }

    /// The button at `button` of bar `bar` removed: the bar saved without it.
    pub(super) fn delete_button(&mut self, bar: ButtonBarId, button: usize) -> Vec<Effect> {
        let Some(found) = self.button_bar.bar(bar) else {
            return Vec::new();
        };
        if button >= found.spec.items.len() {
            return Vec::new();
        }
        let mut spec = found.spec.clone();
        spec.items.remove(button);
        let name = found.name.clone();
        if let Some(BarFocus { index, .. }) = self.button_bar.focus.as_mut()
            && *index >= spec.items.len()
        {
            *index = spec.items.len().saturating_sub(1);
        }
        vec![Effect::Dispatch(
            self.active,
            vec![Command::SaveButtonBar {
                id: Some(bar),
                name,
                spec,
            }],
        )]
    }
}

#[cfg(test)]
#[path = "menu_tests.rs"]
mod tests;
