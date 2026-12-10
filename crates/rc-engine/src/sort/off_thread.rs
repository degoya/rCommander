//! A sort that may run long leaves the async workers (RC-120-28): a list of [`OFF_THREAD`]
//! entries or more is copied and sorted in `spawn_blocking`; a shorter one in place, where a
//! blocking task would cost more than the sort.

use std::sync::Arc;

use rc_vfs::Entry;

use super::{Names, SortOrder, sort_entries};
use crate::{EngineError, recover::LogPanic as _};

/// The length from which a list is sorted off the async workers.
pub(crate) const OFF_THREAD: usize = 10_000;

/// `entries` in `order`, names as `names` compares them.
///
/// # Errors
///
/// [`EngineError::Cancelled`] when the runtime shut down under the sort.
pub(crate) async fn sorted(
    mut entries: Vec<Entry>,
    order: SortOrder,
    names: Names,
) -> Result<Vec<Entry>, EngineError> {
    if entries.len() < OFF_THREAD {
        sort_entries(&mut entries, order, names);
        return Ok(entries);
    }
    blocking(move || {
        sort_entries(&mut entries, order, names);
        entries
    })
    .await
}

/// A copy of `listed` in `order`; the copy, too, is made off the async workers when it is long.
///
/// # Errors
///
/// [`EngineError::Cancelled`] when the runtime shut down under the sort.
pub(crate) async fn sorted_copy(
    listed: Arc<[Entry]>,
    order: SortOrder,
    names: Names,
) -> Result<Vec<Entry>, EngineError> {
    if listed.len() < OFF_THREAD {
        let mut entries = listed.to_vec();
        sort_entries(&mut entries, order, names);
        return Ok(entries);
    }
    blocking(move || {
        let mut entries = listed.to_vec();
        sort_entries(&mut entries, order, names);
        entries
    })
    .await
}

/// `work` in `spawn_blocking`; a panic in it goes on in the caller, as it would have inline.
async fn blocking(
    work: impl FnOnce() -> Vec<Entry> + Send + 'static,
) -> Result<Vec<Entry>, EngineError> {
    tokio::task::spawn_blocking(work)
        .await
        .log_panic("engine.sort")
        .map_err(|error| {
            if error.is_panic() {
                std::panic::resume_unwind(error.into_panic());
            }
            EngineError::Cancelled
        })
}

#[cfg(test)]
#[path = "off_thread_tests.rs"]
mod tests;
