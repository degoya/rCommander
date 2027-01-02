//! Another place for a tab in its tab bar (RC-010-24), as in Total Commander: dragged there - the
//! bar's block does that and says where to -, or Ctrl+Up and Ctrl+Down in the list of the tabs.
//! `tabs.move` puts it there, so MCP and the stored tabs see the new order. A locked tab moves like
//! any other. With `tabs.drag_reorder` off a press on a tab shows it at once and nothing is dragged.
//! That setting and `keys.context_menu_shortcuts` (the keys beside the menus' entries,
//! `context_menu/keys.rs`) are read here, at the start and on every change.

use iced::Task;
use rc_db::Db;
use rc_engine::{
    Command, MoveTabRequest, PanelId, TabId,
    settings::{CONTEXT_MENU_KEYS_KEY, TAB_DRAG_KEY, stored_bool},
};

use super::TabsMessage;
use crate::app::{App, Effect, Message, context_menu::keys};

/// Whether the setting `key` is one read here.
fn concerns(key: &str) -> bool {
    key == TAB_DRAG_KEY || key == CONTEXT_MENU_KEYS_KEY
}

/// `tabs.drag_reorder` and `keys.context_menu_shortcuts`.
async fn load(db: Db) -> (bool, bool) {
    (
        stored_bool(&db, TAB_DRAG_KEY).await,
        stored_bool(&db, CONTEXT_MENU_KEYS_KEY).await,
    )
}

impl App {
    /// Reads the two settings (the start, and after one changed).
    pub(in crate::app) fn tabs_settings_task(&self) -> Task<Message> {
        let Some(db) = self.db.clone() else {
            return Task::none();
        };
        Task::perform(load(db), |(drag, keys)| {
            Message::Tabs(TabsMessage::Settings { drag, keys })
        })
    }

    /// The engine stored the setting `key`: one of the two is read again (RC-010-24).
    pub(in crate::app) fn tabs_setting_changed(&self, key: &str) -> Vec<Effect> {
        if concerns(key) {
            vec![Effect::Task(self.tabs_settings_task())]
        } else {
            Vec::new()
        }
    }

    /// The settings were read.
    pub(super) fn tabs_settings(&mut self, drag: bool, menu_keys: bool) {
        self.tabs.no_drag = !drag;
        keys::set_shown(menu_keys);
    }

    /// `tab` of `panel` goes to place `to` of its row.
    pub(super) fn move_tab(&self, panel: PanelId, tab: TabId, to: usize) -> Vec<Effect> {
        let command = Command::MoveTab(MoveTabRequest {
            panel: Some(panel),
            tab,
            to,
        });
        vec![Effect::Dispatch(panel, vec![command])]
    }
}

#[cfg(test)]
#[path = "reorder_tests.rs"]
mod tests;
