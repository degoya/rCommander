//! The field condition of a running search, asked file by file.
//!
//! A file without a value - none in it, no plugin claims it, it lies on a server, in an archive or
//! in the cloud alone - never passes, not even with `!=`. When the plugins change while a search
//! runs, the condition is resolved again and the file asked once more; a field that is gone by
//! then leaves the file as one that could not be read.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use rc_vfs::{Entry, VfsPath};

use super::{FieldMatcher, FieldQuery, SearchFieldError};
use crate::{Engine, columns::FieldReader, search::SearchCancel};

/// What a file is to the condition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::search) enum Verdict {
    Passes,
    Fails,
    /// It could not be asked; the code of why.
    Unread(&'static str),
}

/// The condition of a running search with what reads the files for it.
pub(crate) struct FieldCheck {
    engine: Engine,
    query: FieldQuery,
    stop: Arc<AtomicBool>,
    /// `None` after the plugins changed, until the next file.
    active: Option<Active>,
}

struct Active {
    reader: FieldReader,
    matcher: FieldMatcher,
}

/// `query` resolved against the plugins there are now.
async fn activate(
    engine: &Engine,
    query: &FieldQuery,
    stop: &Arc<AtomicBool>,
) -> Result<Active, SearchFieldError> {
    let reader = FieldReader::new(engine, Arc::clone(stop)).await;
    let matcher = query.resolve(reader.catalogue())?;
    Ok(Active { reader, matcher })
}

impl FieldCheck {
    /// The condition `query` of a search that `cancel` stops, a running plugin included.
    pub(crate) async fn new(
        engine: &Engine,
        query: &FieldQuery,
        cancel: &SearchCancel,
    ) -> Result<Self, SearchFieldError> {
        let stop = cancel.flag();
        let active = activate(engine, query, &stop).await?;
        Ok(Self {
            engine: engine.clone(),
            query: query.clone(),
            stop,
            active: Some(active),
        })
    }

    /// Whether `entry` in `folder` passes; slow values are waited for, each within its plugin's
    /// own time.
    pub(in crate::search) async fn judge(&mut self, folder: &VfsPath, entry: &Entry) -> Verdict {
        for _ in 0..2 {
            if self.active.is_none() {
                match activate(&self.engine, &self.query, &self.stop).await {
                    Ok(active) => self.active = Some(active),
                    Err(error) => return Verdict::Unread(error.code()),
                }
            }
            let Some(active) = &mut self.active else {
                break;
            };
            let fields = [active.matcher.field];
            let read = active.reader.read(folder, entry, &fields).await;
            if let Ok(values) = read {
                let passes = values
                    .first()
                    .and_then(Option::as_ref)
                    .is_some_and(|value| active.matcher.matches(value));
                return if passes {
                    Verdict::Passes
                } else {
                    Verdict::Fails
                };
            }
            if self.stop.load(Ordering::Relaxed) {
                return Verdict::Fails;
            }
            // Not told to stop: the plugins changed under the search.
            self.active = None;
        }
        Verdict::Unread("search_field_unknown")
    }
}

#[cfg(test)]
#[path = "check_tests.rs"]
mod tests;
