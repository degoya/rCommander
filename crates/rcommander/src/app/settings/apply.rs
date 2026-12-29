//! What the window applies at once when a setting changes - the theme, the stripes, the fonts,
//! the colour themes and the colours by file type (RC-100-50, RC-100-43),
//! the menu bar, the drive lines, the keys (RC-100-21) and whether Cmd is Ctrl on macOS
//! (RC-100-49) - and the light or dark look. Split from `settings.rs` to keep it
//! under 500 lines (RC-100-09).

use iced::{Task, system, theme::Mode as SystemMode};
use rc_engine::Keymap;
use rc_engine::settings::{
    ALTERNATE_ROWS_KEY, DOS_TIGHT_LINES_KEY, EASY_VIEW_KEY, INACTIVE_CURSOR_OUTLINE_KEY,
    KEYMAP_KEY, LIST_FONT_KEY, LIST_FONT_SIZE_KEY, MACOS_CMD_AS_CTRL_KEY, MARK_HIDDEN_KEY,
    MENU_BAR_KEY, MENU_BAR_STYLE_KEY, NAME_CUT_KEY, NAME_TIP_DELAY_KEY, ROW_SPACING_KEY,
    SELECT_FOLDERS_KEY, TERMINAL_FONT_KEY, TERMINAL_FONT_SIZE_KEY, THEME_KEY, VIEWER_FONT_KEY,
    VIEWER_FONT_SIZE_KEY, stored_bool,
};

use super::{SettingsMessage, save, themes_page, wrap};
use crate::{
    app::{App, Effect, Message, drive_bar},
    theme::ThemeChoice,
};

impl App {
    /// The engine stored a setting: the window applies what it shows at once.
    pub(in crate::app) fn setting_changed(&mut self, key: &str) -> Vec<Effect> {
        if key == ALTERNATE_ROWS_KEY {
            return vec![Effect::Task(self.stripes_task())];
        }
        if key == INACTIVE_CURSOR_OUTLINE_KEY {
            return vec![Effect::Task(self.cursor_outline_task())];
        }
        if FONT_KEYS.contains(&key) {
            return vec![Effect::Task(self.fonts_task())];
        }
        if themes_page::concerns(key) {
            return vec![Effect::Task(self.themes_task())];
        }
        // The easy view (RC-130-103): everything it covers is read again.
        if key == EASY_VIEW_KEY {
            return vec![Effect::Task(Task::batch([
                self.button_bar_settings_task(),
                self.dock_setting_task(key),
                self.tree_settings_task(Some(key)),
            ]))];
        }
        // The button bars and the bars of the window they show or hide (RC-100-87).
        if crate::app::button_bar::concerns(key) {
            return vec![Effect::Task(self.button_bar_settings_task())];
        }
        if key == MENU_BAR_KEY || key == MENU_BAR_STYLE_KEY {
            return vec![Effect::Task(self.menu_bar_task())];
        }
        if key == KEYMAP_KEY || key == MACOS_CMD_AS_CTRL_KEY {
            return vec![Effect::Task(self.keymap_task())];
        }
        if drive_bar::line_concerns(key) {
            return vec![Effect::Task(self.drive_line_task())];
        }
        if drive_bar::favorites_concerns(key) {
            return vec![Effect::Task(self.favorites_task())];
        }
        if crate::app::checksum::enter_concerns(key) {
            return vec![Effect::Task(self.checksum_enter_task())];
        }
        if crate::app::terminal_copy::concerns(key) {
            return vec![Effect::Task(self.terminal_copy_task())];
        }
        // The search in a terminal's output (RC-130-88).
        if crate::app::terminal_pane::find::concerns(key) {
            return vec![Effect::Task(self.find_task())];
        }
        if key == rc_engine::settings::WARN_SECRET_PROMPT_KEY {
            return vec![Effect::Task(self.login_scripts_warn_task())];
        }
        // The box of the Num+ and Num- prompt, and the dialog's own switch (RC-130-92).
        if key == SELECT_FOLDERS_KEY {
            return vec![Effect::Task(self.select_folders_task())];
        }
        // The separate tree and when a panel follows a tree (RC-100-88).
        if crate::app::tree::concerns(key) {
            return vec![Effect::Task(self.tree_settings_task(Some(key)))];
        }
        // The rules the context menu offers (RC-100-91).
        if crate::app::associations::concerns(key) {
            return vec![Effect::Task(self.associations_task())];
        }
        // The virus check's switch and the scanner's address (RC-130-64).
        if crate::app::scan::concerns(key) {
            return self.scan_setting_changed();
        }
        // The start switch in the workspaces' window shows the same setting (RC-120-79).
        if key == rc_engine::workspaces::ON_START_KEY {
            return vec![Effect::Task(self.workspaces_task())];
        }
        // The columns content plugins fill go and come with the plugins (RC-120-42).
        if key == rc_engine::settings::PLUGINS_ENABLED_KEY {
            return vec![Effect::Task(self.content_task())];
        }
        // The thumbnails' size, caches and sources (RC-100-89).
        if crate::app::thumbnails::concerns(key) {
            return vec![Effect::Task(self.thumbnail_settings_task())];
        }
        let (true, Some(db)) = (key == THEME_KEY, self.db.clone()) else {
            return self.tabs_setting_changed(key);
        };
        let task = Task::perform(save::theme(db), |choice| {
            wrap(SettingsMessage::Theme(choice))
        });
        vec![Effect::Task(task)]
    }

