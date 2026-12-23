//! The `tabs.*` commands: open, close, select, step through, lock, copy and move tabs.
//!
//! A folder is listed before the state lock is taken, as `panel.navigate` does; the tab a
//! command names is found again by its id afterwards, so a command that ran in between only
//! costs a `tab_not_found`.

use std::sync::Arc;

use rc_vfs::{Entry, VfsPath};

use super::{
    Tab, TabId, TabView, Tabs, TabsError,
    requests::{LockTabRequest, MoveTabRequest, NextTabRequest, OpenTabRequest, TabRequest},
};
use crate::{
    ArchiveInfo, Engine, EngineError, EngineEvent, ListMode, Outcome, PanelChange, PanelId,
    PanelState, PanelView, SortOrder, State, commands::resolve_path, drives::drive_key,
    state::list_sorted,
};

/// The panel `id` and the tabs, borrowed apart.
pub(super) fn split(state: &mut State, id: PanelId) -> (&mut PanelState, &mut Tabs) {
    let panel = match id {
        PanelId::Left => &mut state.left,
        PanelId::Right => &mut state.right,
    };
    (panel, &mut state.tabs)
}

impl State {
    /// Copies the live state of panel `id` into its active tab: its folder, list, view and the
    /// terminal session it shows (RC-120-04).
    pub(crate) fn sync_tab(&mut self, id: PanelId) {
        let shown = self.shown[id.index()];
        let (panel, tabs) = split(self, id);
        tabs.sync(id, panel, shown);
    }

    /// What panel `id` shows: its view and the session of its terminal view.
    pub(crate) fn looks(&self, id: PanelId) -> (PanelView, Option<rc_term::TermId>) {
        (self.panel(id).view, self.shown[id.index()])
    }
}

/// The state of a panel that shows `path` in another tab: the remembered selection stays the
/// panel's; sort, mode and `view` are the tab's (`entries` are listed in `sort` order; each tab
/// shows its own files or terminal, RC-120-04), the cursor returns to `cursor` when that entry
/// is still there.
pub(super) fn tab_state(
    previous: &PanelState,
    path: VfsPath,
    entries: Vec<Entry>,
    (sort, mode): (SortOrder, ListMode),
    view: PanelView,
    show_hidden: bool,
    cursor: Option<&str>,
) -> PanelState {
    let mut next = PanelState::showing(path, entries);
    next.view = view;
    next.sort = sort;
    next.mode = mode;
    next.show_hidden = show_hidden;
    next.remembered = previous.remembered.clone();
    if let Some(index) = cursor.and_then(|name| next.index_of(name)) {
        next.cursor = index;
    }
    next
}

impl Engine {
    /// `tabs.list`.
    pub(crate) fn list_tabs(&self, panel: Option<PanelId>) -> Outcome {
        self.tabs_outcome(self.resolve(panel))
    }

    /// The tabs of panel `id` as commands answer them.
    pub(crate) fn tabs_outcome(&self, id: PanelId) -> Outcome {
        Outcome::Tabs {
            panel: id,
            tabs: self.tabs(id),
        }
    }

    /// A panel's tabs, left to right, as `tabs.list` answers them: what the window draws.
    #[must_use]
    pub fn tabs(&self, panel: PanelId) -> Vec<TabView> {
        // Read first: the state and the sessions are never locked together.
        let (views, shells) = {
            let state = self.state();
            let views = state.tabs.views(panel, state.panel(panel));
            let shells = views
                .iter()
                .filter_map(|view| Some((view.id, state.shown_shell(view.id)?)))
                .collect();
            (views, shells)
        };
        self.name_server_tabs(views, &shells)
    }

    /// The folder under the cursor of panel `id`, or the panel's own when the cursor is on a
    /// file or the folder is empty.
    pub(crate) fn cursor_dir(&self, id: PanelId) -> VfsPath {
        let state = self.state();
        let panel = state.panel(id);
        match panel.cursor_entry().filter(|entry| entry.is_dir_like()) {
            Some(entry) => resolve_path(&panel.path, &entry.name),
            None => panel.path.clone(),
        }
    }

    /// `tabs.open`: a new tab after the active one, which it becomes.
    pub(crate) async fn open_tab(&self, request: OpenTabRequest) -> Result<Outcome, EngineError> {
        let source = self.resolve(request.panel);
        let path = match request.path {
            Some(path) => {
                let current = self.state().panel(source).path.clone();
                resolve_path(&current, &path)
            }
            None if request.cursor => self.cursor_dir(source),
            None => self.state().panel(source).path.clone(),
        };
        let target = if request.other {
            source.other()
        } else {
            source
        };
        self.open_tab_at(target, path).await
    }

