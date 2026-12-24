//! The tabs across a restart: [`Engine::save_tabs`] when the window closes,
//! [`Engine::restore_tabs`] when it opens.
//!
//! A stored tab whose folder is gone comes back on the nearest folder above it that is still
//! there, and the window says so ([`Relocated`]); a tab with nothing left above it, or a row that
//! does not read, is dropped. A tab inside an archive whose file is gone comes back on the folder
//! that held the archive (RC-030-02). A panel without a stored tab keeps the folder it started in.
//! The look for a tab's folder waits at most [`DETAIL_TIMEOUT`], as the drive bar waits for a
//! drive (RC-080-51): a share that does not answer does not hold the start, and its tab is
//! dropped as one whose folder is gone. All tabs are looked for at once, under one deadline, so
//! ten tabs on a dead share hold the start no longer than one (RC-110-64).
//!
//! A tab of a connection - SFTP, FTP, a connection plugin's - is not looked for: the start speaks to
//! no server and asks for no password. It comes back as it was stored, not connected, until the
//! person opens it (RC-130-14, `remote/asleep.rs`); only one whose connection was deleted goes. A
//! tab in a file-system plugin's own tree is looked for as any other; while its plugin does not
//! answer, or answers nothing but errors, it comes back unopened too instead of being dropped.

use rc_db::{PluginConnectionError, PluginConnectionId, StoredTab, StoredVisit};
use rc_vfs::{BackendId, VfsPath};
use serde::{Deserialize, Serialize};

use super::{
    Tab, TabId, TabSet, Tabs,
    commands::{split, tab_state},
    history::History,
    rename::checked_title,
    shown::Listing,
};
use crate::file_filter::FileFilter;
use crate::recover::LogPanic as _;
use crate::remote::asleep::ground;
use crate::{
    ConnectionId, DETAIL_TIMEOUT, Engine, EngineError, ListMode, PanelId, PanelView, SortOrder,
};

/// A stored tab whose folder was gone at the start, and the folder it shows instead.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relocated {
    pub panel: PanelId,
    /// The folder the tab showed when the app ended.
    pub stored: VfsPath,
    /// The nearest folder above it that is still there.
    pub shown: VfsPath,
}

/// The stored tabs with their folders looked for ([`Engine::look_for_tabs`]), for
/// [`Engine::show_looked_tabs`]: the start looks for them while it looks at the start folders.
#[derive(Debug)]
pub struct LookedTabs {
    /// Each readable stored tab in its stored order: its panel, whether it was active, the tab,
    /// and what the look for its folder found.
    tabs: Vec<(PanelId, bool, Tab, Found)>,
}

/// What the look for a stored tab's folder came to.
#[derive(Debug)]
enum Found {
    /// No folder at or above it is there, or none answered in time: the tab is dropped.
    Gone,
    /// The nearest folder that is there.
    Folder(VfsPath),
    /// The same, read already under the look's deadline: the shown tab in a plugin's tree, whose
    /// plugin may answer a look at an entry and then not list.
    Listed(Listing),
    /// The place of a connection, or of a plugin that did not answer: it waits for the person.
    Unopened,
}

impl Found {
    /// The folder the tab shows, where one was looked at.
    fn folder(&self) -> Option<&VfsPath> {
        match self {
            Self::Folder(folder) | Self::Listed((folder, ..)) => Some(folder),
            Self::Gone | Self::Unopened => None,
        }
    }
}

impl LookedTabs {
    /// Whether `panel` gets at least one tab back.
    #[must_use]
    pub fn restores(&self, panel: PanelId) -> bool {
        self.tabs
            .iter()
            .any(|(tab_panel, _, _, found)| *tab_panel == panel && !matches!(found, Found::Gone))
    }
}

fn panel_name(panel: PanelId) -> &'static str {
    match panel {
        PanelId::Left => "left",
        PanelId::Right => "right",
    }
}

/// Every tab of both panels as stored rows.
fn stored_rows(tabs: &Tabs) -> Vec<StoredTab> {
    let mut rows = Vec::new();
    for panel in PanelId::BOTH {
        let set = tabs.set(panel);
        for (position, tab) in set.tabs().iter().enumerate() {
            // A folder that does not encode (a path that is not Unicode) is not kept.
            let Ok(location) = serde_json::to_string(&tab.path) else {
                continue;
            };
            let history = tab
                .history
                .steps()
                .filter_map(|(step, path)| {
                    let location = serde_json::to_string(path).ok()?;
                    Some(StoredVisit { step, location })
                })
                .collect();
            rows.push(StoredTab {
                panel: panel_name(panel).to_owned(),
                position: i64::try_from(position).unwrap_or(i64::MAX),
                active: position == set.active(),
                locked: tab.locked,
                location,
                sort: serde_json::to_string(&tab.sort).unwrap_or_default(),
                mode: serde_json::to_string(&tab.mode).unwrap_or_default(),
                title: tab.title.clone(),
                file_filter: tab.file_filter.stored(),
                history,
            });
        }
    }
    rows
}

