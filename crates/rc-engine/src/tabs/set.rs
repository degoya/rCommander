//! The tabs of both panels as engine state: pure data, changed under the engine's state lock.
//!
//! The panel's [`PanelState`] is the active tab's live state; the tab keeps its own copy of
//! folder, sort, mode, view and shown terminal session only while another tab is shown, and
//! [`Tabs::sync`] brings it up to date before the panel moves to another tab. So every command
//! that works on a panel works on the active tab without knowing tabs exist.

use rc_term::TermId;
use rc_vfs::VfsPath;
use serde::{Deserialize, Serialize};

use super::{closed::ClosedTabs, frequent::FrequentFolder, history::History, title::titles};
use crate::{ListMode, PanelId, PanelState, PanelView, SortOrder, file_filter::FileFilter};

/// A tab's id: unique among both panels' tabs while the engine runs, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TabId(pub u64);

/// One tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub id: TabId,
    /// Its folder; the panel's own while the tab is active.
    pub path: VfsPath,
    pub sort: SortOrder,
    pub mode: ListMode,
    /// A locked tab keeps its folder: a new folder opens in a new tab.
    pub locked: bool,
    pub history: History,
    /// The entry the cursor stood on when the tab was left.
    pub cursor: Option<String>,
    /// The name a person gave the tab (`tabs.rename`, RC-100-92); `None` shows its folder's.
    pub title: Option<String>,
    /// Its file filter (Ctrl+F10, Ctrl+F11, Ctrl+F12; RC-100-92); the panel's own while the tab is
    /// active.
    pub file_filter: FileFilter,
    /// What it shows - files, its terminal or the tree (RC-120-04); the panel's own while the tab
    /// is active.
    pub view: PanelView,
    /// The terminal session it shows in its terminal view, kept while it shows its files; the
    /// panel's own while the tab is active. The sessions belong to their tab (RC-120-04).
    pub shown: Option<TermId>,
}

/// A tab as a command reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabView {
    pub id: TabId,
    /// The name a person gave the tab, else the folder's last part; told apart by its parent,
    /// or a number, where two are equal.
    pub title: String,
    pub path: VfsPath,
    pub locked: bool,
    /// Whether `title` is a name a person gave the tab (RC-100-92).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub renamed: bool,
    /// Whether the panel shows this tab.
    pub active: bool,
    /// Whether it came back at the start and nobody opened it yet (RC-130-14); selecting it does.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unconnected: bool,
}

/// One panel's tabs, never empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabSet {
    tabs: Vec<Tab>,
    active: usize,
}

impl TabSet {
    /// The tabs, left to right.
    #[must_use]
    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn tabs_mut(&mut self) -> &mut [Tab] {
        &mut self.tabs
    }

    /// Index of the tab the panel shows.
    #[must_use]
    pub fn active(&self) -> usize {
        self.active
    }

    /// Puts `tab` at place `index`, the last one when the row is shorter; the active tab stays
    /// active.
    pub(super) fn insert(&mut self, index: usize, tab: Tab) {
        let index = index.min(self.tabs.len());
        self.tabs.insert(index, tab);
        if index <= self.active {
            self.active += 1;
        }
    }

    pub fn active_tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    pub fn active_tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    /// Index of the tab `id`.
    #[must_use]
    pub fn index_of(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    /// A set read back; `None` for no tabs. The active index is clamped.
    #[must_use]
    pub fn from_tabs(tabs: Vec<Tab>, active: usize) -> Option<Self> {
        if tabs.is_empty() {
            return None;
        }
        let active = active.min(tabs.len() - 1);
        Some(Self { tabs, active })
    }
}

/// The tabs of both panels and the next free id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tabs {
    pub(super) sets: [TabSet; 2],
    next_id: u64,
    /// The tabs `tabs.reopen` brings back (RC-130-74).
    pub(super) closed: ClosedTabs,
    /// The most visited folders, most first, as last read (RC-100-92): the lower end of the
    /// history list.
    frequent: Vec<FrequentFolder>,
}

impl Tabs {
    /// One tab per panel, on the panels' folders.
    #[must_use]
    pub fn new(left: &PanelState, right: &PanelState) -> Self {
        let empty = || TabSet {
            tabs: Vec::new(),
            active: 0,
        };
        let mut tabs = Self {
            sets: [empty(), empty()],
            next_id: 1,
            closed: ClosedTabs::default(),
            frequent: Vec::new(),
        };
        for (panel, state) in [(PanelId::Left, left), (PanelId::Right, right)] {
            let tab = tabs.new_tab(state.path.clone(), state.sort, state.mode);
            tabs.sets[panel.index()].tabs.push(tab);
        }
        tabs
    }

