//! Two files compared by one field of a content plugin (RC-130-03): Total Commander lets a content
//! plugin decide whether two files are the same; here the plugin only reads the field of each file
//! and the values are compared by this module.
//!
//! The field only ever takes something away from what the comparison without it proposes: equal
//! values make a pair equal, values that differ keep the pair as size, time and content judge it,
//! and a pair those call equal is shown as different with nothing proposed. A pair whose field
//! cannot be compared - no value on a side, a plugin that failed, a file on a server or refused -
//! is judged as without the field and says so ([`FieldVerdict::NotComparable`]).

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use rc_plugin_api::content::MAX_TEXT_CHARS;
use rc_vfs::{Entry, EntryKind, VfsPath};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use super::{PairState, SyncAction, SyncItem, SyncMode, SyncRow, proposed_action};
use crate::{
    Engine, EngineError,
    columns::{ContentValue, FieldReader, PluginField},
    compare::Side,
};

/// What a plugin's field said of a pair of files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldVerdict {
    /// Both have the same value.
    Equal,
    /// The values differ, and so do the files by size, time or content.
    Different,
    /// Only the values differ: the comparison without the field calls the files equal, so no
    /// mode proposes to replace one of them.
    OnlyDifference,
    /// The field says nothing about the pair: judged as without it.
    NotComparable,
}

impl SyncRow {
    /// The action `mode` proposes for this row ([`proposed_action`]); none for files only a
    /// plugin's field tells apart, and none the row does not allow.
    #[must_use]
    pub fn proposed(&self, mode: SyncMode) -> SyncAction {
        if self.field == Some(FieldVerdict::OnlyDifference) {
            SyncAction::None
        } else {
            Some(proposed_action(self.state, mode))
                .filter(|action| self.allows(*action))
                .unwrap_or_default()
        }
    }
}

/// How a pair compares by a field whose values are the `same`, differ or say nothing (`None`),
/// with `without` the state it has without the field.
pub(super) fn judged(same: Option<bool>, without: PairState) -> (PairState, FieldVerdict) {
    match same {
        None => (without, FieldVerdict::NotComparable),
        Some(true) => (PairState::Equal, FieldVerdict::Equal),
        Some(false) if without == PairState::Equal => {
            (PairState::Different, FieldVerdict::OnlyDifference)
        }
        Some(false) => (without, FieldVerdict::Different),
    }
}

/// Reads one field on both sides of a walk; each side keeps the plugin started for its folder.
pub(crate) struct FieldSides {
    field: PluginField,
    left: FieldReader,
    right: FieldReader,
    stop: Arc<AtomicBool>,
}

impl FieldSides {
    pub(crate) async fn new(engine: &Engine, field: PluginField) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        Self {
            field,
            left: FieldReader::new(engine, Arc::clone(&stop)).await,
            right: FieldReader::new(engine, Arc::clone(&stop)).await,
            stop,
        }
    }

    /// Whether the files `path` of both sides have the same value; `None` when the field cannot
    /// tell.
    ///
    /// # Errors
    ///
    /// `cancel` was cancelled.
    pub(super) async fn same(
        &mut self,
        (left, right): (Side<'_>, Side<'_>),
        path: &Path,
        (l, r): (&SyncItem, &SyncItem),
        cancel: &CancellationToken,
    ) -> Result<Option<bool>, EngineError> {
        // On the heap: a plugin's call is a deep future, and the walk's stays small.
        let reading = Box::pin(both(
            (&mut self.left, &mut self.right),
            self.field,
            (left.path, right.path),
            path,
            (l, r),
        ));
        tokio::select! {
            biased;
            () = cancel.cancelled() => {
                self.stop.store(true, Ordering::Relaxed);
                Err(EngineError::Cancelled)
            }
            read = reading => read,
        }
    }
}

/// Whether both files have the same value of `field`; the right one is read only when the left one
/// has a value.
async fn both(
    (on_left, on_right): (&mut FieldReader, &mut FieldReader),
    field: PluginField,
    (left, right): (&VfsPath, &VfsPath),
    path: &Path,
    (l, r): (&SyncItem, &SyncItem),
) -> Result<Option<bool>, EngineError> {
    let Some(on_the_left) = value(on_left, field, left, path, l).await? else {
        return Ok(None);
    };
    let on_the_right = value(on_right, field, right, path, r).await?;
    Ok(on_the_right.and_then(|value| same_value(&on_the_left, &value)))
}

/// The value of `field` of the file `path` below `root`.
async fn value(
    reader: &mut FieldReader,
    field: PluginField,
    root: &VfsPath,
    path: &Path,
    item: &SyncItem,
) -> Result<Option<ContentValue>, EngineError> {
    let Some(name) = path.file_name() else {
        return Ok(None);
    };
    let folder = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => root.join(parent),
        _ => root.clone(),
    };
    let entry = Entry {
        size: item.size,
        modified: item.modified,
        ..Entry::new(name.to_string_lossy().into_owned(), EntryKind::File)
    };
    // The reader stops only when the walk was cancelled.
    let read = reader
        .read(&folder, &entry, &[field])
        .await
        .map_err(|_| EngineError::Cancelled)?;
    Ok(read.into_iter().next().flatten())
}

/// Whether two values of one field are the same; `None` when they cannot be held against each
/// other: of two types, or two texts the host cut at the same place, which may go on differently.
fn same_value(left: &ContentValue, right: &ContentValue) -> Option<bool> {
    if std::mem::discriminant(left) != std::mem::discriminant(right) {
        return None;
    }
    match (left, right) {
        (ContentValue::Text(a), ContentValue::Text(b)) if a == b && cut(a) => None,
        // One instant may be written with and without a fraction of a second.
        (ContentValue::Datetime(a), ContentValue::Datetime(b)) => Some(
            match (a.parse::<jiff::Timestamp>(), b.parse::<jiff::Timestamp>()) {
                (Ok(a), Ok(b)) => a == b,
                _ => a == b,
            },
        ),
        _ => Some(left == right),
    }
}

/// Whether the host cut `text`: longer than a value may be, with the ellipsis it ends one with.
fn cut(text: &str) -> bool {
    text.ends_with('\u{2026}') && text.chars().nth(MAX_TEXT_CHARS).is_some()
}

#[cfg(test)]
#[path = "field_tests.rs"]
mod tests;