/// A stored row as a tab, its id given later; `None` when its folder does not read.
fn tab_from_row(row: &StoredTab) -> Option<Tab> {
    let path: VfsPath = serde_json::from_str(&row.location).ok()?;
    let back = locations(row.history.iter().filter(|visit| visit.step < 0));
    let ahead = locations(row.history.iter().filter(|visit| visit.step > 0));
    Some(Tab {
        id: TabId(0),
        history: History::restore(back, path.clone(), ahead),
        path,
        sort: serde_json::from_str::<SortOrder>(&row.sort).unwrap_or_default(),
        mode: serde_json::from_str::<ListMode>(&row.mode).unwrap_or_default(),
        locked: row.locked,
        cursor: None,
        // Read back as untrusted: a name that no longer fits is dropped.
        title: row
            .title
            .as_deref()
            .and_then(|title| checked_title(title).ok().flatten()),
        file_filter: FileFilter::from_stored(&row.file_filter),
        // Terminals are not stored: a tab read back shows its files (RC-120-04).
        view: PanelView::Files,
        shown: None,
    })
}

/// The folders of `visits` that read, in their order.
fn locations<'a>(visits: impl Iterator<Item = &'a StoredVisit>) -> Vec<VfsPath> {
    visits
        .filter_map(|visit| serde_json::from_str(&visit.location).ok())
        .collect()
}

impl Engine {
    /// What the look for each of `tabs` - its folder, and the order of its listing where the
    /// panel shows it - finds, in their order: all looked for at once, each given up at the one
    /// deadline [`DETAIL_TIMEOUT`] from now.
    async fn look_for(&self, tabs: Vec<(VfsPath, Option<SortOrder>)>) -> Vec<Found> {
        let deadline = tokio::time::Instant::now() + DETAIL_TIMEOUT;
        let looks: Vec<_> = tabs
            .into_iter()
            .map(|(path, shown)| {
                let engine = self.clone();
                tokio::spawn(async move { engine.look_for_one(&path, shown, deadline).await })
            })
            .collect();
        let mut found = Vec::with_capacity(looks.len());
        // Each look ends by the deadline, so waiting for them in turn waits for the slowest.
        for look in looks {
            found.push(
                look.await
                    .log_panic("engine.tab_folder")
                    .unwrap_or(Found::Gone),
            );
        }
        found
    }

    /// The look for the folder `path` of a stored tab, by `deadline`; `shown` is the order of its
    /// listing where the panel shows the tab.
    async fn look_for_one(
        &self,
        path: &VfsPath,
        shown: Option<SortOrder>,
        deadline: tokio::time::Instant,
    ) -> Found {
        let place = ground(path);
        match self.names_connection(&place.backend).await {
            Some(true) => return Found::Unopened,
            Some(false) => return Found::Gone,
            None => {}
        }
        let plugin = place.backend.is_plugin();
        let look = async {
            if let Some(sort) = shown.filter(|_| plugin) {
                let show_hidden = self.state().show_hidden;
                let listed = self.list_nearest(path, sort, show_hidden).await;
                return listed.ok().map(Found::Listed);
            }
            self.nearest_folder(path).await.map(Found::Folder)
        };
        match tokio::time::timeout_at(deadline, look).await {
            Ok(Some(found)) => found,
            // The plugin is there, and not even its top answers.
            Ok(None) if plugin && self.tree_vfs(place).is_ok() => Found::Unopened,
            Ok(None) => Found::Gone,
            Err(_) if plugin => {
                tracing::warn!("a stored tab's plugin did not answer in time; the tab waits");
                Found::Unopened
            }
            Err(_) => {
                tracing::warn!("a stored tab's folder did not answer in time; not restored");
                Found::Gone
            }
        }
    }