    /// Panel `id` shows `path` in a new tab after its active one, with the active tab's sort
    /// and mode, on its files: a terminal stays with the tab it belongs to (RC-120-04). A locked
    /// tab sends every new folder here.
    pub(crate) async fn open_tab_at(
        &self,
        id: PanelId,
        path: VfsPath,
    ) -> Result<Outcome, EngineError> {
        let (sort, mode, show_hidden, files) = {
            let state = self.state();
            let panel = state.panel(id);
            (
                panel.sort,
                panel.mode,
                state.show_hidden,
                panel.filter.files.clone(),
            )
        };
        let vfs = self.vfs(&path)?;
        let entries = list_sorted(&vfs, &path, sort, show_hidden).await?;
        let archive = self.archive_info(&path).await;
        let drive = drive_key(&path, &self.inner.drives.roots());
        let turned = {
            let mut guard = self.state();
            let state = &mut *guard;
            if let Some(drive) = drive {
                state.last_shown.insert(drive.clone(), path.clone());
                state.last_dirs[id.index()].insert(drive, path.clone());
            }
            state.sync_tab(id);
            let before = state.looks(id);
            let (panel, tabs) = split(state, id);
            let mut tab = tabs.new_tab(path.clone(), sort, mode);
            // A new tab shows the files the panel shows (RC-100-92).
            tab.file_filter.clone_from(&files);
            tabs.insert_active(id, tab);
            let listing = (sort, mode);
            *panel = tab_state(
                panel,
                path,
                entries,
                listing,
                PanelView::Files,
                show_hidden,
                None,
            );
            panel.set_file_filter(files);
            panel.archive = archive;
            state.shown[id.index()] = None;
            state.looks(id) != before
        };
        self.tab_shown(id, turned);
        self.columns_follow(id, false).await;
        Ok(self.tabs_outcome(id))
    }

    /// Panel `id` shows another tab: announced as navigated and, when the tab shows another
    /// view or terminal session (`turned`), as a new view too, so the window shows the tab's
    /// terminal or its files (RC-120-04).
    pub(super) fn tab_shown(&self, id: PanelId, turned: bool) {
        self.publish(EngineEvent::Panel {
            panel: id,
            change: PanelChange::Navigated,
        });
        if turned {
            self.publish(EngineEvent::Panel {
                panel: id,
                change: PanelChange::View,
            });
        }
    }

    /// `tabs.select`: the panel shows tab `tab`, in its folder or, when that is gone, the
    /// nearest folder above it that is still there - its files or its own terminal, as the tab
    /// was left (RC-120-04). A tab switch sends no shell anywhere: each stays where it is.
    pub(crate) async fn select_tab(
        &self,
        panel: Option<PanelId>,
        tab: TabId,
    ) -> Result<Outcome, EngineError> {
        let id = self.resolve(panel);
        let (target, show_hidden) = {
            let state = self.state();
            let set = state.tabs.set(id);
            let index = set.index_of(tab).ok_or(TabsError::TabNotFound { tab })?;
            if index == set.active() {
                (None, state.show_hidden)
            } else {
                (Some(set.tabs()[index].clone()), state.show_hidden)
            }
        };
        let Some(target) = target else {
            return Ok(self.tabs_outcome(id));
        };
        if target.path.backend.connection_id().is_some() {
            // A server's backend goes when it is idle; its tab logs in again when shown.
            self.open_vfs(&target.path, self.announces_locked_vault())
                .await?;
        }
        let (path, entries, archive) = self
            .list_nearest(&target.path, target.sort, show_hidden)
            .await?;
        let turned = {
            let mut guard = self.state();
            let state = &mut *guard;
            let index = state
                .tabs
                .set(id)
                .index_of(tab)
                .ok_or(TabsError::TabNotFound { tab })?;
            state.sync_tab(id);
            let before = state.looks(id);
            let (panel, tabs) = split(state, id);
            tabs.activate(id, index);
            if path != target.path {
                tabs.visited(id, &path);
            }
            let shown = tabs.set_mut(id).active_tab_mut();
            shown.path.clone_from(&path);
            let listing = (shown.sort, shown.mode);
            let cursor = shown.cursor.take();
            let files = shown.file_filter.clone();
            let (view, terminal) = (shown.view, shown.shown);
            *panel = tab_state(
                panel,
                path,
                entries,
                listing,
                view,
                show_hidden,
                cursor.as_deref(),
            );
            panel.set_file_filter(files);
            panel.archive = archive;
            state.shown[id.index()] = terminal;
            state.looks(id) != before
        };
        self.tab_shown(id, turned);
        self.columns_follow(id, false).await;
        Ok(self.tabs_outcome(id))
    }

    /// `tabs.next`: the tab right of the active one (left with `backwards`), round at the ends.
    pub(crate) async fn next_tab(&self, request: NextTabRequest) -> Result<Outcome, EngineError> {
        let id = self.resolve(request.panel);
        let next = {
            let state = self.state();
            let set = state.tabs.set(id);
            let count = set.tabs().len();
            let index = if request.backwards {
                (set.active() + count - 1) % count
            } else {
                (set.active() + 1) % count
            };
            set.tabs()[index].id
        };
        self.select_tab(Some(id), next).await
    }

