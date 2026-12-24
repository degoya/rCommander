//! The command palette (RC-080-05): Ctrl+Shift+P, a window key of the keymap, opens a field over
//! the window that finds every action by its name or its key - the keymap's bindings and window
//! keys, the commands without a key the palette runs itself (`reach.json`), and the settings, the
//! database dialog with its export and import (RC-080-19) and the settings' About page
//! (RC-010-19), which have no key, and the divider between the panels back to 50 % (RC-010-20).
//! Typing narrows the list, ArrowUp and ArrowDown (PageUp, PageDown) choose, Enter runs, Escape
//! closes; a click runs a row too.
//!
//! A row with a key runs exactly as pressing the key would: the palette closes and the chord
//! goes to [`App::on_key`]. The names are the keymap's i18n keys (`keys.<name>`), so the palette,
//! the function keys and the keyboard reference say the same. The palette itself is a window
//! key, not a registry command: there is nothing in it for MCP, which calls the commands directly.
//! The menu bar (`menu_bar.rs`, RC-080-18) runs the palette's rows by their names. The colour
//! themes are rows too, one per theme and mode (RC-100-55, `themes.rs`), and so are the
//! workspaces, one each (RC-100-68, `workspaces.rs`), and the own commands and the Start menu's
//! entries, one each (RC-100-86, `user_commands.rs`). "Change the master password" is a row
//! while one is set (RC-080-68).
//! The settings' pages and tabs have a row each, after all others (`settings_pages.rs`).
//! The column's sections have a row that folds each and one that moves it (`sections.rs`).

mod column_sets;
pub mod lists;
pub mod menu_bar;
pub mod reach;
mod sections;
mod settings_pages;
pub mod themes;
pub mod user_commands;
mod view;
pub mod workspaces;

use iced::widget::{Id, operation};
use rc_engine::{BarKind, Chord, Command, Keymap};

use self::reach::{Reach, ReachRow};
pub(super) use self::view::overlay;
use super::{
    App, Effect, Message,
    cmdline::CmdLineMsg,
    database_dialog::{DatabaseMsg, DialogMode},
    drive_bar::{DriveMessage, actions::DriveAction},
    resize::{ResizeMsg, Target},
    settings::{Page, SettingsMessage, Tab},
    vault_password::{self, VaultPasswordMsg},
};
use crate::i18n;

/// The id of the palette's text field, to focus it.
pub const FIELD_ID: &str = "rcommander.palette";

/// The window key that opens the palette.
pub const OPEN_KEY: &str = "palette";

/// How many rows a page is, for PageUp and PageDown and for drawing.
pub const PAGE: usize = 12;

/// A dialog of the window without a key of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    Settings,
    Database,
    /// The database dialog on the export or the import of settings and connections (RC-080-19).
    Exchange(DialogMode),
    /// The settings' About page (RC-010-19).
    About,
    /// A page of the settings without tabs, or a tab of one with (RC-120-79).
    SettingsPage(Page),
    SettingsTab(Tab),
    /// The network drive dialogs (RC-010-16), where the platform maps network drives.
    Network(DriveAction),
    /// Changing the master password, while one is set (RC-080-68).
    VaultPassword,
}

/// What running a row does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// What pressing the chord does.
    Press(Chord),
    /// A command without a key, for the active panel; boxed, a command is large.
    Run(Box<Command>),
    /// A binding whose keys were all taken away, run as its key ran it (RC-100-21).
    Bound(Box<Command>),
    Open(Surface),
    /// The divider between the panels to the middle, as a double-click on it (RC-010-20).
    CenterDivider,
}

/// One row of the palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The i18n key's part after `keys.`.
    pub name: String,
    pub label: String,
    /// Its chords, as the keymap prints them (`Backspace, Ctrl+PageUp`); empty without a key.
    pub keys: String,
    /// Its chords as the keymap writes them, also on a Mac where `keys` shows ⌘: the query finds
    /// either.
    pub chords: String,
    pub action: Action,
    /// The row of a theme a mode draws with, marked (RC-100-55).
    pub current: bool,
}

/// The rows in the order the palette lists them: by their label, case aside.
fn sort_by_label(entries: &mut [Entry]) {
    entries.sort_by_key(|entry| entry.label.to_lowercase());
}

