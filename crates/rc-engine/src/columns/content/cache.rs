//! The values read from files, in memory only (the database holds durable state): by the file's
//! path, size and modification time, the plugin's version, the field and its unit. A changed file
//! is another key, so it is read again. At most [`MAX_VALUES`], the least recently used first out.

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    sync::Arc,
    time::SystemTime,
};

use rc_plugin_api::content::Value;

use crate::columns::PluginField;

/// The most values kept.
pub(super) const MAX_VALUES: usize = 100_000;

/// A file as it was when a value was read from it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct FileKey {
    pub(super) path: PathBuf,
    pub(super) size: u64,
    pub(super) modified: Option<SystemTime>,
}

/// What a value is kept under; the parts shared between the values of one file.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct ValueKey {
    pub(super) file: Arc<FileKey>,
    pub(super) version: Arc<str>,
    pub(super) field: PluginField,
}

/// The values, with when each was used last.
pub(super) struct ValueCache {
    values: HashMap<ValueKey, (u64, Option<Value>)>,
    /// The keys by their last use, the oldest first.
    used: BTreeMap<u64, ValueKey>,
    tick: u64,
    most: usize,
}

impl Default for ValueCache {
    fn default() -> Self {
        Self::holding(MAX_VALUES)
    }
}

impl ValueCache {
    pub(super) fn holding(most: usize) -> Self {
        Self {
            values: HashMap::new(),
            used: BTreeMap::new(),
            tick: 0,
            most,
        }
    }

    /// The value under `key` - `Some(None)` for a file known to have none -, used now.
    pub(super) fn get(&mut self, key: &ValueKey) -> Option<Option<Value>> {
        let (used, value) = self.values.get_mut(key)?;
        self.tick += 1;
        if let Some(kept) = self.used.remove(used) {
            self.used.insert(self.tick, kept);
        }
        *used = self.tick;
        Some(value.clone())
    }

    /// Keeps `value` under `key`; the least recently used go beyond the bound.
    pub(super) fn put(&mut self, key: ValueKey, value: Option<Value>) {
        self.tick += 1;
        if let Some((used, _)) = self.values.insert(key.clone(), (self.tick, value)) {
            self.used.remove(&used);
        }
        self.used.insert(self.tick, key);
        while self.values.len() > self.most {
            let Some((_, oldest)) = self.used.pop_first() else {
                return;
            };
            self.values.remove(&oldest);
        }
    }

    pub(super) fn clear(&mut self) {
        self.values.clear();
        self.used.clear();
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.values.len()
    }
}

#[cfg(test)]
#[path = "cache_tests.rs"]
mod tests;
