//! How `multi_rename_apply` answers (RC-080-64): it waits a moment for its job, so the answer
//! itself says how the run ended - completed, or failed with the job's report: reversed by the
//! job's automatic undo (`rename_stopped` with `rolled_back`), or each entry still under a
//! temporary name (`parked`: `temp`, `old`, `new`). `job.kind.rollback` says whether the
//! automatic undo was on. A run that outlasts the wait answers as queued, to follow with
//! ops_list.

use std::{collections::HashMap, time::Duration};

use rc_engine::{Command, JobSnapshot, MultiRenameRequest, Outcome};

use crate::{
    RcMcpServer,
    answer::{ToolResult, respond},
    tools::call_cancel,
};

/// How long the answer waits for its job: a local run of thousands of names ends well within
/// it; a slow server's answers as queued.
const SETTLE: Duration = Duration::from_secs(5);

/// What an undo of `steps` (each: the name before, the name after) puts back: per step a name
/// an entry has after it, and the name that entry had before the run. A cancelled run can have
/// stopped at any of them, so every name on the way is paired, a temporary one included.
pub(super) fn reversed<'a>(steps: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut pairs = Vec::new();
    // The name an entry has now, and the one it had first.
    let mut first_names: HashMap<&str, &str> = HashMap::new();
    for &(from, to) in steps {
        let first = first_names.remove(from).unwrap_or(from);
        first_names.insert(to, first);
        pairs.push((to, first));
    }
    pairs
}

impl RcMcpServer {
    /// `request` applied as MCP; the answer carries the job as it ended, when it ended within
    /// [`SETTLE`].
    pub(super) async fn apply_settled(&self, request: MultiRenameRequest) -> ToolResult {
        let applied = self
            .context
            .engine
            .dispatch_mcp_cancellable(Command::MultiRenameApply(request), call_cancel())
            .await;
        respond(match applied {
            Ok(Outcome::RenameRun { run, dir, job }) => Ok(Outcome::RenameRun {
                run,
                dir,
                job: Box::new(self.settled(*job).await),
            }),
            other => other,
        })
    }

    /// `job` once it ended, or as it was when it did not end within [`SETTLE`].
    async fn settled(&self, job: JobSnapshot) -> JobSnapshot {
        let ended = self.context.engine.ops().wait(job.id);
        match tokio::time::timeout(SETTLE, ended).await {
            Ok(Ok(ended)) => ended,
            // Still running, or no longer known to the queue: as it was queued.
            Ok(Err(_)) | Err(_) => job,
        }
    }
}

#[cfg(test)]
#[path = "multi_rename_settled_tests.rs"]
mod tests;