/// The open palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    pub query: String,
    entries: Vec<Entry>,
    /// The entries the query matches, by index, in the order shown.
    pub shown: Vec<usize>,
    /// The chosen row of `shown`.
    pub selected: usize,
}

/// The palette's messages from its widgets.
#[derive(Debug, Clone)]
pub enum PaletteMsg {
    Query(String),
    /// A click on row `index` of the shown ones.
    Pick(usize),
    /// The menu bar: its setting read, an entry chosen (RC-080-18).
    MenuBar(menu_bar::MenuBarMsg),
    /// A menu entry's file or clipboard, read (RC-100-92, `panel_lists.rs`).
    Lists(lists::ListsMsg),
}

/// Every row of the palette, by label: one per name of the keymap with all its chords - a
/// standard name whose keys were taken away without one -, the window keys but the palette's
/// own, the palette commands of `rows` and the dialogs without a key - the network drive dialogs
/// only where `network` drives are mapped.
pub fn entries(keymap: &Keymap, rows: &[ReachRow], network: bool) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut add = |name: &str, chord: &Chord| {
        let known = entries.iter().position(|entry| entry.name == name);
        match known {
            Some(at) => {
                let shown = crate::keymap::label(chord);
                entries[at].keys = format!("{}, {shown}", entries[at].keys);
                entries[at].chords = format!("{}, {chord}", entries[at].chords);
            }
            None => {
                let shown = crate::keymap::label(chord);
                let mut new = entry(name, shown, Action::Press(chord.clone()));
                new.chords = chord.to_string();
                entries.push(new);
            }
        }
    };
    for binding in keymap.bindings() {
        add(&binding.name, &binding.chord);
    }
    for key in keymap.window().iter().filter(|key| key.name != OPEN_KEY) {
        add(&key.name, &key.chord);
    }
    for binding in keymap.without_key() {
        let command = Box::new(binding.command.clone());
        entries.push(entry(&binding.name, String::new(), Action::Bound(command)));
    }
    // A key a person gave it lists its row already (RC-130-64).
    let bound = entries
        .iter()
        .any(|entry| entry.name == rc_engine::SCAN_ROW);
    for row in rows.iter().filter(|row| row.reach == Reach::Palette) {
        if bound && row.command == rc_engine::SCAN_ROW {
            continue;
        }
        if let Some(command) = reach::palette_command(&row.command) {
            entries.push(entry(
                &row.command,
                String::new(),
                Action::Run(Box::new(command)),
            ));
        }
    }
    // Switched off, the virus check has no row, in the menus neither.
    if !super::scan::known::on() {
        entries.retain(|entry| entry.name != rc_engine::SCAN_ROW);
    }
    entries.push(entry(
        "settings",
        String::new(),
        Action::Open(Surface::Settings),
    ));
    entries.push(entry(
        "database",
        String::new(),
        Action::Open(Surface::Database),
    ));
    for (name, mode) in [
        ("config_export", DialogMode::Export),
        ("config_import", DialogMode::Import),
    ] {
        entries.push(entry(
            name,
            String::new(),
            Action::Open(Surface::Exchange(mode)),
        ));
    }
    entries.push(entry("about", String::new(), Action::Open(Surface::About)));
    entries.push(entry(
        "center_divider",
        String::new(),
        Action::CenterDivider,
    ));
    // Each bar of the window shown or hidden, the View menu's entries too (RC-100-87); the
    // button bars by Total Commander's cm_VisButtonBar and cm_VisButtonBar2 (RC-110-15).
    for bar in BarKind::ALL {
        let toggle = Box::new(bar.toggle_command());
        entries.push(entry(&toggle_name(bar), String::new(), Action::Run(toggle)));
    }
    if network {
        for (name, action) in [
            ("map_network_drive", DriveAction::MapNetwork),
            ("unmap_network_drive", DriveAction::UnmapNetwork),
        ] {
            entries.push(entry(
                name,
                String::new(),
                Action::Open(Surface::Network(action)),
            ));
        }
    }
    sort_by_label(&mut entries);
    entries
}

