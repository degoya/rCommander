//! Fields of files named one by one (RC-130-01 to RC-130-04): what the search, multi-rename,
//! comparing and `list_dir` read a plugin's values through, under the same rules as the columns -
//! `asking.rs` decides which files a plugin sees at all, and the cache is one.
//!
//! What a caller answers for itself: MCP's own limits on a path are checked before a file comes
//! here ([`crate::Engine`] knows no agent), and [`FieldReader::quick`] is the one that never waits
//! for a slow value.

use std::sync::{Arc, atomic::AtomicBool};

use rc_plugin_api::content::Value;
use rc_vfs::{Entry, VfsPath};

use super::{
    ContentCatalogue,
    asking::{Asker, Found},
};
use crate::{Engine, columns::PluginField};

/// The reading was told to stop; what was read so far is in the cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ReadStopped;

/// Reads fields of one file after another. Files of one folder share the plugins started for it, so
/// a caller walks folder by folder.
pub(crate) struct FieldReader {
    engine: Engine,
    catalogue: Arc<ContentCatalogue>,
    asker: Option<Asker>,
    stop: Arc<AtomicBool>,
}

impl FieldReader {
    /// A reader that ends when `stop` is raised.
    pub(crate) async fn new(engine: &Engine, stop: Arc<AtomicBool>) -> Self {
        Self {
            engine: engine.clone(),
            catalogue: engine.content_plugins().await,
            asker: None,
            stop,
        }
    }

    /// The fields on offer while this reader reads.
    pub(crate) fn catalogue(&self) -> &Arc<ContentCatalogue> {
        &self.catalogue
    }

    /// The values of `fields` of `entry` in `folder`, in their order; `None` for a file that has
    /// none, or that no plugin may read. Waits for slow values, within the plugin's own time.
    pub(crate) async fn read(
        &mut self,
        folder: &VfsPath,
        entry: &Entry,
        fields: &[PluginField],
    ) -> Result<Vec<Option<Value>>, ReadStopped> {
        Ok(self
            .ask(folder, entry, fields, true)
            .await?
            .into_iter()
            .map(|found| match found {
                Found::Known(value) => value,
                Found::Delayed | Found::Unread => None,
            })
            .collect())
    }

    /// As [`Self::read`] without waiting: a slow value is `Err(Slow)` in its place.
    pub(crate) async fn quick(
        &mut self,
        folder: &VfsPath,
        entry: &Entry,
        fields: &[PluginField],
    ) -> Result<Vec<Result<Option<Value>, Slow>>, ReadStopped> {
        Ok(self
            .ask(folder, entry, fields, false)
            .await?
            .into_iter()
            .map(|found| match found {
                Found::Known(value) => Ok(value),
                Found::Unread => Ok(None),
                Found::Delayed => Err(Slow),
            })
            .collect())
    }

    async fn ask(
        &mut self,
        folder: &VfsPath,
        entry: &Entry,
        fields: &[PluginField],
        slow: bool,
    ) -> Result<Vec<Found>, ReadStopped> {
        if !self.engine.on_this_machine(folder) {
            return Ok(vec![Found::Known(None); fields.len()]);
        }
        let asker = match &mut self.asker {
            Some(asker) if asker.serves(folder, &self.catalogue) => asker,
            other => other.insert(Asker::new(folder.clone(), Arc::clone(&self.catalogue))),
        };
        asker
            .ask(&self.engine, entry, fields, slow, &self.stop)
            .await
            .map_err(|_| ReadStopped)
    }
}

/// A value that takes its time, not waited for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Slow;

#[cfg(test)]
#[path = "reader_tests.rs"]
mod tests;
