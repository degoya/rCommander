//! What an MCP call's class was judged on, and the check that its run still finds it so
//! (RC-080-66), as `mcp_pins.rs` holds the panels a question showed.
//!
//! `Engine::judge_class` reads stored content to judge a class - a saved queue list with a job
//! that overwrites is destructive - and the call ran later on what it read again then:
//! `queue.save` replaces a list under its id, so a list judged harmless could be swapped for one
//! that overwrites in between. The gate now runs the call with what was judged held
//! ([`with_mcp_judged`]), and `queue.load` refuses a list that is no longer the one judged with
//! `queue_changed` ([`check_judged_queue`]). `queue.save` of a list loaded at the start is judged
//! on the list's overwriting jobs in the same way ([`judged_to_save`], RC-130-21).

use std::future::Future;

use rc_ops::JobId;

use crate::EngineError;

tokio::task_local! {
    /// What the class of the running MCP call was judged on.
    static JUDGED: McpJudged;
}

/// The stored content an MCP call's class was judged on; its run must find it unchanged.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpJudged {
    /// The saved queue list a `queue.load` was judged on: its id and its entries, `None` for a
    /// list that was not there.
    pub(crate) queue: Option<(i64, Option<Vec<String>>)>,
    /// The overwriting jobs a `queue.save` of a list loaded at the start was judged on.
    pub(crate) saves: Option<Vec<JobId>>,
    /// A writing call was judged while no panel showed files as root (RC-120-78).
    pub(crate) no_root: bool,
}

impl McpJudged {
    /// Whether the call was judged on a saved queue list: its places are read with this held.
    #[must_use]
    pub fn holds_a_list(&self) -> bool {
        self.queue.is_some()
    }
}

/// Whether the running MCP call was judged as one that writes no file as root.
pub(crate) fn judged_without_root() -> bool {
    JUDGED.try_with(|judged| judged.no_root).unwrap_or(false)
}

/// Whether the running MCP call's class was judged on the overwriting job `job` of the list it
/// saves; always outside such a call.
pub(crate) fn judged_to_save(job: JobId) -> bool {
    JUDGED
        .try_with(|judged| judged.saves.as_ref().is_none_or(|jobs| jobs.contains(&job)))
        .unwrap_or(true)
}

/// Runs `future`, one MCP tool call, with what its class was judged on held.
pub async fn with_mcp_judged<F: Future>(judged: McpJudged, future: F) -> F::Output {
    JUDGED.scope(judged, future).await
}

/// Refuses with `queue_changed` when the running MCP call's class was judged on another content
/// of saved list `saved` than `entries`, the one it loads now; `Ok` outside such a call.
pub(crate) fn check_judged_queue(saved: i64, entries: &[String]) -> Result<(), EngineError> {
    let changed = JUDGED
        .try_with(|judged| match &judged.queue {
            Some((id, judged)) if *id == saved => judged.as_deref() != Some(entries),
            _ => false,
        })
        .unwrap_or(false);
    if changed {
        return Err(EngineError::SavedQueueChanged { saved });
    }
    Ok(())
}

#[cfg(test)]
#[path = "mcp_judged_tests.rs"]
mod tests;