/// The commands whose palette rows the bars of the window make (`reach.json`'s `listed`).
#[cfg(test)]
pub const TOGGLE_LISTED: &[&str] = &[
    "view.toggle_bar",
    "view.toggle_button_bar",
    "view.toggle_vertical_button_bar",
];

/// The name of the row that shows or hides `bar`: `toggle_bar.<bar>` (the engine's, which
/// Total Commander's names map to), its words `keys.toggle_bar.<bar>` and in the menu bar
/// `menubar.toggle_bar.<bar>`.
pub fn toggle_name(bar: BarKind) -> String {
    bar.toggle_row()
}

/// The row that changes the master password, there while one is set (RC-080-68).
pub const VAULT_PASSWORD: &str = "change_master_password";

fn entry(name: &str, keys: String, action: Action) -> Entry {
    Entry {
        name: name.to_owned(),
        label: label(name),
        keys,
        chords: String::new(),
        action,
        current: false,
    }
}

/// The words of a row's name: its `keys.` key's, or a theme key's (RC-100-55), a workspace
/// key's (RC-100-68), an own command's or a Start menu entry's (RC-100-86).
pub fn label(name: &str) -> String {
    themes::label(name)
        .or_else(|| workspaces::label(name))
        .or_else(|| user_commands::label(name))
        .unwrap_or_else(|| i18n::code_text("keys", name))
}

impl Palette {
    pub fn new(entries: Vec<Entry>) -> Self {
        let mut palette = Self {
            query: String::new(),
            entries,
            shown: Vec::new(),
            selected: 0,
        };
        palette.filter();
        palette
    }

    pub fn entry(&self, index: usize) -> Option<&Entry> {
        self.entries.get(index)
    }

    /// The entries whose label or keys hold every word of the query, ignoring case.
    fn filter(&mut self) {
        let query = self.query.to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        self.shown = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                let text =
                    format!("{} {} {}", entry.label, entry.keys, entry.chords).to_lowercase();
                words.iter().all(|word| text.contains(word))
            })
            .map(|(index, _)| index)
            .collect();
        self.selected = 0;
    }

    pub fn set_query(&mut self, query: String) {
        self.query = query;
        self.filter();
    }

    /// Moves the chosen row by `by`, staying in the list.
    fn step(&mut self, by: isize) {
        let last = self.shown.len().saturating_sub(1);
        self.selected = self.selected.saturating_add_signed(by).min(last);
    }

    /// The action of shown row `index`.
    pub(in crate::app) fn action(&self, index: usize) -> Option<Action> {
        let entry = self.shown.get(index)?;
        self.entries.get(*entry).map(|entry| entry.action.clone())
    }
}

/// What a key does to the palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteKey {
    Stay,
    Close,
    Run(Action),
}

/// The palette's own keys; every other key stays with its field.
pub fn key(palette: &mut Palette, chord: &Chord) -> PaletteKey {
    let plain = chord.is_plain();
    let page = PAGE as isize;
    match chord.key.as_str() {
        "Escape" => return PaletteKey::Close,
        "Enter" if plain => {
            return palette
                .action(palette.selected)
                .map_or(PaletteKey::Stay, PaletteKey::Run);
        }
        "ArrowDown" if plain => palette.step(1),
        "ArrowUp" if plain => palette.step(-1),
        "PageDown" if plain => palette.step(page),
        "PageUp" if plain => palette.step(-page),
        _ => {}
    }
    PaletteKey::Stay
}

impl App {
    /// Ctrl+Shift+P: the palette opens with every row - the themes as the window knows them
    /// now -, its field focused.
    pub(super) fn open_palette(&mut self) -> Vec<Effect> {
        let mut entries = entries(&self.keymap, &reach::standard(), self.drive_bar.network);
        themes::add_rows(&mut entries, &themes::known());
        workspaces::add_rows(&mut entries, &workspaces::rows());
        sections::add_rows(&mut entries, self.drive_bar.favorites.sections());
        sections::add_inspector_rows(&mut entries, self.viewers.dock.wanted.inspector);
        let shown = self.pane(self.active).state.mode;
        column_sets::add_rows(&mut entries, self.resize.sets(), shown);
        let (commands, items) = (
            super::user_commands::known::commands(),
            super::user_commands::known::start_menu(),
        );
        user_commands::add_rows(&mut entries, &commands, &items);
        if vault_password::master_password_set(&self.engine) {
            let open = Action::Open(Surface::VaultPassword);
            entries.push(entry(VAULT_PASSWORD, String::new(), open));
            sort_by_label(&mut entries);
        }
        settings_pages::add_rows(&mut entries);
        self.palette = Some(Palette::new(entries));
        vec![Effect::Task(operation::focus(Id::new(FIELD_ID)))]
    }

