//! The menu bar rCommander draws itself (RC-080-33, on Windows RC-100-66): the menus of
//! [`super::build`] as a row of titles above the drive bar, an open menu as a card under its
//! title (`view.rs`), in the theme's colours. A choice is the same [`MenuBarMsg::Chosen`] the
//! Win32 menu sends, so it runs what the palette runs. Linux always draws it, Windows unless the
//! setting `appearance.menu_bar_style` asks for the Win32 menu, macOS never ([`active`]).
//!
//! It follows the setting `appearance.menu_bar` and is greyed out while a dialog is open, as the
//! Win32 bar is. The keyboard is a Win32 menu's: Alt with a title's letter opens its menu (unless
//! the quick search or a terminal wants Alt with letters); open, the arrows walk the entries and
//! the menus, Enter or an entry's letter takes it, Escape closes. A submenu opens in place
//! (`rows.rs`): Enter, Right or its letter opens it, Left or Escape closes it. Alt alone does nothing - no
//! chord names it; on Windows the window's subclass keeps it from opening the system menu
//! (`platform/windows/menu_bar.rs`). F10 is not the bar's key (RC-080-17).

use rc_engine::Chord;

use super::{
    MenuBarMsg, REOPEN_TAB,
    rows::{Line, lines},
};
use crate::{
    app::{App, Effect},
    platform::menu_bar::{BarItem, BarMenu},
    theme::mnemonic::Label,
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

/// The open menu: its index among the menus, the line the keyboard or the pointer is on and the
/// submenu open in it, both by their numbers (`rows.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenMenu {
    pub menu: usize,
    pub cursor: Option<usize>,
    pub opened: Option<usize>,
}

impl OpenMenu {
    /// `menu` open with its submenus closed.
    pub fn new(menu: usize, cursor: Option<usize>) -> Self {
        Self {
            menu,
            cursor,
            opened: None,
        }
    }
}

/// What a key does in an open menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Stay,
    Close,
    Choose(&'static str),
}

/// The title's or the entry's access key, in lower case.
fn letter(text: &str) -> Option<char> {
    Label::parse(text.split('\t').next().unwrap_or_default()).letter
}

/// The key the chord types for an access key: one character in lower case.
fn typed(chord: &Chord) -> Option<char> {
    let mut chars = chord.key.chars();
    let first = chars.next()?;
    chars
        .next()
        .is_none()
        .then(|| first.to_lowercase().next())
        .flatten()
}

/// The menu whose title has the letter `chord` types with Alt alone.
pub fn menu_of(menus: &[BarMenu], chord: &Chord) -> Option<usize> {
    if !chord.alt || chord.ctrl || chord.shift {
        return None;
    }
    let key = typed(chord)?;
    menus
        .iter()
        .position(|menu| letter(&menu.title) == Some(key))
}

