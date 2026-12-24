//! What a question names, and the check that an answer holds for nothing else (RC-130-31).
//!
//! A server is named by its connection's name and address, and the call finds the connection by
//! that name or its number when it runs. While the question stands, connections can be renamed or
//! led elsewhere, and entries can change. So what the question named - the server a call writes to
//! (`remote_ask.rs`) and what its numbers stand for (`named.rs`) - is read again once the person
//! allowed the call, once a code is redeemed, and before a call allowed for the session runs.
//! Where it reads otherwise by then, the call does not run: `target_changed`, or for a code a new
//! question.

use rc_engine::{McpJudged, McpPin, with_mcp_judged, with_mcp_pins};
use rmcp::model::CallToolResult;
use serde_json::{Map, Value};

use crate::{
    answer::error_result,
    ask::Gate,
    freeze::{Frozen, hold},
    named::{Named, named},
    remote_ask::{self, Remote},
    server::McpContext,
};

/// What one question named besides the call's arguments.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct About {
    /// The server the call writes to, or the new host it saves.
    pub(crate) remote: Option<Remote>,
    /// What its numbers stand for.
    pub(crate) named: Named,
}

/// A call as it runs: its arguments, and the panels pinned for it.
#[derive(Clone, Copy)]
pub(crate) struct Run<'a> {
    pub(crate) tool: &'a str,
    pub(crate) arguments: Option<&'a Map<String, Value>>,
    pub(crate) pins: &'a [McpPin],
}

impl<'a> Run<'a> {
    /// The call `arguments` of `tool`, or what it was frozen to.
    pub(crate) fn of(
        tool: &'a str,
        arguments: Option<&'a Map<String, Value>>,
        frozen: Option<&'a Frozen>,
    ) -> Self {
        match frozen {
            Some(frozen) => Self {
                tool,
                arguments: Some(&frozen.arguments),
                pins: &frozen.pins,
            },
            None => Self {
                tool,
                arguments,
                pins: &[],
            },
        }
    }
}

impl About {
    /// What a question about `run` names; its server was found already.
    pub(crate) async fn of(context: &McpContext, run: Run<'_>, remote: Option<&Remote>) -> Self {
        Self {
            remote: remote.cloned(),
            // Boxed: the gate's future would otherwise hold every lookup inline.
            named: Box::pin(named(context, run.tool, run.arguments, run.pins)).await,
        }
    }

    /// Whether `run` still acts on what the question named.
    pub(crate) async fn holds(&self, context: &McpContext, run: Run<'_>) -> bool {
        server_holds(context, run, self.remote.as_ref()).await
            && self.named == Self::of(context, run, None).await.named
    }
}

/// The server a call writes to or the new host it saves, `None` for any other call; and for one
/// that writes where a panel shows the call as it was judged, both panels pinned (`freeze::hold`):
/// what runs without a question. A saved list is read as the one its class was `judged_on`.
pub(crate) async fn judged(
    context: &McpContext,
    tool: &str,
    arguments: Option<&Map<String, Value>>,
    judged_on: &McpJudged,
) -> (Option<Remote>, Option<Frozen>) {
    let held = hold(&context.engine, tool, arguments);
    let run = Run::of(tool, arguments, held.as_ref());
    let remote = match judged_on.holds_a_list() {
        true => with_mcp_judged(judged_on.clone(), server_of(context, run)).await,
        false => server_of(context, run).await,
    };
    (remote, held)
}

/// The server `run` writes to now, on its pinned panels.
async fn server_of(context: &McpContext, run: Run<'_>) -> Option<Remote> {
    let found = remote_ask::remote(context, run.tool, run.arguments);
    Box::pin(with_mcp_pins(run.pins.to_vec(), found)).await
}

/// Whether `run` still writes to `asked`, the server found for it before.
async fn server_holds(context: &McpContext, run: Run<'_>, asked: Option<&Remote>) -> bool {
    match (asked, server_of(context, run).await) {
        (None, None) => true,
        (Some(asked), Some(now)) => asked.host == now.host,
        // The host is a stored one by now, or the call writes files as root to no server of its
        // own (`root_ask.rs`, which looks at that server itself).
        (Some(asked), None) => {
            remote_ask::saves_a_host(run.tool) || asked.root.as_ref() == Some(&asked.host)
        }
        (None, Some(_)) => false,
    }
}

/// The gate's step for a call allowed for the session: it runs `frozen` on the server its grant
/// was looked up for.
pub(crate) async fn granted(
    context: &McpContext,
    tool: &str,
    arguments: Option<&Map<String, Value>>,
    remote: Option<&Remote>,
    frozen: Option<Frozen>,
) -> Gate {
    let run = Run::of(tool, arguments, frozen.as_ref());
    if server_holds(context, run, remote).await {
        Gate::Run(frozen)
    } else {
        Gate::Answer(changed(tool))
    }
}

/// The refusal of a call that would act on something else than its question named.
pub(crate) fn changed(tool: &str) -> CallToolResult {
    error_result(
        "target_changed",
        &format!(
            "what {tool} acts on was changed meanwhile: a server, a connection or an entry is not \
             the one asked about any more; nothing was done. Call it again: the person is asked \
             about it as it is now"
        ),
    )
}

#[cfg(test)]
#[path = "about_tests.rs"]
mod tests;
