//! How `multi_rename_apply` answers (RC-080-64): it waits a moment for its job, so the answer
//! itself says how the run ended - completed, or failed with the job's report: reversed by the
//! job's automatic undo (`rename_stopped` with `rolled_back`), or each entry still under a
//! temporary name (`parked`: `temp`, `old`, `new`). `job.kind.rollback` says whether the
//! automatic undo was on. A run that outlasts the wait answers as queued, to follow with
//! ops_list.

use std::time::Duration;

use rc_engine::{Command, JobSnapshot, MultiRenameRequest, Outcome};

use crate::{
    RcMcpServer,
    answer::{ToolResult, respond},
    tools::call_cancel,
};

/// How long the answer waits for its job: a local run of thousands of names ends well within
/// it; a slow server's answers as queued.
const SETTLE: Duration = Duration::from_secs(5);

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