/// The line before or after `from` (`None`: from outside the menu) the keys stop at, wrapping
/// round.
fn walk(lines: &[Line<'_>], from: Option<usize>, forward: bool) -> Option<usize> {
    let stops: Vec<usize> = lines
        .iter()
        .filter(|line| line.stops())
        .map(|line| line.number)
        .collect();
    let next = match (from, forward) {
        (Some(from), true) => stops.iter().find(|number| **number > from),
        (Some(from), false) => stops.iter().rev().find(|number| **number < from),
        (None, _) => None,
    };
    let round = if forward { stops.first() } else { stops.last() };
    next.or(round).copied()
}

/// The first entry of `menu`.
pub fn first(menus: &[BarMenu], menu: usize) -> Option<usize> {
    walk(&lines(&menus.get(menu)?.items, None), None, true)
}

/// Opens the submenu `number` of the open menu, the cursor on its first entry, or closes it when
/// it is open, the cursor on its title.
pub fn turn(menus: &[BarMenu], open: &mut OpenMenu, number: usize) {
    let Some(menu) = menus.get(open.menu) else {
        return;
    };
    let shown = lines(&menu.items, open.opened);
    let Some(line) = shown.iter().find(|line| line.number == number) else {
        return;
    };
    if line.open {
        open.opened = line.parent;
        open.cursor = Some(number);
    } else {
        open.opened = Some(number);
        open.cursor = walk(&lines(&menu.items, open.opened), Some(number), true);
    }
}

/// What `chord` does in the open menu `open`, which it may move.
pub fn key(menus: &[BarMenu], open: &mut OpenMenu, chord: &Chord) -> Step {
    let Some(menu) = menus.get(open.menu) else {
        return Step::Close;
    };
    if let Some(menu) = menu_of(menus, chord) {
        *open = OpenMenu::new(menu, first(menus, menu));
        return Step::Stay;
    }
    let shown = lines(&menu.items, open.opened);
    let plain = chord.is_plain();
    if plain && let Some(key) = typed(chord) {
        // An open submenu's own letters come before those of the menu round it.
        let named = shown
            .iter()
            .filter(|line| line.stops())
            .filter(|line| match line.item {
                BarItem::Entry { text, .. } | BarItem::Submenu { text, .. } => {
                    letter(text) == Some(key)
                }
                BarItem::Separator => false,
            })
            .min_by_key(|line| std::cmp::Reverse(line.depth));
        return named.map_or(Step::Stay, |line| take(menus, open, line));
    }
    let count = menus.len();
    let at = shown.iter().find(|line| Some(line.number) == open.cursor);
    let on_submenu = at.is_some_and(|line| matches!(line.item, BarItem::Submenu { .. }));
    // The submenu Left and Escape close: the one the cursor is in, or on.
    let inside = at.and_then(|line| {
        if line.open {
            Some(line.number)
        } else {
            line.parent
        }
    });
    match chord.key.as_str() {
        "Escape" => match open.opened {
            Some(submenu) => turn(menus, open, submenu),
            None => return Step::Close,
        },
        "ArrowLeft" if plain => match inside {
            Some(submenu) => turn(menus, open, submenu),
            None => {
                let menu = (open.menu + count - 1) % count;
                *open = OpenMenu::new(menu, first(menus, menu));
            }
        },
        "ArrowRight" if plain => match at.filter(|line| on_submenu && !line.open) {
            Some(line) => turn(menus, open, line.number),
            None => {
                let menu = (open.menu + 1) % count;
                *open = OpenMenu::new(menu, first(menus, menu));
            }
        },
        "ArrowUp" if plain => open.cursor = walk(&shown, open.cursor, false),
        "ArrowDown" if plain => open.cursor = walk(&shown, open.cursor, true),
        "Home" | "PageUp" if plain => open.cursor = walk(&shown, None, true),
        "End" | "PageDown" if plain => open.cursor = walk(&shown, None, false),
        "Enter" | "Space" if plain => {
            return at.map_or(Step::Close, |line| take(menus, open, line));
        }
        _ => {}
    }
    Step::Stay
}

/// Takes `line`: an entry is chosen, a submenu opens or closes.
fn take(menus: &[BarMenu], open: &mut OpenMenu, line: &Line<'_>) -> Step {
    match line.item {
        BarItem::Entry { id, .. } => return Step::Choose(id),
        BarItem::Submenu { .. } => turn(menus, open, line.number),
        BarItem::Separator => {}
    }
    Step::Stay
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
    /// (RC-130-74): after every update, and before a menu opens.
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

    /// Whether the drawn bar takes `chord`: while a menu is open every key, else Alt with a
    /// title's letter, when no dialog is open and Alt with letters is not wanted elsewhere.
    pub(in crate::app) fn drawn_bar_has_key(&self, chord: &Chord) -> bool {
        let bar = &self.dialog_windows.menu_bar;
        bar.open.is_some()
            || (self.drawn_bar_shown()
                && !self.dialog_open()
                && self.alt_letters_free()
                && menu_of(&bar.menus, chord).is_some())
    }

    pub(in crate::app) fn drawn_bar_key(&mut self, chord: &Chord) -> Vec<Effect> {
        self.refresh_drawn_menus();
        let bar = &mut self.dialog_windows.menu_bar;
        let mut open = match bar.open {
            Some(open) => open,
            None => match menu_of(&bar.menus, chord) {
                Some(menu) => {
                    bar.open = Some(OpenMenu::new(menu, first(&bar.menus, menu)));
                    return Vec::new();
                }
                None => return Vec::new(),
            },
        };
        match key(&bar.menus, &mut open, chord) {
            Step::Stay => {
                bar.open = Some(open);
                Vec::new()
            }
            Step::Close => {
                bar.open = None;
                Vec::new()
            }
            Step::Choose(id) => self.on_menu_bar(MenuBarMsg::Chosen(id.to_owned())),
        }
    }

    /// A click on the title of `menu`: opens it, or closes it when it is open. Nothing while a
    /// dialog is open.
    pub(super) fn on_drawn_title(&mut self, menu: usize) {
        self.refresh_drawn_menus();
        let bar = &self.dialog_windows.menu_bar;
        if bar.open.is_none() && self.dialog_open() {
            return;
        }
        let open =
            (bar.open.map(|open| open.menu) != Some(menu)).then_some(OpenMenu::new(menu, None));
        self.dialog_windows.menu_bar.open = open;
    }
}

#[cfg(test)]
#[path = "drawn_tests.rs"]
mod tests;
