//! The small menus of the tabs: the folder history (Alt+Down), the hotlist (Ctrl+D), a tab's
//! own menu (a right click on the tab), the list of all tabs behind `»` (RC-010-21, also
//! Ctrl+Shift+A) and the list of a panel's terminal sessions (Ctrl+Shift+A while the panel shows
//! its terminal, RC-080-16). Pure data, so the keys are tested without a window.
//!
//! As Total Commander's popups, with every drawn menu's keys (`app/popup.rs`): the arrows, Home
//! and End move and wrap at the end, Enter or Space takes the row, a letter takes the one row
//! starting with it or moves to the next of several (`menu_letter`), Escape closes. A row without
//! an action (a hotlist folder) is a heading the cursor skips. In the lists of tabs and sessions
//! Delete closes the row's tab or session, and Shift+F10 or the context-menu key open a tab's own
//! menu; in the list of tabs Ctrl+Up and Ctrl+Down move the row's tab one place, as dragging it in
//! the tab bar does (RC-010-24).

use rc_engine::{Chord, HotlistEntry, PanelId, TabId, TabView, TermId, VfsPath, shown_path};

use crate::{
    app::popup::{self, Key, Menu},
    i18n::t,
};

/// What taking a row does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PopupAction {
    /// Show entry `index` of the tab's history.
    HistoryJump(usize),
    /// Open a hotlist entry.
    OpenHotlist(i64),
    /// Add the panel's folder to the hotlist.
    AddCurrent,
    /// Open the hotlist dialog.
    Configure,
    /// Show a tab (the list of all tabs).
    SelectTab(TabId),
    LockTab(TabId),
    CopyTab(TabId),
    CloseTab(TabId),
    /// Open the panel's last closed tab again (RC-130-74).
    ReopenTab,
    /// Show a terminal session (the list of sessions).
    ShowTerminal(TermId),
    CloseTerminal(TermId),
    /// Show the panel in this view: full, brief, a column set, the comments (RC-100-90).
    View(rc_engine::ListMode),
    /// Open the Columns tab of the settings.
    ConfigureColumns,
    /// Show one of the most visited folders by its index (RC-100-92).
    OpenFrequent(usize),
    /// Ask for a tab's own name (RC-100-92).
    RenameTab(TabId),
    /// Show a tab's server files as root, or as the login user again (RC-120-78).
    RootFiles(TabId, bool),
    /// Close every tab of the panel but the shown one (RC-100-92), asking first.
    CloseAllTabs,
    /// Close them now, the locked ones too with `true`.
    CloseAllNow(bool),
}

/// One row of a popup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PopupRow {
    pub label: String,
    /// A second, dimmer text after the label (a tab's full path); empty for none.
    pub detail: String,
    /// The key that runs the same, right-aligned (the tab's menu, RC-010-24).
    pub key: Option<String>,
    /// How far it is indented: the hotlist folders it is in.
    pub depth: usize,
    /// `None` for a heading.
    pub action: Option<PopupAction>,
    /// The folder the tab shows (in the history), the shown tab (in the list of tabs).
    pub current: bool,
}

impl popup::Entry for PopupRow {
    fn enabled(&self) -> bool {
        self.action.is_some()
    }

    fn label(&self) -> Option<&str> {
        Some(&self.label)
    }
}

/// An open popup of a panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Popup {
    pub panel: PanelId,
    /// The rows and the one the keyboard is on.
    pub rows: Menu<PopupRow>,
}

/// What a key does to a popup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PopupKey {
    /// The popup stays (the cursor may have moved).
    Stay,
    Close,
    /// The row's action is taken; the popup closes.
    Take(PopupAction),
    /// The menu of this tab opens in the popup's place.
    TabMenu(TabId),
    /// This tab moved to this place of its row; the popup stays, its rows already moved.
    MoveTab(TabId, usize),
}

pub(super) fn row(label: String, depth: usize, action: Option<PopupAction>) -> PopupRow {
    PopupRow {
        label,
        detail: String::new(),
        key: None,
        depth,
        action,
        current: false,
    }
}

impl Popup {
    /// The history of `panel`'s shown tab, newest first, the cursor on the folder shown.
    pub fn history(panel: PanelId, entries: &[VfsPath], current: usize) -> Self {
        let rows: Vec<PopupRow> = entries
            .iter()
            .enumerate()
            .rev()
            .map(|(index, path)| PopupRow {
                current: index == current,
                ..row(
                    path.path.display().to_string(),
                    0,
                    Some(PopupAction::HistoryJump(index)),
                )
            })
            .collect();
        Self::on_current(panel, rows)
    }

