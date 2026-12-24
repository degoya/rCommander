//! What a panel keeps of its column view (RC-100-90): how its mode was chosen - by hand or by a
//! column set's folder mask - and the folder's comments while the mode shows them.

use std::{borrow::Cow, collections::BTreeMap, sync::Arc};

use super::{
    ColumnSetId,
    content::{ContentOrder, ContentProgress, ContentValues},
};
use crate::{ListMode, PanelState, SortKey, comments::Descriptions, sort::names_for};

/// A folder's comments by name, as the comments view and a `comment` column show them. Names
/// compare as the folder compares them, as [`Descriptions::get`] does.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderComments {
    by_name: BTreeMap<String, String>,
    /// Whether names that differ only in case are two files; `by_name` has them in lower case
    /// when not.
    case_sensitive: bool,
}

impl FolderComments {
    /// The comments of a folder's `descript.ion`.
    pub(crate) fn of(descriptions: &Descriptions) -> Self {
        Self::new(descriptions.entries(), descriptions.case_sensitive())
    }

    /// The first comment of a name counts, as [`Descriptions::get`] reads it.
    fn new(pairs: impl IntoIterator<Item = (String, String)>, case_sensitive: bool) -> Self {
        let mut comments = Self {
            by_name: BTreeMap::new(),
            case_sensitive,
        };
        for (name, comment) in pairs {
            let key = comments.key(&name).into_owned();
            comments.by_name.entry(key).or_insert(comment);
        }
        comments
    }

    /// What `name` is kept under.
    fn key<'a>(&self, name: &'a str) -> Cow<'a, str> {
        if self.case_sensitive {
            Cow::Borrowed(name)
        } else {
            Cow::Owned(name.to_lowercase())
        }
    }

    /// The comment of the entry `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        self.by_name.get(&*self.key(name)).map(String::as_str)
    }

    /// How many entries have a comment.
    #[must_use]
    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    /// Whether no entry has a comment.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
}

/// Comments by names that compare without regard to case.
impl FromIterator<(String, String)> for FolderComments {
    fn from_iter<T: IntoIterator<Item = (String, String)>>(pairs: T) -> Self {
        Self::new(pairs, false)
    }
}

/// A panel's column view beyond its [`ListMode`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PanelColumns {
    /// The mode was chosen by hand (Ctrl+F1, Ctrl+F2, a set from the menu): it stays until the
    /// panel enters a folder for which another set's mask holds (Total Commander).
    pub manual: bool,
    /// The set whose mask matched the folder shown; `None` when none did.
    pub rule: Option<ColumnSetId>,
    /// The mode before the comments view, which Ctrl+Shift+F2 goes back to.
    pub before_comments: Option<ListMode>,
    /// The folder's comments while the mode shows a comment column; `None` until they are read.
    pub comments: Option<Arc<FolderComments>>,
    /// The values content plugins read for the rows on screen (RC-120-42).
    pub content: Option<Arc<ContentValues>>,
    /// The values the entries are sorted by, with a plugin's field as the order.
    pub content_order: Option<Arc<ContentOrder>>,
    /// How far a sort by a plugin's field is that still asks the files.
    pub content_progress: Option<ContentProgress>,
}

impl PanelColumns {
    /// What the panel keeps when it shows a listing: everything in the same folder; the comments
    /// and what plugins read belong to theirs.
    pub(crate) fn next(&self, same_folder: bool) -> Self {
        if same_folder {
            return self.clone();
        }
        Self {
            manual: self.manual,
            rule: self.rule,
            before_comments: self.before_comments,
            ..Self::default()
        }
    }

    /// Whether `other` puts entries in the same order by `key`: with the comments or a plugin's
    /// values as the order, the same ones.
    pub(crate) fn orders_as(&self, other: &Self, key: SortKey) -> bool {
        fn same<T>(a: Option<&Arc<T>>, b: Option<&Arc<T>>) -> bool {
            match (a, b) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (a, b) => a.is_none() && b.is_none(),
            }
        }
        match key {
            SortKey::Comment => same(self.comments.as_ref(), other.comments.as_ref()),
            SortKey::Plugin(_) => same(self.content_order.as_ref(), other.content_order.as_ref()),
            _ => true,
        }
    }
}

impl PanelState {
    /// The comment of the entry `name`, when the panel has read the folder's comments.
    #[must_use]
    pub fn comment(&self, name: &str) -> Option<&str> {
        self.columns.comments.as_deref()?.get(name)
    }

    /// The entries by what the panel read of them, when its order asks for that: the comments or
    /// a plugin's values.
    pub(crate) fn order_by_columns(&mut self) {
        self.order_by_comments();
        self.order_by_content();
    }

    /// With the key [`SortKey::Comment`] and the comments read, the entries sorted by them, the
    /// quick filter and the cursor's entry kept; anything else stays as it is.
    pub(crate) fn order_by_comments(&mut self) {
        if self.sort.key != SortKey::Comment {
            return;
        }
        let Some(comments) = self.columns.comments.clone() else {
            return;
        };
        let names = names_for(&self.path);
        let sorted = crate::sort::sort_by_comments(
            self.listed().to_vec(),
            self.sort.descending,
            names,
            &comments,
        );
        let at = self.cursor_entry().map(|entry| entry.name.clone());
        self.relist(sorted.into());
        self.cursor = at.and_then(|name| self.index_of(&name)).unwrap_or(0);
    }
}

#[cfg(test)]
#[path = "panel_tests.rs"]
mod tests;
