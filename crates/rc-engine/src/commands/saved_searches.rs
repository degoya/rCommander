//! `searches.*` (RC-130-75): the searches of the find-files window under names, Total Commander's
//! Load/Save tab.
//!
//! They are one settings value (`search.saved`), not a table, as the multi-rename presets are: a
//! few dozen searches, durable, bounded in number and size (`search/saved.rs`). What is stored is
//! read back as untrusted, and every change reads, changes and writes the list under one lock, so
//! two saves never lose each other. An entry this version cannot read is written back as it is.
//! A value that is no list is never written over: every call answers `saved_searches_unreadable`.

use std::sync::OnceLock;

use rc_db::DbError;
use serde_json::Value;
use tokio::sync::Mutex;

use crate::{
    Engine, EngineError, Outcome,
    search::{
        MAX_SAVED_SEARCHES, MAX_SEARCHES_BYTES, SavedSearch, SavedSearchError, StoredSearches,
    },
};

/// The setting the saved searches are kept under.
pub const SAVED_SEARCHES_KEY: &str = "search.saved";

/// Held while the saved searches are read, changed and written.
fn searches_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn not_found(name: &str) -> EngineError {
    SavedSearchError::NotFound {
        name: name.to_owned(),
    }
    .into()
}

impl Engine {
    /// The saved search `name`, for a caller that runs it as a search of its own.
    ///
    /// # Errors
    ///
    /// `saved_search_not_found`, or what the database answers.
    pub async fn saved_search(&self, name: &str) -> Result<SavedSearch, EngineError> {
        self.stored_searches()
            .await?
            .shown
            .into_iter()
            .find(|search| crate::text::same_name(&search.name, name.trim()))
            .ok_or_else(|| not_found(name))
    }

    /// `searches.list`.
    pub(crate) async fn list_saved_searches(&self) -> Result<Outcome, EngineError> {
        Ok(Outcome::SavedSearches {
            saved: self.stored_searches().await?.shown,
        })
    }

    /// `searches.save`: `search` under its name; one of that name is only replaced with `replace`.
    pub(crate) async fn save_search(
        &self,
        search: SavedSearch,
        replace: bool,
    ) -> Result<Outcome, EngineError> {
        let search = search.checked()?;
        // What could not run is not kept: a pattern that does not compile, a day that is none.
        search.resolved()?.compile()?;
        let _guard = searches_lock().lock().await;
        let mut stored = self.stored_searches().await?;
        // A name only an entry this version cannot read has is taken too: replaced when asked.
        if !replace && let Some(name) = stored.taken(&search.name) {
            return Err(SavedSearchError::Exists {
                name: name.to_owned(),
            }
            .into());
        }
        stored.drop_hidden(&search.name);
        match stored.position(&search.name) {
            Some(index) => stored.shown[index] = search,
            None if stored.shown.len() >= MAX_SAVED_SEARCHES => {
                return Err(SavedSearchError::Invalid {
                    reason: format!("at most {MAX_SAVED_SEARCHES} searches are kept"),
                }
                .into());
            }
            None => stored.shown.push(search),
        }
        if stored.shown.iter().map(SavedSearch::bytes).sum::<usize>() > MAX_SEARCHES_BYTES {
            return Err(SavedSearchError::Invalid {
                reason: format!(
                    "all saved searches together are larger than {} KiB",
                    MAX_SEARCHES_BYTES / 1024
                ),
            }
            .into());
        }
        self.store_searches(stored).await
    }

    /// `searches.delete`: of the searches shown; an entry this version cannot read is not found.
    pub(crate) async fn delete_saved_search(&self, name: &str) -> Result<Outcome, EngineError> {
        let _guard = searches_lock().lock().await;
        let mut stored = self.stored_searches().await?;
        let index = stored.position(name).ok_or_else(|| not_found(name))?;
        stored.shown.remove(index);
        self.store_searches(stored).await
    }

    async fn stored_searches(&self) -> Result<StoredSearches, EngineError> {
        let stored: Option<Value> = match self.db()?.get(SAVED_SEARCHES_KEY).await {
            Ok(stored) => stored,
            Err(DbError::Json { .. }) => return Err(SavedSearchError::Unreadable.into()),
            Err(error) => return Err(error.into()),
        };
        Ok(StoredSearches::read(stored.unwrap_or_default())?)
    }

    async fn store_searches(&self, mut stored: StoredSearches) -> Result<Outcome, EngineError> {
        stored.sort();
        self.db()?
            .set(SAVED_SEARCHES_KEY, &stored.entries())
            .await?;
        Ok(Outcome::SavedSearches {
            saved: stored.shown,
        })
    }
}

#[cfg(test)]
#[path = "saved_searches_tests.rs"]
mod tests;
