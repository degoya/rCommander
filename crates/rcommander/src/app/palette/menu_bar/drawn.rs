//! The menu bar rCommander draws itself (RC-080-33, on Windows RC-100-66): the menus of
//! [`super::build`] as a row of titles above the drive bar, an open menu as a card under its
//! title (`view.rs`), in the theme's colours. A choice is the same [`MenuBarMsg::Chosen`] the
//! Win32 menu sends, so it runs what the palette runs. Linux always draws it, Windows unless the
//! setting `appearance.menu_bar_style` asks for the Win32 menu, macOS never ([`active`]).
//!
//! It follows the setting `appearance.menu_bar` and is greyed out while a dialog is open, as the
//! Win32 bar is. The keyboard is a Win32 menu's, and the block's own (RC-130-109): Alt with a
//! title's letter opens its menu (unless the quick search or a terminal wants Alt with letters);
//! open, the arrows walk the entries and the menus, Enter or an entry's letter takes it, Escape
//! closes. A submenu opens in place: Enter, Right or its letter opens it, Left or Escape closes
//! it. Alt alone does nothing - no chord names it; on Windows the window's subclass keeps it from
//! opening the system menu (`platform/windows/menu_bar.rs`). F10 is not the bar's key
//! (RC-080-17).

use rc_engine::Chord;
use rcubes::menu_bar::State;

use super::REOPEN_TAB;
use crate::{
    app::{App, Effect, escape::escape},
    platform::menu_bar::{BarItem, BarMenu},
};

/// The setting `appearance.menu_bar_style`: which bar Windows shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Style {
    /// The bar rCommander draws in the theme's colours; the default.
    #[default]
    Drawn,
    /// The Win32 menu, through muda.
    Native,
}

impl Style {
    /// The setting's value; unknown or missing is the default.
    pub fn from_value(value: Option<&str>) -> Self {
        match value {
            Some("native") => Self::Native,
            _ => Self::Drawn,
        }
    }

    /// The bar for the setting's `value`, `stored` whether the person ever stored one: never
    /// stored while a screen reader runs, the Win32 menu - the one part of the window a screen
    /// reader reads (RC-110-79); otherwise as [`Style::from_value`].
    pub fn of_setting(value: Option<&str>, stored: bool, screen_reader: bool) -> Self {
        if !stored && screen_reader {
            return Self::Native;
        }
        Self::from_value(value)
    }
}

/// The system a bar is shown on, for [`active_on`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Windows,
    MacOs,
    /// Linux and the other Unixes: no system menu the window uses.
    Other,
}

impl System {
    /// The system this build runs on.
    pub const CURRENT: Self = if cfg!(windows) {
        Self::Windows
    } else if cfg!(target_os = "macos") {
        Self::MacOs
    } else {
        Self::Other
    };
}

/// Whether rCommander draws the bar for the setting `style` here.
pub fn active(style: Style) -> bool {
    active_on(System::CURRENT, style)
}

/// Whether rCommander draws the bar on `system` for the setting `style`: Linux always (the window
/// has no GTK menu), Windows as the setting says, macOS never - its menus are the system's menu
/// bar.
pub fn active_on(system: System, style: Style) -> bool {
    match system {
        System::Windows => style == Style::Drawn,
        System::MacOs => false,
        System::Other => true,
    }
}

/// The entry `id` of `menus` greyed out: a heading with its words, which no key or click chooses.
pub fn grey(menus: &mut [BarMenu], id: &str) {
    for item in menus.iter_mut().flat_map(|menu| &mut menu.items) {
        if let BarItem::Entry { id: at, text } = item
            && *at == id
        {
            *item = BarItem::Submenu {
                text: std::mem::take(text),
                items: Vec::new(),
            };
        }
    }
}

impl App {
    /// The menus again, with the keys of the keymap in force: when the bar is shown and after the
    /// keymap changed.
    pub(in crate::app) fn rebuild_drawn_menus(&mut self) {
        let mut menus = self.bar_menus();
        let reopens = self.engine.can_reopen_tab(self.active);
        if !reopens {
            grey(&mut menus, REOPEN_TAB);
        }
        let bar = &mut self.dialog_windows.menu_bar;
        bar.menus = menus;
        bar.reopens = reopens;
    }

    /// The menus again when the active panel got a closed tab to open again, or has none any more
    /// (RC-130-74): after every update.
    pub(super) fn refresh_drawn_menus(&mut self) {
        let reopens = self.engine.can_reopen_tab(self.active);
        if self.dialog_windows.menu_bar.reopens != reopens && self.drawn_bar_shown() {
            self.rebuild_drawn_menus();
        }
    }

    /// Whether the drawn bar shows.
    pub(in crate::app) fn drawn_bar_shown(&self) -> bool {
        let bar = &self.dialog_windows.menu_bar;
        active(bar.style) && bar.shown == Some(true)
    }

    /// A key that the open menu did not take itself: before it is drawn, or F10 as Escape.
    pub(in crate::app) fn drawn_bar_key(&mut self, chord: &Chord) -> Vec<Effect> {
        if *chord == escape() {
            self.dialog_windows.menu_bar.open = State::default();
        }
        Vec::new()
    }
}

#[cfg(test)]
#[path = "drawn_tests.rs"]
mod tests;