    /// Whether the connection of `backend` is stored still, as the database alone says it; `None`
    /// for a backend without one. One that cannot be read counts as there: no tab goes for it.
    pub(super) async fn names_connection(&self, backend: &BackendId) -> Option<bool> {
        if let BackendId::Plugin { connection_id, .. } = backend {
            let id = PluginConnectionId((*connection_id)?);
            let Ok(db) = self.db() else {
                return Some(true);
            };
            let read = db.plugin_connection(id).await;
            return Some(!matches!(read, Err(PluginConnectionError::NotFound { .. })));
        }
        // An unsaved quick connection's id is of its run alone and names none here.
        let id = ConnectionId(backend.connection_id()?);
        Some(self.connection_exists(id).await.unwrap_or(true))
    }

    /// The nearest folder at or above `path` that is a folder still; `None` when none is. Each step
    /// asks its own backend: above an archive's root is the folder of the archive file.
    async fn nearest_folder(&self, path: &VfsPath) -> Option<VfsPath> {
        self.tree_ready(path).await;
        let mut candidate = Some(path.clone());
        while let Some(folder) = candidate {
            if let Ok(vfs) = self.vfs(&folder)
                && let Ok(entry) = vfs.stat(&folder.path).await
                && entry.is_dir_like()
            {
                return Some(folder);
            }
            candidate = folder.parent();
        }
        None
    }

    /// Stores the tabs of both panels, with their history, in place of the stored ones.
    ///
    /// # Errors
    ///
    /// No database is attached, or the write fails.
    pub async fn save_tabs(&self) -> Result<(), EngineError> {
        let rows = {
            let mut guard = self.state();
            let state = &mut *guard;
            for panel in PanelId::BOTH {
                state.sync_tab(panel);
            }
            stored_rows(&state.tabs)
        };
        self.db()?.save_tabs(&rows).await?;
        Ok(())
    }

    /// Brings back the stored tabs of both panels; the tabs whose folder was gone and where
    /// they are now.
    ///
    /// # Errors
    ///
    /// No database is attached, or the read fails; the panels stay as they are.
    pub async fn restore_tabs(&self) -> Result<Vec<Relocated>, EngineError> {
        let looked = self.look_for_tabs().await?;
        self.show_looked_tabs(looked).await
    }

    /// The first half of [`Engine::restore_tabs`]: the stored tabs read and their folders looked
    /// for, all at once under one deadline; nothing shown yet.
    ///
    /// # Errors
    ///
    /// No database is attached, or the read fails.
    pub async fn look_for_tabs(&self) -> Result<LookedTabs, EngineError> {
        let stored = self.db()?.load_tabs().await?;
        let read: Vec<(PanelId, bool, Tab)> = stored
            .iter()
            .filter_map(|row| {
                let panel = PanelId::BOTH
                    .into_iter()
                    .find(|panel| row.panel == panel_name(*panel))?;
                Some((panel, row.active, tab_from_row(row)?))
            })
            .collect();
        let wanted = read
            .iter()
            .map(|(_, active, tab)| (tab.path.clone(), active.then_some(tab.sort)))
            .collect();
        let found = self.look_for(wanted).await;
        let tabs = read
            .into_iter()
            .zip(found)
            .map(|((panel, active, tab), found)| (panel, active, tab, found))
            .collect();
        Ok(LookedTabs { tabs })
    }

    /// The second half of [`Engine::restore_tabs`]: the tabs [`Engine::look_for_tabs`] found
    /// shown; the tabs whose folder was gone and where they are now. A panel without a tab
    /// found keeps what it shows.
    ///
    /// # Errors
    ///
    /// A panel's active tab does not list; the panels after it stay as they are.
    pub async fn show_looked_tabs(
        &self,
        looked: LookedTabs,
    ) -> Result<Vec<Relocated>, EngineError> {
        let mut checked = looked.tabs;
        // A plugin that answered for one of its tabs is no silent one.
        let answered: Vec<BackendId> = checked
            .iter()
            .filter_map(|(_, _, _, found)| Some(ground(found.folder()?).backend.clone()))
            .collect();
        let mut relocated = Vec::new();
        for panel in PanelId::BOTH {
            let (mut tabs, mut looks) = (Vec::new(), Vec::new());
            let mut active = 0;
            for (_, is_active, mut tab, found) in
                checked.extract_if(.., |(tab_panel, _, _, _)| *tab_panel == panel)
            {
                match &found {
                    Found::Gone => continue,
                    Found::Unopened => {
                        if !answered.contains(&ground(&tab.path).backend) {
                            self.put_to_sleep(&tab.path);
                        }
                    }
                    Found::Folder(_) | Found::Listed(_) => {}
                }
                if let Some(folder) = found.folder().filter(|folder| **folder != tab.path) {
                    relocated.push(Relocated {
                        panel,
                        stored: tab.path.clone(),
                        shown: folder.clone(),
                    });
                    tab.history.visit(folder);
                    tab.path = folder.clone();
                }
                if is_active {
                    active = tabs.len();
                }
                tabs.push(tab);
                looks.push(found);
            }
            if tabs.is_empty() {
                continue;
            }
            let listing = self
                .first_listing(looks.swap_remove(active), &tabs[active])
                .await?;
            if let Some(set) = TabSet::from_tabs(tabs, active) {
                self.put_tab_set(panel, set, listing).await;
            }
        }
        Ok(relocated)
    }

