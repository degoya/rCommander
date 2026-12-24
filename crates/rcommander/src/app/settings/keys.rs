//! The settings window's keys (split from `settings.rs` to keep it under 500 lines).

use super::{Page, SettingsDialog};
use crate::app::{
    App, Effect, Message,
    escape::{enter, escape},
    field_walk,
};

impl SettingsDialog {
    /// Another page or tab is shown: the search ends, the Themes tab's menu and the questions
    /// asked on the page left close (RC-130-55).
    pub(super) fn turned(&mut self) {
        self.themes.turned();
        self.plugins.removal = None;
        self.find.clear();
    }
}

impl App {
    /// While the dialog is open, keys and clicks belong to it: Escape closes it, Enter is OK (as
    /// in Total Commander), Tab and Shift+Tab walk the page's fields, Ctrl+Tab and Ctrl+Shift+Tab
    /// turn the page's tabs as in a Windows dialog; nothing reaches the panels.
    /// `None` for a message the dialog does not take.
    pub(in crate::app) fn settings_intercept(&mut self, message: &Message) -> Option<Vec<Effect>> {
        let busy = self.settings.as_ref()?.busy;
        // The import the Import page opened is over the dialog and has the keys.
        if self
            .connections
            .as_ref()
            .is_some_and(|manager| manager.over_settings())
        {
            return None;
        }
        // The Host keys page's own keys: its rows and the question before a removal; the Themes
        // tab's context menu and questions (RC-110-09, RC-130-55); the Plugins page's questions
        // (RC-110-55, RC-120-25, RC-130-55).
        if let Message::Key(chord) = message
            && let Some(effects) = self
                .host_keys_key(chord)
                .or_else(|| self.shortcuts_key(chord))
                .or_else(|| self.themes_key(chord))
                .or_else(|| self.plugins_key(chord))
        {
            return Some(effects);
        }
        if let Message::Key(chord) = message
            && let Some(effects) = self.settings_find_key(chord)
        {
            return Some(effects);
        }
        match message {
            Message::Key(chord) if *chord == escape() => {
                self.close_settings();
                Some(Vec::new())
            }
            Message::Key(chord) if *chord == enter() => Some(if busy {
                Vec::new()
            } else {
                self.save_settings(true)
            }),
            Message::Key(chord) if field_walk::tab(chord).is_some() => field_walk::walk_key(chord),
            Message::Key(chord) if chord.key == "Tab" && chord.ctrl && !chord.alt => {
                let dialog = self.settings.as_mut()?;
                if dialog.page == Page::About {
                    dialog.about.turn(chord.shift);
                } else {
                    let page = dialog.page;
                    dialog.turned();
                    self.settings_tabs.turn(page, chord.shift);
                }
                Some(self.store_settings_tabs())
            }
            Message::Key(_) | Message::Press => Some(Vec::new()),
            _ => None,
        }
    }
}