    #[must_use]
    pub fn set(&self, panel: PanelId) -> &TabSet {
        &self.sets[panel.index()]
    }

    pub fn set_mut(&mut self, panel: PanelId) -> &mut TabSet {
        &mut self.sets[panel.index()]
    }

    /// A fresh unlocked tab on `path`.
    pub fn new_tab(&mut self, path: VfsPath, sort: SortOrder, mode: ListMode) -> Tab {
        Tab {
            id: self.next_tab_id(),
            history: History::new(path.clone()),
            path,
            sort,
            mode,
            locked: false,
            cursor: None,
            title: None,
            file_filter: FileFilter::All,
            view: PanelView::Files,
            shown: None,
        }
    }

    /// A copy of `tab` under a new id, unlocked as Total Commander copies a tab; it shows its
    /// files, the terminal sessions stay with `tab` (RC-120-04).
    pub fn copy_tab(&mut self, tab: &Tab) -> Tab {
        Tab {
            id: self.next_tab_id(),
            locked: false,
            view: PanelView::Files,
            shown: None,
            ..tab.clone()
        }
    }

    pub(super) fn next_tab_id(&mut self) -> TabId {
        let id = TabId(self.next_id);
        self.next_id += 1;
        id
    }

    /// Replaces a panel's tabs with ones read back, under new ids; a tab the panel has already
    /// keeps its id, and with it its terminal sessions (RC-120-04).
    pub fn replace(&mut self, panel: PanelId, mut set: TabSet) {
        let open: Vec<TabId> = self.set(panel).tabs.iter().map(|tab| tab.id).collect();
        let mut kept = Vec::new();
        for tab in &mut set.tabs {
            if open.contains(&tab.id) && !kept.contains(&tab.id) {
                kept.push(tab.id);
            } else {
                tab.id = self.next_tab_id();
            }
        }
        self.sets[panel.index()] = set;
    }

    /// The panel whose row has tab `tab`.
    #[must_use]
    pub fn panel_of(&self, tab: TabId) -> Option<PanelId> {
        PanelId::BOTH
            .into_iter()
            .find(|panel| self.set(*panel).index_of(tab).is_some())
    }

    /// Exchanges the two panels' tabs (Ctrl+Shift+U), the closed ones each can open again too.
    pub fn swap(&mut self) {
        self.sets.swap(0, 1);
        self.closed.swap();
    }

    /// Whether the panel's active tab is locked.
    #[must_use]
    pub fn locked(&self, panel: PanelId) -> bool {
        self.set(panel).active_tab().locked
    }

    /// The panel's active tab now shows `path`: a step of its history.
    pub fn visited(&mut self, panel: PanelId, path: &VfsPath) {
        self.set_mut(panel).active_tab_mut().history.visit(path);
    }

    /// Copies the panel's live state into its active tab, before the panel shows another tab or
    /// the tabs are read or stored; `shown` is the session the panel shows in its terminal view.
    pub fn sync(&mut self, panel: PanelId, state: &PanelState, shown: Option<TermId>) {
        let tab = self.set_mut(panel).active_tab_mut();
        tab.path.clone_from(&state.path);
        tab.sort = state.sort;
        tab.mode = state.mode;
        tab.cursor = state.cursor_entry().map(|entry| entry.name.clone());
        tab.file_filter.clone_from(&state.filter.files);
        tab.view = state.view;
        tab.shown = shown;
    }

    /// Adds `tab` right after the active one and makes it active; its index.
    pub fn insert_active(&mut self, panel: PanelId, tab: Tab) -> usize {
        let set = self.set_mut(panel);
        let at = set.active + 1;
        set.tabs.insert(at, tab);
        set.active = at;
        at
    }

    /// Adds `tab` after the last one, leaving the active tab as it is.
    pub fn push(&mut self, panel: PanelId, tab: Tab) {
        self.set_mut(panel).tabs.push(tab);
    }

    /// Makes the tab at `index` active.
    pub fn activate(&mut self, panel: PanelId, index: usize) {
        let set = self.set_mut(panel);
        set.active = index.min(set.tabs.len() - 1);
    }

