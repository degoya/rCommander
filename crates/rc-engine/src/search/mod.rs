//! The file search (Total Commander's Alt+F7): a recursive walk over any [`rc_vfs::Vfs`] that
//! reports the entries matching a [`SearchQuery`] as they are found.
//!
//! The query combines a name pattern (masks with exclusions, or a regular expression,
//! [`mask`]), conditions on size, date, attributes and kind ([`Filters`]) and optionally a text
//! inside the files ([`ContentQuery`], streamed in bounded chunks). The walk ([`walk`]) lists
//! one directory at a time, files of a directory before its subdirectories, each by name, so
//! two runs over an unchanged tree report the same hits in the same order - what the paging of
//! `files.search` relies on when its walk was not kept ([`pages`]). Symbolic links are not followed unless asked, and then with a
//! cycle guard. A search stops at the next entry or chunk once its [`SearchCancel`] is set.
//!
//! A condition on a content plugin's field ([`SearchQuery::field`], [`field`], RC-130-01) is asked of
//! the files that pass the name and the filters, before the text inside.
//!
//! With [`SearchQuery::archives`] the walk searches the archives on the machine's own drives like
//! folders ([`archive`], RC-100-93); the find-files dialog may take its candidates from
//! Everything instead of walking ([`everything`], Windows only, never for MCP).
//!
//! With [`SearchQuery::duplicates`] the files found are grouped into duplicates instead of
//! reported one by one ([`duplicates`], RC-100-98).
//!
//! A search kept under a name is a [`SavedSearch`] ([`saved`], RC-130-75).

mod archive;
mod content;
mod days;
mod duplicates;
pub mod everything;
mod field;
mod filters;
mod mask;
pub mod pages;
mod saved;
mod select_duplicates;
mod walk;

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use rc_vfs::{Entry, VfsPath};
use serde::{Deserialize, Serialize};

pub use content::{ContentQuery, TextEncoding};
pub use days::{day_beginning_at, day_ending_at, day_first_second, day_last_second};
pub use duplicates::{DuplicateFile, DuplicateGroup, DuplicateQuery};
pub(crate) use duplicates::{DuplicateReport, Finder};
pub(crate) use field::FieldCheck;
pub use field::{FieldCompare, FieldQuery, OfferedField, SearchFieldError, offered_fields};
pub use filters::{Filters, KindFilter};
pub(crate) use saved::StoredSearches;
pub use saved::{
    MAX_SAVED_FOLDERS, MAX_SAVED_SEARCHES, MAX_SEARCH_BYTES, MAX_SEARCH_NAME, MAX_SEARCHES_BYTES,
    SavedSearch, SavedSearchError,
};
pub use select_duplicates::{
    DatePick, DuplicateRule, DuplicateSelection, Keep, SizePick, default_keep, duplicate_folders,
    folder_matches,
};
pub(crate) use select_duplicates::{Listed, apply as apply_selection};
pub(crate) use walk::{Walk, fold as fold_dots};

use crate::EngineError;

/// What to search for. Every field is optional in its serde form; the default finds every
/// entry, hidden ones included, without following links.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchQuery {
    /// Masks as Total Commander takes them (`*.rs;*.toml | target\`), or a regular expression
    /// when `name_regex` is set; empty matches every name.
    pub name: String,
    pub name_regex: bool,
    /// Whether case counts in `name`; it does not by default.
    pub case_sensitive: bool,
    /// A text the files have to contain (or not contain).
    pub content: Option<ContentQuery>,
    pub filters: Filters,
    /// A condition on a field a content plugin reads from the files (RC-130-01); only a file on this
    /// machine's drives or in WSL that has a value can meet it.
    pub field: Option<FieldQuery>,
    /// How many directory levels below a start folder are searched; `Some(0)` is the start
    /// folder only, `None` has no limit.
    pub max_depth: Option<u32>,
    /// Enter links to directories (each real directory once, never a link back up).
    pub follow_symlinks: bool,
    /// Leave hidden entries out, and do not enter hidden directories.
    pub skip_hidden: bool,
    /// Search archives like folders, as Total Commander's "Search archives" does (RC-100-93):
    /// zip, 7z and tar files and those of an installed packer plugin's format (RC-120-40) on the
    /// machine's own drives (WSL included) are entered, never an archive inside one; an archive
    /// counts as one level below its folder.
    pub archives: bool,
    /// Group the files found into duplicates (RC-100-98): only files, never inside an archive.
    pub duplicates: Option<DuplicateQuery>,
}

impl SearchQuery {
    /// The query with its patterns compiled. [`Self::field`] needs the plugins: the walk gets it
    /// with [`Walk::with_field`].
    ///
    /// # Errors
    ///
    /// [`EngineError::InvalidSearch`] for a regular expression that does not compile, an
    /// empty content text or a duplicate search without size and contents.
    pub(crate) fn compile(&self) -> Result<Compiled, EngineError> {
        if let Some(duplicates) = self.duplicates {
            duplicates.check()?;
        }
        Ok(Compiled {
            names: mask::NameMatcher::new(&self.name, self.name_regex, self.case_sensitive)?,
            content: self
                .content
                .as_ref()
                .map(content::ContentMatcher::new)
                .transpose()?,
            filters: self.filters.clone(),
            field: self.field.is_some(),
            max_depth: self.max_depth,
            follow_symlinks: self.follow_symlinks,
            skip_hidden: self.skip_hidden,
            archives: self.archives && self.duplicates.is_none(),
        })
    }
}

/// A [`SearchQuery`] ready to run.
#[derive(Debug)]
pub(crate) struct Compiled {
    names: mask::NameMatcher,
    content: Option<content::ContentMatcher>,
    filters: Filters,
    /// Whether a plugin's field has to pass.
    field: bool,
    max_depth: Option<u32>,
    follow_symlinks: bool,
    skip_hidden: bool,
    archives: bool,
}

/// Stops a running search; clones share the flag.
#[derive(Debug, Clone, Default)]
pub struct SearchCancel(Arc<AtomicBool>);

impl SearchCancel {
    /// The search stops at its next entry or chunk and reports itself finished as cancelled.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// The flag itself, for a reader that looks at it while it reads.
    pub(crate) fn flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.0)
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// One entry the search found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHit {
    /// Where it is, as the walk reached it (through a link when links are followed).
    pub path: VfsPath,
    pub entry: Entry,
}

/// How far a search got.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchStats {
    /// Directories listed.
    pub dirs: u64,
    /// Entries looked at.
    pub entries: u64,
    pub hits: u64,
    /// Directories and files that could not be read.
    pub skipped: u64,
    /// A duplicate search found more files than it compares (`MAX_FLAT_ENTRIES`) and compared
    /// the first ones only (RC-100-98).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

/// What a running search reports, in order; [`SearchEvent::Finished`] comes last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchEvent {
    /// A match.
    Hit(SearchHit),
    /// At most every 100 ms: the directory being searched and the counts so far.
    Progress {
        dir: Option<VfsPath>,
        stats: SearchStats,
    },
    /// A directory or file that could not be read, with the code of its error; the search
    /// goes on.
    Skipped { path: VfsPath, code: &'static str },
    /// A group of duplicate files, after the walk of a duplicate search (RC-100-98); such a
    /// search reports no [`SearchEvent::Hit`].
    Duplicates(DuplicateGroup),
    /// The search ended: through everything, or cancelled.
    Finished { stats: SearchStats, cancelled: bool },
}