    /// `rows` with the cursor on the current one (the folder or the tab shown), else on the first
    /// row with an action.
    pub(super) fn on_current(panel: PanelId, rows: Vec<PopupRow>) -> Self {
        let cursor = rows.iter().position(|row| row.current).unwrap_or(0);
        Self {
            panel,
            rows: Menu::at(rows, cursor),
        }
    }

    /// The hotlist in menu order, then "add current folder" and "configure".
    pub fn hotlist(panel: PanelId, items: &[HotlistEntry]) -> Self {
        let depths = super::editor::depths(items);
        let mut rows: Vec<PopupRow> = items
            .iter()
            .zip(depths)
            .map(|(item, depth)| {
                let action = (!item.folder).then_some(PopupAction::OpenHotlist(item.id));
                row(item.name.clone(), depth, action)
            })
            .collect();
        if rows.is_empty() {
            rows.push(row(t!("hotlist.empty").to_owned(), 0, None));
        }
        rows.push(row(
            t!("hotlist.add_current").to_owned(),
            0,
            Some(PopupAction::AddCurrent),
        ));
        rows.push(row(
            t!("hotlist.configure").to_owned(),
            0,
            Some(PopupAction::Configure),
        ));
        Self {
            panel,
            rows: Menu::new(rows),
        }
    }

    /// The menu of tab `tab` of `panel`, each entry with the key `key_of` gives its registry
    /// command (RC-010-24). `root` is whether a tab on an SSH server shows its files as root
    /// (RC-120-78); `None` for every other tab. With nothing to open again (`reopens`, RC-130-74)
    /// that entry is grey.
    pub fn tab_menu(
        panel: PanelId,
        tab: TabId,
        locked: bool,
        root: Option<bool>,
        reopens: bool,
        key_of: impl Fn(&str) -> Option<String>,
    ) -> Self {
        let lock = if locked {
            t!("tabs.menu_unlock")
        } else {
            t!("tabs.menu_lock")
        };
        let entries = [
            (lock, "tabs.lock", PopupAction::LockTab(tab)),
            (
                t!("tabs.menu_copy"),
                "tabs.copy_to_other",
                PopupAction::CopyTab(tab),
            ),
            (
                t!("tabs.menu_close"),
                "tabs.close",
                PopupAction::CloseTab(tab),
            ),
            (
                t!("tabs.menu_reopen"),
                "tabs.reopen",
                PopupAction::ReopenTab,
            ),
            // RC-100-92: Total Commander's "Rename tab..." and "Close all tabs".
            (
                t!("tabs.menu_rename"),
                "tabs.rename",
                PopupAction::RenameTab(tab),
            ),
            (
                t!("tabs.menu_close_all"),
                "tabs.close_all",
                PopupAction::CloseAllTabs,
            ),
        ];
        let turn = root.map(|root| {
            let label = if root {
                t!("tabs.menu_login")
            } else {
                t!("tabs.menu_root")
            };
            (
                label,
                "panel.root_files",
                PopupAction::RootFiles(tab, !root),
            )
        });
        let rows = entries
            .into_iter()
            .chain(turn)
            .map(|(label, command, action)| PopupRow {
                key: key_of(command),
                ..row(
                    label.to_owned(),
                    0,
                    Some(action).filter(|action| reopens || *action != PopupAction::ReopenTab),
                )
            })
            .collect();
        Self {
            panel,
            rows: Menu::new(rows),
        }
    }

    /// The question of "Close all tabs" (RC-100-92): keep the locked tabs, or close them too;
    /// Escape keeps every tab.
    pub fn close_all(panel: PanelId) -> Self {
        let rows = vec![
            row(t!("tabs.close_all_question").to_owned(), 0, None),
            row(
                t!("tabs.close_all_keep_locked").to_owned(),
                0,
                Some(PopupAction::CloseAllNow(false)),
            ),
            row(
                t!("tabs.close_all_with_locked").to_owned(),
                0,
                Some(PopupAction::CloseAllNow(true)),
            ),
        ];
        Self {
            panel,
            rows: Menu::new(rows),
        }
    }