    /// Removes the tab at `index` unless it is the last one; the removed tab. The active tab
    /// stays active; when it was the one removed, its right neighbour is, else its left one.
    pub fn remove(&mut self, panel: PanelId, index: usize) -> Option<Tab> {
        let set = self.set_mut(panel);
        if set.tabs.len() < 2 || index >= set.tabs.len() {
            return None;
        }
        let tab = set.tabs.remove(index);
        if index < set.active || set.active == set.tabs.len() {
            set.active -= 1;
        }
        Some(tab)
    }

    /// Moves the tab `tab` to place `to` (the last place when beyond it); the shown tab stays
    /// shown. The place it now has; `None` when the panel has no such tab.
    pub fn move_tab(&mut self, panel: PanelId, tab: TabId, to: usize) -> Option<usize> {
        let set = self.set_mut(panel);
        let from = set.index_of(tab)?;
        let shown = set.tabs[set.active].id;
        let to = to.min(set.tabs.len() - 1);
        let moved = set.tabs.remove(from);
        set.tabs.insert(to, moved);
        set.active = set.index_of(shown).unwrap_or(to);
        Some(to)
    }

    /// The panel's tabs as commands report them; the active one as `state` shows it. A tab a
    /// person named shows that name; the others their folders', told apart among themselves.
    #[must_use]
    pub fn views(&self, panel: PanelId, state: &PanelState) -> Vec<TabView> {
        let set = self.set(panel);
        let paths: Vec<&VfsPath> = set
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                if index == set.active {
                    &state.path
                } else {
                    &tab.path
                }
            })
            .collect();
        titles(&paths)
            .into_iter()
            .zip(set.tabs.iter().zip(paths))
            .enumerate()
            .map(|(index, (title, (tab, path)))| TabView {
                id: tab.id,
                renamed: tab.title.is_some(),
                title: tab.title.clone().unwrap_or(title),
                path: path.clone(),
                locked: tab.locked,
                active: index == set.active,
                unconnected: index == set.active && state.unconnected,
            })
            .collect()
    }

    /// Gives tab `tab` of `panel` the name `title`, or its folder's again with `None`; `false`
    /// when the panel has no such tab.
    pub fn rename(&mut self, panel: PanelId, tab: TabId, title: Option<String>) -> bool {
        let set = self.set_mut(panel);
        match set.index_of(tab) {
            Some(index) => {
                set.tabs[index].title = title;
                true
            }
            None => false,
        }
    }

    /// The tabs [`Tabs::close_all`] closes: every tab of `panel` but the active one, the locked
    /// ones only with `include_locked`.
    #[must_use]
    pub fn closing_all(&self, panel: PanelId, include_locked: bool) -> Vec<TabId> {
        let set = self.set(panel);
        let shown = set.tabs[set.active].id;
        set.tabs
            .iter()
            .filter(|tab| tab.id != shown && (!tab.locked || include_locked))
            .map(|tab| tab.id)
            .collect()
    }

    /// Closes every tab of `panel` but the active one, the locked ones only with
    /// `include_locked`, left to right; how many closed.
    pub fn close_all(&mut self, panel: PanelId, include_locked: bool) -> usize {
        let closing = self.closing_all(panel, include_locked);
        for tab in &closing {
            // Each at the place it has now, so that opening them again in turn restores the row.
            if let Some(index) = self.set(panel).index_of(*tab) {
                self.close(panel, index);
            }
        }
        closing.len()
    }

    /// The most visited folders, most first, as last read.
    #[must_use]
    pub fn frequent(&self) -> &[FrequentFolder] {
        &self.frequent
    }

    /// The most visited folders as read now.
    pub fn set_frequent(&mut self, frequent: Vec<FrequentFolder>) {
        self.frequent = frequent;
    }

    /// Every tab of `panel` takes `filter`, the closed ones it can open again too
    /// (`tabs.filter_per_tab` off: one filter per panel).
    pub fn filter_all(&mut self, panel: PanelId, filter: &FileFilter) {
        let open = self.sets[panel.index()].tabs.iter_mut();
        for tab in open.chain(self.closed.tabs_mut(panel)) {
            tab.file_filter.clone_from(filter);
        }
    }
}

#[cfg(test)]
#[path = "set_tests.rs"]
mod tests;