    /// Reads whether the inactive panel's cursor row is outlined (RC-110-96).
    pub(in crate::app) fn cursor_outline_task(&self) -> Task<Message> {
        let Some(db) = self.db.clone() else {
            return Task::none();
        };
        Task::perform(
            async move { stored_bool(&db, INACTIVE_CURSOR_OUTLINE_KEY).await },
            |on| wrap(SettingsMessage::CursorOutline(on)),
        )
    }

    /// Reads whether the lists and tables are striped, whether the inactive cursor is outlined,
    /// the fonts and the themes they are drawn in and what the drive lines show (the start reads
    /// all five here).
    pub(in crate::app) fn stripes_task(&self) -> Task<Message> {
        let Some(db) = self.db.clone() else {
            return Task::none();
        };
        let stripes = Task::perform(save::alternate_rows(db), |on| {
            wrap(SettingsMessage::Stripes(on))
        });
        Task::batch([
            stripes,
            self.cursor_outline_task(),
            self.fonts_task(),
            self.themes_task(),
            self.drive_line_task(),
        ])
    }

    /// Reads the chosen fonts and resolves them against the installed ones (RC-010-17).
    fn fonts_task(&self) -> Task<Message> {
        let Some(db) = self.db.clone() else {
            return Task::none();
        };
        Task::perform(save::fonts(db), |fonts| {
            wrap(SettingsMessage::Fonts(Box::new(fonts)))
        })
    }

    /// Reads the keymap in force: the standard with the stored deviations (RC-100-21); and
    /// whether Cmd is Ctrl on macOS (RC-100-49), taken before the keymap comes back, so the
    /// keys and their labels change together.
    fn keymap_task(&self) -> Task<Message> {
        let engine = self.engine.clone();
        let db = self.db.clone();
        let read = async move {
            if let Some(db) = db {
                crate::keymap::set_cmd_as_ctrl(stored_bool(&db, MACOS_CMD_AS_CTRL_KEY).await);
            }
            engine.keymap().await
        };
        Task::perform(read, |keymap| {
            wrap(SettingsMessage::Keymap(Box::new(keymap)))
        })
    }

    /// The keymap in force, read: the keys run it from now, and the palette, the context menus
    /// and the function-key bar read it; the menu bar's entries show its keys, and the terminals
    /// leave the chords it names to the window.
    pub(in crate::app) fn keymap_read(&mut self, keymap: Keymap) -> Vec<Effect> {
        self.keymap = keymap;
        self.reserve_terminal_keys();
        vec![Effect::Task(self.relabel_menu_bar())]
    }

    /// Light, dark or the system's look; the system's is asked for again, as it may have changed
    /// while it was not followed.
    pub(in crate::app) fn set_theme(&mut self, choice: ThemeChoice) -> Vec<Effect> {
        self.follow_system = choice == ThemeChoice::System;
        self.dark = choice.is_dark(self.system_dark);
        // The terminals take the colours of the mode's theme (RC-100-50).
        self.restyle_terminals();
        if self.follow_system {
            return vec![Effect::Task(system::theme().map(Message::SystemTheme))];
        }
        Vec::new()
    }

    /// The system's light or dark mode, reported at the start and on every change.
    pub(in crate::app) fn system_theme(&mut self, mode: SystemMode) {
        match mode {
            SystemMode::Dark => self.system_dark = true,
            SystemMode::Light => self.system_dark = false,
            SystemMode::None => return,
        }
        if self.follow_system {
            self.dark = self.system_dark;
        }
    }
}

/// The settings that choose a font or its size (RC-010-17), how the lists shorten a name, and
/// whether DOS text's lines are as tall as the viewer font's block; the list row spacing too.
const FONT_KEYS: [&str; 11] = [
    DOS_TIGHT_LINES_KEY,
    LIST_FONT_KEY,
    LIST_FONT_SIZE_KEY,
    MARK_HIDDEN_KEY,
    NAME_CUT_KEY,
    NAME_TIP_DELAY_KEY,
    ROW_SPACING_KEY,
    TERMINAL_FONT_KEY,
    TERMINAL_FONT_SIZE_KEY,
    VIEWER_FONT_KEY,
    VIEWER_FONT_SIZE_KEY,
];
