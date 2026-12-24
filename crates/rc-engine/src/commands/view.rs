//! How a panel lists its entries: `panel.sort` (Ctrl+F3 to F6 or a click on a column header) and
//! `panel.toggle_hidden` (Total Commander's `cm_SwitchHidSys`, no standard key), whose choice is
//! stored in the database. `panel.set_view` is the column view's (`columns/view.rs`).

use std::sync::Arc;

use rc_vfs::{Entry, VfsPath};

use crate::{
    Engine, EngineError, EngineEvent, Outcome, PanelChange, PanelId, SortKey, SortOrder,
    settings::{SORT_FOLDERS_KEY, SORT_NAMES_KEY, SORT_NUMBERS_KEY, stored_setting},
    sort::{NameOrder, names_for, set_folders_by_name, set_names, sorted, sorted_copy},
};

/// The setting that keeps `panel.toggle_hidden`'s choice across restarts.
pub(crate) const SHOW_HIDDEN_KEY: &str = "panels.show_hidden";

impl Engine {
    /// `panel.sort`: the entries sorted again, outside the lock - a long listing off the async
    /// workers (`sort/off_thread.rs`, RC-120-28); the cursor stays on its entry. A quick filter
    /// in force stays: the whole listing is sorted and filtered again. By a plugin's field the
    /// entries follow once every file has answered (`columns/content/order.rs`, RC-120-42).
    pub(crate) async fn sort(
        &self,
        panel: Option<PanelId>,
        key: SortKey,
        descending: Option<bool>,
    ) -> Result<Outcome, EngineError> {
        let id = self.resolve(panel);
        // A plugin's field says itself which direction it starts in.
        let first = self.content_first(key).await;
        let (entries, order, names) = {
            let mut state = self.state();
            let panel = state.panel_mut(id);
            let first = first.filter(|_| panel.sort.key != key);
            let order = match descending.or(first) {
                Some(descending) => SortOrder { key, descending },
                None => panel.sort.choose(key),
            };
            panel.sort = order;
            (panel.listed(), order, names_for(&panel.path))
        };
        if matches!(key, SortKey::Plugin(_)) {
            return Ok(self.sort_by_plugin(id));
        }
        self.content_follow(id);
        let sorted = sorted_copy(Arc::clone(&entries), order, names).await?;
        let snapshot = {
            let mut state = self.state();
            let active = state.active == id;
            let panel = state.panel_mut(id);
            // A listing that arrived meanwhile is sorted already, and a later sort wins.
            if Arc::ptr_eq(&panel.listed(), &entries) && panel.sort == order {
                let name = panel.cursor_entry().map(|entry| entry.name.clone());
                panel.relist(sorted.into());
                panel.cursor = name.and_then(|name| panel.index_of(&name)).unwrap_or(0);
                // By comment once the panel has read them (RC-100-90).
                panel.order_by_comments();
                // By size, the counted folders by what was counted (RC-120-16).
                panel.order_by_sizes();
            }
            panel.snapshot(id, active)
        };
        self.publish(EngineEvent::Panel {
            panel: id,
            change: PanelChange::Listing,
        });
        Ok(Outcome::Panel(snapshot))
    }

    /// `entries` of `path`, listed in `sort`, in the order panel `id` has by now, with that
    /// order: a sort chosen while the listing ran is applied here, before the state lock is
    /// taken, so that `PanelState::next` finds them in order (RC-120-28).
    pub(crate) async fn in_panel_order(
        &self,
        id: PanelId,
        path: &VfsPath,
        entries: Vec<Entry>,
        sort: SortOrder,
    ) -> Result<(Vec<Entry>, SortOrder), EngineError> {
        let now = self.state().panel(id).sort;
        if now == sort {
            return Ok((entries, sort));
        }
        Ok((sorted(entries, now, names_for(path)).await?, now))
    }

    /// `panel.toggle_hidden`: both panels read again with or without their hidden and system
    /// entries; the choice is stored when a database is attached.
    pub(crate) async fn toggle_hidden(&self, show: Option<bool>) -> Result<Outcome, EngineError> {
        let show = show.unwrap_or_else(|| !self.state().show_hidden);
        if let Ok(db) = self.db()
            && let Err(error) = db.set(SHOW_HIDDEN_KEY, &show).await
        {
            // The panels change anyway; only the next start forgets it.
            tracing::warn!(%error, "the hidden-files setting was not stored");
        }
        self.show_hidden(show).await?;
        Ok(Outcome::Panel(self.snapshot(None)))
    }

    /// Applies the stored listing settings once the database is attached: the name order, the
    /// archives' decoder memory, hidden entries shown when the last run showed them. A setting
    /// that cannot be read leaves the defaults.
    pub async fn restore_settings(&self) {
        let Ok(db) = self.db() else {
            return;
        };
        self.read_name_order().await;
        self.read_archive_limits().await;
        // The ignore list, the programs of the file filters, the most visited folders (RC-100-92).
        self.read_panel_list_settings().await;
        self.read_frequent().await;
        if let Ok(Some(true)) = db.get::<bool>(SHOW_HIDDEN_KEY).await {
            // A panel that cannot be read again keeps its listing and says so on the next key.
            if let Err(error) = self.show_hidden(true).await {
                tracing::debug!(
                    code = error.code(),
                    "a panel was not read again with hidden files"
                );
            }
        }
    }

    /// `sort.names`, `sort.numbers_by_value` and `sort.folders_by_name` as stored, for every sort
    /// from now on; the defaults where nothing (valid) is.
    pub(crate) async fn read_name_order(&self) {
        let Ok(db) = self.db() else {
            return;
        };
        let order = stored_setting(db, SORT_NAMES_KEY).await;
        let order = NameOrder::from_setting(order.as_ref().and_then(|v| v.as_str()).unwrap_or(""));
        let numbers = stored_setting(db, SORT_NUMBERS_KEY).await;
        set_names(order, numbers.and_then(|v| v.as_bool()).unwrap_or(true));
        let folders = stored_setting(db, SORT_FOLDERS_KEY).await;
        set_folders_by_name(folders.and_then(|v| v.as_bool()).unwrap_or(false));
    }

    /// A sort setting changed: it holds from now on, and both panels sort again by reading their
    /// folders again; a panel that cannot be read keeps its listing and says so on the next key.
    pub(crate) async fn name_order_changed(&self) {
        self.read_name_order().await;
        // The trees' levels were sorted the old way (RC-100-88).
        self.inner.tree.clear();
        for panel in PanelId::BOTH {
            if let Err(error) = self.refresh(Some(panel)).await {
                tracing::debug!(code = error.code(), "a panel was not sorted again");
            }
        }
    }

    /// Both panels listed again with `show` for hidden entries; the first failure, after both
    /// were tried.
    async fn show_hidden(&self, show: bool) -> Result<(), EngineError> {
        self.state().show_hidden = show;
        let mut failure = None;
        for panel in PanelId::BOTH {
            if let Err(error) = self.refresh(Some(panel)).await {
                failure.get_or_insert(error);
            }
        }
        failure.map_or(Ok(()), Err)
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
