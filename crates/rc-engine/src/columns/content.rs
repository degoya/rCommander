//! Columns whose values a content plugin reads from the files (RC-120-42, `docs/plugins.md`,
//! "Content (WDX)"): an image's width, a document's author.
//!
//! - `source.rs` - what the engine asks a plugin through ([`ContentSource`], [`ContentReader`]):
//!   the plugin runtime is behind it (`plugins/content.rs`), a fake in the tests.
//! - `catalogue.rs` - the fields the enabled content plugins offer, in the interface's language.
//! - `asking.rs` - one file asked: which files a plugin may see at all, and what the cache knows.
//! - `cache.rs` - the values read, in memory only and bounded.
//! - `lane.rs` - the rows on screen, read in the background, the newest screen first.
//! - `order.rs` - a folder sorted by a plugin's field, once every file has answered.
//! - `page.rs` - the fields of a page of a listing, for MCP: nothing slow, nothing refused.
//! - `reader.rs` - fields of files named one by one: for the search, multi-rename, comparing and MCP.
//! - `values.rs` - what a panel keeps: the values shown and those it is sorted by.
//!
//! Nothing waits for a plugin: the window names the rows it shows
//! ([`Engine::content_screen`]) and draws what the panel has; new values are announced as
//! [`crate::PanelChange::Content`].

use std::sync::{Arc, Mutex, OnceLock};

use crate::{
    Engine, EngineEvent, PanelId, recover::LockOrRecover as _, settings::PLUGINS_ENABLED_KEY,
};

mod asking;
mod cache;
mod catalogue;
mod lane;
mod order;
mod page;
mod reader;
mod source;
mod values;

#[cfg(test)]
pub(crate) mod fake;

pub use catalogue::{ContentCatalogue, ContentFieldInfo, ContentLabel, ContentPluginInfo};
pub use lane::ContentScreen;
pub(crate) use order::in_order;
pub use page::{ListedValue, MAX_LISTED_FIELDS};
pub use rc_plugin_api::content::{FieldType, Value as ContentValue};
pub(crate) use reader::{FieldReader, ReadStopped, Slow};
pub(crate) use source::{ContentFile, ContentReader, ContentSource, ReadError};
pub use values::{ContentOrder, ContentProgress, ContentValues};

/// What the engine keeps for the plugin columns.
#[derive(Default)]
pub(crate) struct ContentDesk {
    source: OnceLock<Arc<dyn ContentSource>>,
    /// The fields on offer; `None` until asked for, and again once the plugins changed.
    catalogue: Mutex<Known>,
    /// The window's language, in which the fields are named ([`Engine::name_fields_in`]).
    language: OnceLock<String>,
    /// Held while the catalogue is made, so two askers do not run every plugin twice.
    making: tokio::sync::Mutex<()>,
    cache: Mutex<cache::ValueCache>,
    /// Each panel's rows on screen, by [`PanelId::index`].
    lanes: Mutex<[lane::Lane; 2]>,
    /// Each panel's sort by a plugin's field.
    sorts: Mutex<[order::SortRun; 2]>,
}

#[derive(Default)]
struct Known {
    catalogue: Option<Arc<ContentCatalogue>>,
    /// Counts the changes of the plugins, so what was made before one is not kept after it.
    changes: u64,
}

impl ContentDesk {
    fn source(&self) -> &Arc<dyn ContentSource> {
        self.source
            .get_or_init(|| Arc::new(crate::plugins::ContentPlugins::default()))
    }

    /// Whether `catalogue` is the one in force: a value read before the plugins changed is not
    /// kept after it.
    fn in_force(&self, catalogue: &Arc<ContentCatalogue>) -> bool {
        self.catalogue
            .lock_or_recover("content.catalogue")
            .catalogue
            .as_ref()
            .is_some_and(|known| Arc::ptr_eq(known, catalogue))
    }

    fn drop_catalogue(&self) {
        let mut known = self.catalogue.lock_or_recover("content.catalogue");
        known.catalogue = None;
        known.changes += 1;
    }
}

impl Engine {
    /// The fields of the installed, enabled content plugins, named in the interface's language.
    /// Made once - each plugin is asked for its fields - and kept until the plugins change.
    pub async fn content_plugins(&self) -> Arc<ContentCatalogue> {
        let desk = &self.inner.content;
        let _making = desk.making.lock().await;
        let changes = {
            let known = desk.catalogue.lock_or_recover("content.catalogue");
            if let Some(catalogue) = &known.catalogue {
                return Arc::clone(catalogue);
            }
            known.changes
        };
        // Before the engine knows its plugin folder there is nothing to keep.
        let Some(made) = desk.source().catalogue(self).await else {
            return Arc::default();
        };
        let made = Arc::new(made);
        let mut known = desk.catalogue.lock_or_recover("content.catalogue");
        if known.changes == changes {
            known.catalogue = Some(Arc::clone(&made));
        }
        made
    }

    /// The window's language, a two-letter code: the plugins' fields are named in it from now
    /// on. It is chosen once per run, as the window's own texts are.
    pub fn name_fields_in(&self, language: &str) {
        let desk = &self.inner.content;
        if desk.language.set(language.to_owned()).is_ok() {
            desk.drop_catalogue();
        }
    }

    /// The language the fields are named in: the window's, else the one stored.
    pub(crate) async fn fields_language(&self) -> String {
        match self.inner.content.language.get() {
            Some(language) => language.clone(),
            None => self.language().await,
        }
    }

    /// What the plugin columns do at an announcement of the engine that the plugins changed or
    /// were switched on or off: everything read is let go, and a panel sorted by a plugin's
    /// field asks again.
    pub(crate) fn content_notes(&self, event: &EngineEvent) {
        let changed = match event {
            EngineEvent::PluginsChanged => true,
            EngineEvent::SettingChanged { key } => key == PLUGINS_ENABLED_KEY,
            _ => false,
        };
        if changed {
            self.content_let_go();
        }
    }

    /// A judge of what MCP may read was attached: what was read without one is let go, so no value
    /// and no order an agent sees comes from a file it refuses (RC-130-04).
    pub(crate) fn content_judged(&self) {
        // Nothing was read while nobody asked for the plugins.
        if self.inner.content.source.get().is_some() {
            self.content_let_go();
        }
    }

    /// Everything read is let go, and a panel sorted by a plugin's field asks again.
    fn content_let_go(&self) {
        let desk = &self.inner.content;
        desk.drop_catalogue();
        desk.source().forget();
        desk.cache.lock_or_recover("content.cache").clear();
        for lane in desk.lanes.lock_or_recover("content.lanes").iter_mut() {
            lane.let_go();
        }
        for id in PanelId::BOTH {
            {
                let mut state = self.state();
                let columns = &mut state.panel_mut(id).columns;
                columns.content = None;
                columns.content_order = None;
            }
            self.content_follow(id);
        }
    }
}

#[cfg(test)]
#[path = "content_tests.rs"]
mod tests;
