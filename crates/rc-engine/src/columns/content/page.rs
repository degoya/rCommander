//! Fields of a page of a listing (RC-130-04), for MCP's `list_dir`: what a file answers at once -
//! from the cache or the plugin's first pass -, never a slow value waited for, and nothing of a
//! file the agent may not read.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rc_plugin_api::content::Value;
use rc_vfs::{Entry, EntryKind, VfsPath};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::{FieldReader, ReadStopped, Slow};
use crate::{Engine, EngineError, columns::PluginField};

/// The most fields one page is read for.
pub const MAX_LISTED_FIELDS: usize = 8;

/// How long a page is read at most; the files after that are pending, and what was read by then is
/// known at the next call.
const PAGE_WITHIN: Duration = Duration::from_secs(5);

/// A field of a listed file.
#[derive(Debug, Clone, PartialEq)]
pub enum ListedValue {
    /// Its value, or that it has none - which is all that is said of a file no plugin may read.
    Known(Option<Value>),
    /// Slow, or not reached in the page's time.
    Pending,
}

impl Engine {
    /// The values of `fields` of each of `entries` of `folder`, in their order. A file the judge of
    /// MCP's reads refuses answers as one without a value, a value read before included.
    ///
    /// # Errors
    ///
    /// `cancelled` once `cancel` is.
    pub async fn listed_fields(
        &self,
        folder: &VfsPath,
        entries: &[Entry],
        fields: &[PluginField],
        cancel: &CancellationToken,
    ) -> Result<Vec<Vec<ListedValue>>, EngineError> {
        let stop = Arc::new(AtomicBool::new(false));
        let reading = Box::pin(self.page_of(folder, entries, fields, Arc::clone(&stop)));
        tokio::select! {
            biased;
            () = cancel.cancelled() => {
                stop.store(true, Ordering::Relaxed);
                Err(EngineError::Cancelled)
            }
            read = reading => read.map_err(|ReadStopped| EngineError::Cancelled),
        }
    }

    async fn page_of(
        &self,
        folder: &VfsPath,
        entries: &[Entry],
        fields: &[PluginField],
        stop: Arc<AtomicBool>,
    ) -> Result<Vec<Vec<ListedValue>>, ReadStopped> {
        let nothing = || vec![ListedValue::Known(None); fields.len()];
        let mut reader = FieldReader::new(self, stop).await;
        let started = Instant::now();
        let mut page = Vec::with_capacity(entries.len());
        for entry in entries {
            if entry.kind != EntryKind::File {
                page.push(nothing());
                continue;
            }
            if started.elapsed() >= PAGE_WITHIN {
                page.push(vec![ListedValue::Pending; fields.len()]);
                continue;
            }
            let read = reader.quick(folder, entry, fields).await?;
            let says = read.iter().any(|value| *value != Ok(None));
            // Asked here too, not only before a file is opened: the cache may know a value from
            // before there was a judge.
            if says && self.refused(&folder.join(&entry.name)).await {
                page.push(nothing());
                continue;
            }
            page.push(
                read.into_iter()
                    .map(|value| match value {
                        Ok(value) => ListedValue::Known(value),
                        Err(Slow) => ListedValue::Pending,
                    })
                    .collect(),
            );
        }
        Ok(page)
    }
}

#[cfg(test)]
#[path = "page_tests.rs"]
mod tests;