    /// Whether this is the question of "Close all tabs" and no menu.
    pub fn asks(&self) -> bool {
        let answers = |row: &PopupRow| matches!(row.action, Some(PopupAction::CloseAllNow(_)));
        self.rows.entries.iter().any(answers)
    }

    /// Every tab of `panel` in the row's order, a locked one marked, each with its full path;
    /// the cursor on the tab shown.
    pub fn tabs(panel: PanelId, tabs: &[TabView]) -> Self {
        let rows: Vec<PopupRow> = tabs
            .iter()
            .map(|tab| {
                let label = if tab.locked {
                    t!("tabs.locked", title = tab.title)
                } else {
                    tab.title.clone()
                };
                let path = shown_path(&tab.path).display().to_string();
                PopupRow {
                    detail: super::root::tip(tab, Some(path)).unwrap_or_default(),
                    current: tab.active,
                    ..row(label, 0, Some(PopupAction::SelectTab(tab.id)))
                }
            })
            .collect();
        Self::on_current(panel, rows)
    }

    /// The terminal sessions of `panel` - each its id, its title and whether the panel shows it
    /// - in the bar's order, the cursor on the one shown.
    pub fn sessions(
        panel: PanelId,
        sessions: impl IntoIterator<Item = (TermId, String, bool)>,
    ) -> Self {
        let rows: Vec<PopupRow> = sessions
            .into_iter()
            .map(|(terminal, title, shown)| PopupRow {
                current: shown,
                ..row(title, 0, Some(PopupAction::ShowTerminal(terminal)))
            })
            .collect();
        Self::on_current(panel, rows)
    }

    /// What `chord` does.
    pub fn key(&mut self, chord: &Chord) -> PopupKey {
        if let Some(key) = self.rows.letter(chord) {
            return self.outcome(key);
        }
        let plain = !chord.ctrl && !chord.alt;
        let row_action = self.rows.current().and_then(|row| row.action.clone());
        let menu_key = chord.key == "ContextMenu" || (chord.key == "F10" && chord.shift);
        if plain && menu_key {
            return match row_action {
                Some(PopupAction::SelectTab(tab)) => PopupKey::TabMenu(tab),
                _ => PopupKey::Stay,
            };
        }
        match chord.key.as_str() {
            "Delete" if plain && !chord.shift => match row_action {
                Some(PopupAction::SelectTab(tab)) => PopupKey::Take(PopupAction::CloseTab(tab)),
                Some(PopupAction::ShowTerminal(terminal)) => {
                    PopupKey::Take(PopupAction::CloseTerminal(terminal))
                }
                _ => PopupKey::Stay,
            },
            "ArrowUp" | "ArrowDown" if chord.ctrl && !chord.alt && !chord.shift => {
                self.move_row(chord.key == "ArrowDown")
            }
            // Alt+Down again closes the history, as it opened it.
            "ArrowDown" if chord.alt => PopupKey::Close,
            _ => {
                let key = self.rows.key(chord);
                self.outcome(key)
            }
        }
    }

    /// What a key of the rows (`app/popup.rs`) does: a row taken is its action.
    fn outcome(&self, key: Key) -> PopupKey {
        match key {
            Key::Stay | Key::Pass => PopupKey::Stay,
            Key::Close => PopupKey::Close,
            Key::Take(index) => self.take(index),
        }
    }

    /// A click on row `index`.
    pub fn take(&self, index: usize) -> PopupKey {
        match self
            .rows
            .entries
            .get(index)
            .and_then(|row| row.action.clone())
        {
            Some(action) => PopupKey::Take(action),
            None => PopupKey::Stay,
        }
    }

    /// Ctrl+Up or Ctrl+Down on a row of the list of tabs: its tab moves one place, the cursor
    /// with it; nothing at an end or in another popup.
    fn move_row(&mut self, down: bool) -> PopupKey {
        let Some(PopupAction::SelectTab(tab)) =
            self.rows.current().and_then(|row| row.action.clone())
        else {
            return PopupKey::Stay;
        };
        let cursor = self.rows.cursor;
        let to = if down {
            cursor + 1
        } else {
            match cursor.checked_sub(1) {
                Some(to) => to,
                None => return PopupKey::Stay,
            }
        };
        if to >= self.rows.entries.len() {
            return PopupKey::Stay;
        }
        self.rows.entries.swap(cursor, to);
        self.rows.cursor = to;
        PopupKey::MoveTab(tab, to)
    }
}

#[cfg(test)]
#[path = "popup_tests.rs"]
mod tests;
