//! The tab of each settings page in the settings database, under one value ([`KEY`]), so that it
//! comes back with the next start (RC-120-71). Read with what the dialog shows; a tab chosen
//! before that stays. Written after a change, never before the read and never twice at once, so the
//! last choice is the one that stays. A name that is no tab any more is passed over.

use std::collections::BTreeMap;

use iced::Task;
use rc_db::Db;

use super::{PAGES, Tabs, name};
use crate::app::{
    App, Effect,
    settings::{SettingsMessage, wrap},
};

/// The key the tabs are stored under.
pub const KEY: &str = "window.settings_tabs";

/// The stored text: each page's tab, by the first tab's name of the page and its own.
pub type Stored = BTreeMap<String, String>;

/// Where the stored tabs stand.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Store {
    read: bool,
    dirty: bool,
    writing: bool,
}

impl Store {
    pub(super) fn changed(&mut self) {
        self.dirty = true;
    }
}

/// The stored tabs; `None` where the database could not be read or holds something else.
pub async fn load(db: &Db) -> Option<Stored> {
    db.get::<Stored>(KEY).await.unwrap_or_else(|error| {
        tracing::warn!(%error, "the settings' stored tabs could not be read");
        None
    })
}

/// Stores `tabs`.
pub(super) async fn write(db: Db, tabs: Stored) {
    if let Err(error) = db.set(KEY, &tabs).await {
        tracing::warn!(%error, "the settings' tabs were not stored");
    }
}

impl Tabs {
    /// The stored tabs read: shown on every page no tab was chosen on yet.
    pub fn adopt(&mut self, stored: Option<&Stored>) {
        self.store.read = true;
        for (page, groups) in PAGES {
            let shown = &mut self.shown[*page as usize];
            let Some((first, _)) = groups.first() else {
                continue;
            };
            if let (None, Some(tab)) = (*shown, stored.and_then(|stored| stored.get(name(*first))))
            {
                *shown = groups
                    .iter()
                    .map(|(tab, _)| *tab)
                    .find(|known| name(*known) == tab);
            }
        }
    }

    pub(super) fn stored(&self) -> Stored {
        PAGES
            .iter()
            .filter_map(|(page, groups)| {
                let (first, _) = groups.first()?;
                let shown = self.shown[*page as usize]?;
                Some((name(*first).to_owned(), name(shown).to_owned()))
            })
            .collect()
    }
}

impl App {
    /// A write of the tabs ended.
    pub(in crate::app::settings) fn settings_tabs_stored(&mut self) -> Vec<Effect> {
        self.settings_tabs.store.writing = false;
        self.store_settings_tabs()
    }

    /// Writes the tabs when one changed, now or after the read or the write under way.
    pub(in crate::app::settings) fn store_settings_tabs(&mut self) -> Vec<Effect> {
        let Some(db) = self.db.clone() else {
            return Vec::new();
        };
        let store = &mut self.settings_tabs.store;
        if !store.read || !store.dirty || store.writing {
            return Vec::new();
        }
        store.dirty = false;
        store.writing = true;
        let tabs = self.settings_tabs.stored();
        vec![Effect::Task(Task::perform(write(db, tabs), |()| {
            wrap(SettingsMessage::TabsStored)
        }))]
    }
}