    /// While the palette is open it has the keys - typed ones too - and the clicks.
    pub(super) fn palette_intercept(&mut self, message: &Message) -> Option<Vec<Effect>> {
        let palette = self.palette.as_mut()?;
        match message {
            Message::Key(chord) | Message::KeyCaptured(chord) => match key(palette, chord) {
                PaletteKey::Stay => Some(Vec::new()),
                PaletteKey::Close => {
                    self.palette = None;
                    Some(Vec::new())
                }
                PaletteKey::Run(action) => Some(self.run_palette(action)),
            },
            // A key that typed while the field lost the keyboard still types into it.
            Message::CmdLine(CmdLineMsg::Typed(_, text)) => {
                let query = format!("{}{text}", palette.query);
                palette.set_query(query);
                Some(vec![Effect::Task(operation::focus(Id::new(FIELD_ID)))])
            }
            Message::Press => Some(Vec::new()),
            _ => None,
        }
    }

    pub(super) fn on_palette(&mut self, message: PaletteMsg) -> Vec<Effect> {
        if let PaletteMsg::MenuBar(message) = message {
            return self.on_menu_bar(message);
        }
        if let PaletteMsg::Lists(message) = message {
            return self.on_lists(message);
        }
        let Some(palette) = self.palette.as_mut() else {
            return Vec::new();
        };
        match message {
            PaletteMsg::Query(query) => palette.set_query(query),
            PaletteMsg::Pick(index) => {
                if let Some(action) = palette.action(index) {
                    return self.run_palette(action);
                }
            }
            PaletteMsg::MenuBar(_) | PaletteMsg::Lists(_) => {}
        }
        Vec::new()
    }

    /// Closes the palette and runs `action`: a chord as if pressed, a command for the active
    /// panel, or a dialog opened.
    fn run_palette(&mut self, action: Action) -> Vec<Effect> {
        self.palette = None;
        match action {
            Action::Press(chord) => self.on_key(chord, false),
            // A workspace's row applies it with its notes for the status bar (RC-100-68).
            Action::Run(command) => match *command {
                Command::ApplyWorkspace { id } => self.apply_workspace_now(id),
                // "Close all tabs" asks first (RC-100-92).
                Command::CloseAllTabs { .. } => self.close_all_tabs(self.active),
                Command::ScanFiles { .. } => self.start_scan(self.active),
                command => vec![Effect::Dispatch(self.active, vec![command])],
            },
            Action::Bound(command) => self.run_bound(*command),
            Action::Open(Surface::Settings) => self.apply(Message::Settings(SettingsMessage::Open)),
            Action::Open(Surface::Database) => self.apply(Message::Database(DatabaseMsg::Open)),
            Action::Open(Surface::Exchange(mode)) => {
                self.apply(Message::Database(DatabaseMsg::OpenMode(mode)))
            }
            Action::Open(Surface::About) => {
                self.apply(Message::Settings(SettingsMessage::OpenPage(Page::About)))
            }
            Action::Open(Surface::SettingsPage(page)) => {
                self.apply(Message::Settings(SettingsMessage::OpenPage(page)))
            }
            Action::Open(Surface::SettingsTab(tab)) => {
                self.apply(Message::Settings(SettingsMessage::OpenTab(tab)))
            }
            Action::Open(Surface::VaultPassword) => {
                self.apply(Message::VaultPassword(VaultPasswordMsg::Open))
            }
            Action::Open(Surface::Network(action)) => {
                self.apply(Message::Drive(DriveMessage::Run(self.active, action, None)))
            }
            Action::CenterDivider => self.apply(Message::Resize(ResizeMsg::Reset(Target::Divider))),
        }
    }
}

#[cfg(test)]
#[path = "palette_tests.rs"]
mod tests;
