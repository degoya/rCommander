//! The write guard at run time (RC-120-40): a job an MCP call submitted or loaded writes nothing
//! where MCP never writes - judged for each entry right before it is written, beside the look the
//! MCP server takes when the call is made. What a queued job unpacks or copies may have become
//! another tree by the time its turn comes. A refused entry is a failure of that item
//! (`protected_target`, `on_error` applies).
//!
//! The guard comes from the queue's [`crate::ReadGuards`] and holds for the same jobs
//! ([`crate::JobOptions::read_guarded`]); a job of the window has none.

use std::{future::Future, path::Path, pin::Pin, sync::Arc};

use rc_rename::{RenameStep, TEMP_PREFIX};
use rc_vfs::{BackendId, VfsPath};

use crate::recover::LogPanic as _;
use crate::{OpsError, runner::Runner};

/// One step of a multi-rename as its guard sees it: names in the job's folder.
#[derive(Debug, Clone, Copy)]
pub struct RenamedAs<'a> {
    /// The name the entry has now, perhaps a temporary one.
    pub now: &'a str,
    /// The name it had before the run.
    pub was: &'a str,
    /// The name the step gives it.
    pub to: &'a str,
}

/// The answer of a [`RenameGuard`]: why the step must not be carried out, `None` when it may.
pub type RenameVerdict<'a> = Pin<Box<dyn Future<Output = Option<&'static str>> + Send + 'a>>;

/// What a guarded job asks right before each step of a multi-rename: a renamed folder takes all
/// it holds by then along, so its name alone says too little.
pub trait RenameGuard: Send + Sync {
    /// Why the step must not be carried out in `dir`; `None` when it may.
    fn refuses<'a>(&'a self, dir: &'a VfsPath, step: RenamedAs<'a>) -> RenameVerdict<'a>;
}

/// The name the entry of the step at `index` had before the run: one under a temporary name got
/// it from an earlier step.
fn first_name(steps: &[RenameStep], index: usize) -> &str {
    let mut name = steps[index].from.as_str();
    if name.starts_with(TEMP_PREFIX) {
        for step in steps[..index].iter().rev() {
            if step.to == name {
                name = &step.from;
            }
        }
    }
    name
}

impl Runner {
    /// Refuses the step at `index` of a multi-rename in `dir` when the job's guard names a reason.
    pub(crate) async fn admit_rename(
        &self,
        dir: &VfsPath,
        steps: &[RenameStep],
        index: usize,
    ) -> Result<(), OpsError> {
        let Some(guard) = &self.read_guard else {
            return Ok(());
        };
        let step = RenamedAs {
            now: &steps[index].from,
            was: first_name(steps, index),
            to: &steps[index].to,
        };
        match guard.refuses_rename(dir, step).await {
            Some(reason) => Err(OpsError::Protected {
                path: dir.join(step.to).path,
                reason,
            }),
            None => Ok(()),
        }
    }

    /// Whether the job's writes are judged.
    pub(crate) fn writes_guarded(&self) -> bool {
        self.read_guard.is_some()
    }

    /// Refuses to write at `path` on `backend` when the job's guard names a reason. The guard
    /// follows links - blocking calls - so it runs on the blocking pool.
    pub(crate) async fn admit_write_on(
        &self,
        backend: &BackendId,
        path: &Path,
    ) -> Result<(), OpsError> {
        let Some(guard) = self.write_guard_on(backend) else {
            return Ok(());
        };
        let fallback = Arc::clone(&guard);
        let owned = path.to_path_buf();
        let judged = tokio::task::spawn_blocking(move || guard(&owned))
            .await
            .log_panic("ops.write_guard");
        // The blocking pool is shutting down: judged here.
        match judged.unwrap_or_else(|_| fallback(path)) {
            Some(reason) => Err(OpsError::Protected {
                path: path.to_path_buf(),
                reason,
            }),
            None => Ok(()),
        }
    }

    /// [`Runner::admit_write_on`] for the target of a copy or a move.
    pub(crate) async fn admit_write(&self, path: &Path) -> Result<(), OpsError> {
        match &self.dst_id {
            Some(backend) => self.admit_write_on(backend, path).await,
            None => Ok(()),
        }
    }

    /// The guard of the writes on `backend`; `None` for a job of the window.
    pub(crate) fn write_guard_on(&self, backend: &BackendId) -> Option<crate::ReadGuard> {
        self.read_guard
            .as_ref()
            .and_then(|guard| guard.on_write(backend))
    }
}

#[cfg(test)]
#[path = "write_guard_tests.rs"]
mod tests;
