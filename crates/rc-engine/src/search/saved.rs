//! A search under a name (RC-130-75): what the find-files window's Saved searches tab keeps and
//! `searches.*` hands out.
//!
//! It is the [`SearchQuery`] itself with what the window has beside it: the start folders, only
//! when asked for, and the Everything box. An age ("not older than 7 days") stays relative; a
//! date is kept as its day and becomes seconds when the search is used ([`SavedSearch::resolved`]).
//!
//! What is stored is read back as untrusted ([`StoredSearches`]): an entry that is too large, does
//! not read, or carries a condition this version does not know is neither shown nor run, and is
//! written back as it is. A condition is never dropped from an entry: that search would find more
//! than it was saved for.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    SearchQuery,
    days::{day_first_second, day_last_second, read_day},
};
use crate::{EngineError, text::same_name};

/// The most saved searches kept.
pub const MAX_SAVED_SEARCHES: usize = 200;

/// The longest name of a saved search, in characters.
pub const MAX_SEARCH_NAME: usize = 64;

/// The most start folders one saved search keeps, as many as a search takes.
pub const MAX_SAVED_FOLDERS: usize = 64;

/// The most bytes one saved search takes when stored.
pub const MAX_SEARCH_BYTES: usize = 16 * 1024;

/// The most bytes all of them take together.
pub const MAX_SEARCHES_BYTES: usize = 256 * 1024;

/// A search under a name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedSearch {
    /// Unique among the saved searches, compared without regard to case.
    pub name: String,
    /// The start folders; empty for the panel's folder at the time the search is used.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    /// The window's Everything box. Never followed by an agent's search.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub everything: bool,
    #[serde(default)]
    pub query: SearchQuery,
    /// Modified on or after this day (`YYYY-MM-DD`, local time), in place of the query's
    /// `modified_after`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_from: Option<String>,
    /// Modified on or before this day, in place of the query's `modified_before`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_to: Option<String>,
}

impl SavedSearch {
    /// The search to run: the days as seconds of local time.
    ///
    /// # Errors
    ///
    /// [`SavedSearchError::Invalid`] for a day that is none here.
    pub fn resolved(&self) -> Result<SearchQuery, SavedSearchError> {
        let mut query = self.query.clone();
        if let Some(day) = &self.modified_from {
            query.filters.modified_after = Some(day_first_second(day).ok_or_else(no_day)?);
        }
        if let Some(day) = &self.modified_to {
            query.filters.modified_before = Some(day_last_second(day).ok_or_else(no_day)?);
        }
        Ok(query)
    }

    /// The search as it is stored: a clean name and clean start folders, days that read, within
    /// the limits. Whether its patterns compile is asked when it is saved and when it runs.
    ///
    /// # Errors
    ///
    /// [`SavedSearchError::Invalid`] with what is wrong.
    pub(crate) fn checked(mut self) -> Result<Self, SavedSearchError> {
        self.name = search_name(&self.name)?;
        if self.paths.len() > MAX_SAVED_FOLDERS {
            return Err(invalid(format!(
                "at most {MAX_SAVED_FOLDERS} start folders"
            )));
        }
        for path in &self.paths {
            if path.trim().is_empty() || path.chars().any(char::is_control) {
                return Err(invalid(
                    "a start folder is empty or has a control character",
                ));
            }
        }
        let filters = &self.query.filters;
        for (day, seconds) in [
            (&mut self.modified_from, filters.modified_after),
            (&mut self.modified_to, filters.modified_before),
        ] {
            let Some(text) = day else { continue };
            if seconds.is_some() {
                return Err(invalid("a date is given both as a day and as a time"));
            }
            *text = read_day(text).ok_or_else(no_day)?.to_string();
        }
        if self.bytes() > MAX_SEARCH_BYTES {
            return Err(invalid(format!(
                "the search is larger than {} KiB",
                MAX_SEARCH_BYTES / 1024
            )));
        }
        Ok(self)
    }

    /// How many bytes it takes when stored.
    pub(crate) fn bytes(&self) -> usize {
        serde_json::to_string(self).map_or(usize::MAX, |text| text.len())
    }
}

fn invalid(reason: impl Into<String>) -> SavedSearchError {
    SavedSearchError::Invalid {
        reason: reason.into(),
    }
}

fn no_day() -> SavedSearchError {
    invalid("a date is not a day (YYYY-MM-DD)")
}

/// `name` trimmed, or why it cannot name a saved search.
fn search_name(name: &str) -> Result<String, SavedSearchError> {
    let name = name.trim();
    if name.is_empty() {
        Err(invalid("the name is empty"))
    } else if name.chars().count() > MAX_SEARCH_NAME {
        Err(invalid(format!(
            "the name is longer than {MAX_SEARCH_NAME} characters"
        )))
    } else if name.chars().any(char::is_control) {
        Err(invalid("the name contains a control character"))
    } else {
        Ok(name.to_owned())
    }
}

/// The stored value: the searches this version understands, and the entries it does not.
#[derive(Debug, Default)]
pub(crate) struct StoredSearches {
    /// Entries within the limits, no name twice, sorted by name.
    pub shown: Vec<SavedSearch>,
    /// Every other entry as it is stored - a later version's condition, a damaged one, one over
    /// the limits. Never listed or run, but written back with the rest, so that a save here does
    /// not lose what another version keeps.
    pub hidden: Vec<Value>,
}