    /// `tabs.close`: the last tab of a panel stays. Closing the active tab shows its right
    /// neighbour, or its left one at the end. The tab's terminal sessions end with it, without a
    /// question (owner, 2026-12-06, RC-120-04).
    pub(crate) async fn close_tab(&self, request: TabRequest) -> Result<Outcome, EngineError> {
        let id = self.resolve(request.panel);
        let (closing, neighbour) = {
            let state = self.state();
            let set = state.tabs.set(id);
            if set.tabs().len() < 2 {
                return Err(TabsError::LastTab.into());
            }
            let index = match request.tab {
                Some(tab) => set.index_of(tab).ok_or(TabsError::TabNotFound { tab })?,
                None => set.active(),
            };
            let neighbour = (index == set.active()).then(|| {
                let at = if index + 1 < set.tabs().len() {
                    index + 1
                } else {
                    index - 1
                };
                set.tabs()[at].id
            });
            (set.tabs()[index].id, neighbour)
        };
        if let Some(neighbour) = neighbour {
            self.select_tab(Some(id), neighbour).await?;
        }
        self.end_tab_sessions(&[closing]).await;
        {
            let mut state = self.state();
            let index = state
                .tabs
                .set(id)
                .index_of(closing)
                .ok_or(TabsError::TabNotFound { tab: closing })?;
            state.tabs.remove(id, index).ok_or(TabsError::LastTab)?;
        }
        self.publish(EngineEvent::Panel {
            panel: id,
            change: PanelChange::Tabs,
        });
        Ok(self.tabs_outcome(id))
    }

    /// `tabs.lock`.
    pub(crate) fn lock_tab(&self, request: LockTabRequest) -> Result<Outcome, EngineError> {
        let id = self.resolve(request.panel);
        {
            let mut state = self.state();
            let set = state.tabs.set_mut(id);
            let index = match request.tab {
                Some(tab) => set.index_of(tab).ok_or(TabsError::TabNotFound { tab })?,
                None => set.active(),
            };
            let tab: &mut Tab = &mut set.tabs_mut()[index];
            tab.locked = request.locked.unwrap_or(!tab.locked);
        }
        self.publish(EngineEvent::Panel {
            panel: id,
            change: PanelChange::Tabs,
        });
        Ok(self.tabs_outcome(id))
    }

    /// `tabs.copy_to_other`: a copy of the tab, unlocked and on its files, after the other
    /// panel's last tab; the other panel keeps showing its own.
    pub(crate) fn copy_tab_to_other(&self, request: TabRequest) -> Result<Outcome, EngineError> {
        let id = self.resolve(request.panel);
        let other = id.other();
        {
            let mut guard = self.state();
            let state = &mut *guard;
            state.sync_tab(id);
            let tabs = &mut state.tabs;
            let set = tabs.set(id);
            let index = match request.tab {
                Some(tab) => set.index_of(tab).ok_or(TabsError::TabNotFound { tab })?,
                None => set.active(),
            };
            let source = set.tabs()[index].clone();
            let copy = tabs.copy_tab(&source);
            tabs.push(other, copy);
        }
        self.publish(EngineEvent::Panel {
            panel: other,
            change: PanelChange::Tabs,
        });
        Ok(self.tabs_outcome(other))
    }

    /// `tabs.move`: the tab takes another place in its row, as a drag in the tab bar puts it;
    /// the panel keeps showing the tab it showed. The new order is stored with the tabs.
    pub(crate) fn move_tab(&self, request: MoveTabRequest) -> Result<Outcome, EngineError> {
        let id = self.resolve(request.panel);
        let tab = request.tab;
        self.state()
            .tabs
            .move_tab(id, tab, request.to)
            .ok_or(TabsError::TabNotFound { tab })?;
        self.publish(EngineEvent::Panel {
            panel: id,
            change: PanelChange::Tabs,
        });
        Ok(self.tabs_outcome(id))
    }

    /// `path` listed in `sort` order, or else the nearest folder above it that lists: the folder
    /// listed, its entries and, inside an archive, what the archive says about them. Each step
    /// asks its own backend: above an archive's root is the folder of the archive file. The
    /// first failure is the error when nothing above lists either.
    pub(crate) async fn list_nearest(
        &self,
        path: &VfsPath,
        sort: SortOrder,
        show_hidden: bool,
    ) -> Result<(VfsPath, Vec<Entry>, Option<Arc<ArchiveInfo>>), EngineError> {
        self.tree_ready(path).await;
        let mut first = None;
        let mut candidate = Some(path.clone());
        while let Some(folder) = candidate {
            let listed = match self.vfs(&folder) {
                Ok(vfs) => list_sorted(&self.attended(vfs), &folder, sort, show_hidden).await,
                Err(error) => Err(error),
            };
            match listed {
                Ok(entries) => {
                    let archive = self.archive_info(&folder).await;
                    return Ok((folder, entries, archive));
                }
                Err(error) => {
                    if first.is_none() {
                        first = Some(error);
                    }
                    candidate = folder.parent();
                }
            }
        }
        Err(first.unwrap_or(EngineError::BackendUnavailable))
    }
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;

#[cfg(all(test, unix))]
#[path = "commands_terminal_tests.rs"]
mod terminal_tests;