    /// What a panel shows of its active tab `tab` at the start, after what the look `found`; `None`
    /// for one that is not opened yet.
    async fn first_listing(&self, found: Found, tab: &Tab) -> Result<Option<Listing>, EngineError> {
        match found {
            Found::Listed(listing) => return Ok(Some(listing)),
            Found::Unopened | Found::Gone => return Ok(None),
            Found::Folder(_) => {}
        }
        let show_hidden = self.state().show_hidden;
        let listing = self.list_nearest(&tab.path, tab.sort, show_hidden);
        if ground(&tab.path).backend.is_plugin() {
            // Shown because the tab that was is gone; its plugin has as long as for the look.
            let listed = tokio::time::timeout(DETAIL_TIMEOUT, listing).await;
            return Ok(listed.ok().and_then(Result::ok));
        }
        listing.await.map(Some)
    }

    /// Panel `panel` takes `set` as its tabs and shows its active tab, with that tab's view.
    ///
    /// # Errors
    ///
    /// The active tab's folder does not list, nor one above it; the panel stays as it is.
    pub(crate) async fn show_tab_set(
        &self,
        panel: PanelId,
        set: TabSet,
    ) -> Result<(), EngineError> {
        let show_hidden = self.state().show_hidden;
        let shown = set.active_tab();
        let listing = self
            .list_nearest(&shown.path, shown.sort, show_hidden)
            .await?;
        self.put_tab_set(panel, set, Some(listing)).await;
        Ok(())
    }

    /// Panel `panel` takes `set` as its tabs and shows its active tab as `listing` read it, not
    /// connected without one (RC-130-14), with that tab's view: a new tab shows its files. The
    /// terminal sessions of a tab that is no longer in the row go to the active tab, so no session
    /// ends unasked (RC-120-04); the one the panel showed stays the one its terminal view returns
    /// to.
    async fn put_tab_set(&self, panel: PanelId, set: TabSet, listing: Option<Listing>) {
        let shown = set.active_tab().clone();
        let unconnected = listing.is_none();
        let (path, entries, archive) =
            listing.unwrap_or_else(|| (shown.path.clone(), Vec::new(), None));
        let (turned, gone, heir) = {
            let mut guard = self.state();
            let state = &mut *guard;
            let show_hidden = state.show_hidden;
            let before = state.looks(panel);
            let (live, tabs) = split(state, panel);
            let old: Vec<TabId> = tabs.set(panel).tabs().iter().map(|tab| tab.id).collect();
            let was_active = tabs.set(panel).active_tab().id;
            tabs.replace(panel, set);
            let active = tabs.set_mut(panel).active_tab_mut();
            active.path.clone_from(&path);
            let (heir, view, terminal) = (active.id, active.view, active.shown);
            let listing = (shown.sort, shown.mode);
            *live = tab_state(live, path, entries, listing, view, show_hidden, None);
            live.set_file_filter(shown.file_filter.clone());
            live.archive = archive;
            live.unconnected = unconnected;
            let row = tabs.set(panel);
            let gone: Vec<TabId> = old
                .into_iter()
                .filter(|tab| row.index_of(*tab).is_none())
                .collect();
            // The session the panel showed stays the one to return to when its tab went.
            let kept = before
                .1
                .filter(|_| terminal.is_none() && gone.contains(&was_active));
            state.shown[panel.index()] = terminal.or(kept);
            (state.looks(panel) != before, gone, heir)
        };
        self.hand_down_sessions(&gone, heir);
        self.tab_shown(panel, turned);
        if !unconnected {
            self.columns_follow(panel, false).await;
        }
    }
}

#[cfg(test)]
#[path = "persist_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "persist_hang_tests.rs"]
mod hang_tests;