/// One entry to write.
#[derive(Serialize)]
#[serde(untagged)]
pub(crate) enum StoredEntry<'a> {
    Shown(&'a SavedSearch),
    Hidden(&'a Value),
}

impl StoredSearches {
    /// Reads the stored value as far as it can be trusted.
    ///
    /// # Errors
    ///
    /// [`SavedSearchError::Unreadable`] when it is no list: written over, all of it would be lost.
    pub(crate) fn read(stored: Value) -> Result<Self, SavedSearchError> {
        let entries = match stored {
            Value::Array(entries) => entries,
            Value::Null => Vec::new(),
            _ => return Err(SavedSearchError::Unreadable),
        };
        let mut searches = Self::default();
        let mut bytes = 0;
        for entry in entries {
            let fits = read_entry(&entry).filter(|search| {
                searches.shown.len() < MAX_SAVED_SEARCHES
                    && bytes + search.bytes() <= MAX_SEARCHES_BYTES
                    && searches.position(&search.name).is_none()
            });
            match fits {
                Some(search) => {
                    bytes += search.bytes();
                    searches.shown.push(search);
                }
                None => searches.hidden.push(entry),
            }
        }
        searches.sort();
        Ok(searches)
    }

    /// Where the shown search `name` is.
    pub(crate) fn position(&self, name: &str) -> Option<usize> {
        self.shown
            .iter()
            .position(|search| same_name(&search.name, name.trim()))
    }

    /// The name as it is stored of a shown search or a hidden entry called `name`.
    pub(crate) fn taken(&self, name: &str) -> Option<&str> {
        match self.position(name) {
            Some(at) => Some(&self.shown[at].name),
            None => self
                .hidden
                .iter()
                .filter_map(entry_name)
                .find(|hidden| same_name(hidden, name.trim())),
        }
    }

    /// Lets go of the hidden entries called `name`, which a search takes the place of.
    pub(crate) fn drop_hidden(&mut self, name: &str) {
        self.hidden.retain(|entry| {
            !entry_name(entry).is_some_and(|hidden| same_name(hidden, name.trim()))
        });
    }

    /// By name, without regard to case.
    pub(crate) fn sort(&mut self) {
        self.shown.sort_by_key(|search| search.name.to_lowercase());
    }

    /// What to write: the shown searches, then the hidden entries as far as the limits on number
    /// and size leave room for them.
    pub(crate) fn entries(&self) -> Vec<StoredEntry<'_>> {
        let mut bytes: usize = self.shown.iter().map(SavedSearch::bytes).sum();
        let mut entries: Vec<_> = self.shown.iter().map(StoredEntry::Shown).collect();
        for entry in &self.hidden {
            let size = serde_json::to_string(entry).map_or(usize::MAX, |text| text.len());
            let fits = bytes
                .checked_add(size)
                .is_some_and(|all| all <= MAX_SEARCHES_BYTES);
            if fits && entries.len() < MAX_SAVED_SEARCHES {
                bytes += size;
                entries.push(StoredEntry::Hidden(entry));
            }
        }
        entries
    }
}

/// The name a raw entry carries.
fn entry_name(entry: &Value) -> Option<&str> {
    Some(entry.get("name")?.as_str()?.trim())
}

/// One stored entry; `None` when it is not one this version understands whole.
fn read_entry(entry: &Value) -> Option<SavedSearch> {
    let search = SavedSearch::deserialize(entry).ok()?;
    let known = serde_json::to_value(&search).ok()?;
    covers(&known, entry).then_some(search)?.checked().ok()
}

/// Whether every key of `stored` that says something is one of `known`: the query's fields all
/// have defaults, so an unknown one would otherwise be passed over in silence.
fn covers(known: &Value, stored: &Value) -> bool {
    match (known, stored) {
        (Value::Object(known), Value::Object(stored)) => {
            stored.iter().all(|(key, value)| match known.get(key) {
                Some(kept) => covers(kept, value),
                None => says_nothing(value),
            })
        }
        _ => true,
    }
}

fn says_nothing(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => true,
        Value::Array(items) => items.is_empty(),
        _ => false,
    }
}

/// Why a saved search is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SavedSearchError {
    #[error("the search cannot be saved: {reason}")]
    Invalid { reason: String },
    #[error("no saved search is named {name:?}")]
    NotFound { name: String },
    #[error("a search named {name:?} is saved already")]
    Exists { name: String },
    /// The stored value is no list. Nothing writes over it: it may hold every search of the person.
    #[error("the stored saved searches cannot be read; nothing was changed")]
    Unreadable,
}

impl SavedSearchError {
    /// Every code of these refusals.
    pub const ALL_CODES: &[&str] = &[
        "saved_search_invalid",
        "saved_search_not_found",
        "saved_search_exists",
        "saved_searches_unreadable",
    ];

    /// The stable code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Invalid { .. } => "saved_search_invalid",
            Self::NotFound { .. } => "saved_search_not_found",
            Self::Exists { .. } => "saved_search_exists",
            Self::Unreadable => "saved_searches_unreadable",
        }
    }
}

impl From<SavedSearchError> for EngineError {
    fn from(error: SavedSearchError) -> Self {
        Self::SavedSearch(error)
    }
}

#[cfg(test)]
#[path = "saved_tests.rs"]
mod tests;
