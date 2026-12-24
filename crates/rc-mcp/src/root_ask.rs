//! A server's files as root ask a person (RC-120-78, the owner's decision of 2026-12-16).
//!
//! The engine refuses a call that reaches such files unasked, wherever they are open - a shown
//! panel, a tab behind another one, an archive on the server, a job - and says so
//! ([`rc_engine::with_mcp_root_watch`]). Here the person is asked in the window and the call runs
//! again:
//! - **Reading** is asked once per connection; the yes holds until rCommander closes or the
//!   connection's files as root are switched off. An answer that names such files though the call
//!   opened none (the tabs, the queue) is held back until then.
//! - **Writing** is asked each time, as a destructive call.
//!
//! Without a window, an answer or a yes the call is refused, confirmation codes or not. A program
//! of Code Mode asks nobody: it is refused, and the agent calls a tool directly first.

use rc_engine::{CommandClass, ConnectionId, McpAsk, McpJudged, McpPin, McpVerdict};
use rmcp::{
    RoleServer,
    model::{CallToolRequestParams, CallToolResponse, CallToolResult},
    service::RequestContext,
};
use serde_json::{Map, Value};

use crate::{
    RcMcpServer,
    answer::error_result,
    ask::Gate,
    audit::{Audit, Decision, code_of},
    gate_settings::GateSettings,
    policy::Rule,
    remote_ask::{ROOT_ARGUMENT, Remote, remote, stored_server},
};

/// The engine's refusal of files as root nobody was asked about.
const ASK_CODE: &str = "root_files_ask";

/// How often one call runs at most: writing asked about, then reading on two servers.
const MAX_RUNS: usize = 4;

/// A call the gate let through.
#[derive(Clone)]
pub(crate) struct Call {
    pub(crate) request: CallToolRequestParams,
    pub(crate) context: RequestContext<RoleServer>,
    /// The panels the person was asked about.
    pub(crate) pins: Option<Vec<McpPin>>,
    pub(crate) judged: McpJudged,
}

/// Runs `call`, asking the person where it reaches files as root.
pub(crate) async fn run(
    server: &RcMcpServer,
    mut call: Call,
    audit: &mut Audit,
) -> Result<CallToolResponse, rmcp::ErrorData> {
    let engine = &server.context.engine;
    let tool = call.request.name.to_string();
    for left in (0..MAX_RUNS).rev() {
        // Copied only where the call can be refused.
        let again = (left > 0 && engine.root_in_reach()).then(|| call.clone());
        let tool_run = Box::pin(server.run_tool(call));
        let (answer, wants) = rc_engine::with_mcp_root_watch(tool_run).await;
        let refused = wants.refused.filter(|_| code_of(&answer) == ASK_CODE);
        if refused.is_none() && wants.named.is_empty() {
            return answer;
        }
        if crate::code_mode::current_run().is_some() {
            return Ok(in_a_program().into());
        }
        let Some((id, write)) = refused else {
            for id in wants.named {
                if let Err(refusal) = ask_read(server, &tool, id, audit).await {
                    return Ok(refusal.into());
                }
            }
            return answer;
        };
        let Some(mut next) = again else {
            return answer;
        };
        if write {
            match ask_write(server, &tool, id, &mut next, audit).await? {
                Some(refusal) => return Ok(refusal.into()),
                None => call = next,
            }
            continue;
        }
        if let Err(refusal) = ask_read(server, &tool, id, audit).await {
            return Ok(refusal.into());
        }
        // What an executing call started before it was refused must not start twice.
        if audit.class == Some(CommandClass::Exec) {
            return answer;
        }
        call = next;
    }
    Ok(error_result(
        ASK_CODE,
        &format!("{tool} reaches files as root on too many servers"),
    )
    .into())
}

/// Asks whether agents may read the files of `id` as root, unless a person said so already.
async fn ask_read(
    server: &RcMcpServer,
    tool: &str,
    id: ConnectionId,
    audit: &mut Audit,
) -> Result<(), CallToolResult> {
    let context = &server.context;
    let name = stored_server(&context.db, id.0).await;
    let mut arguments = Map::new();
    arguments.insert(ROOT_ARGUMENT.to_owned(), Value::from(name));
    let ask = McpAsk {
        tool: tool.to_owned(),
        class: CommandClass::Read,
        arguments: crate::ask::shown(tool, Some(&arguments), &context.engine),
        panel: None,
        cursor: false,
        session: None,
    };
    let within = context.answer_within;
    let (code, why) = match context.engine.ask_root_read(id, ask, within).await {
        McpVerdict::Allowed | McpVerdict::AllowedForSession => {
            audit.decision = Decision::Confirmed;
            return Ok(());
        }
        McpVerdict::Denied => (
            "denied_by_user",
            "the person did not let agents read this server's files as root",
        ),
        McpVerdict::TimedOut => (
            "timed_out",
            "nobody answered the question about this server's files as root",
        ),
        McpVerdict::Busy => (
            "too_many_questions",
            "too many calls wait for the person in the rCommander window",
        ),
        McpVerdict::NoWindow => return Err(no_window(tool)),
    };
    audit.decision = Decision::Declined;
    Err(error_result(
        code,
        &format!(
            "{why}, so {tool} answers nothing of them. Do not call it on them again unless the \
             person asks for it"
        ),
    ))
}

/// Asks about `next`, a call that writes files of `id` as root, as about a destructive one; its
/// refusal, or `None` with the call as the question showed it.
async fn ask_write(
    server: &RcMcpServer,
    tool: &str,
    id: ConnectionId,
    next: &mut Call,
    audit: &mut Audit,
) -> Result<Option<CallToolResult>, rmcp::ErrorData> {
    let context = &server.context;
    let class = CommandClass::Destructive;
    audit.class = Some(class);
    audit.decision = Decision::Declined;
    // Confirmation codes are for what an agent may do with nobody there; this is not.
    if !context.engine.has_window() {
        return Ok(Some(no_window(tool)));
    }
    let Ok(settings) = GateSettings::load(&context.db).await else {
        return Ok(Some(error_result(
            "policy_unavailable",
            "the MCP policy setting cannot be read",
        )));
    };
    if settings.policy.decide(class) == Rule::Deny {
        audit.decision = Decision::Denied;
        return Ok(Some(error_result(
            "policy_denied",
            "writing files as root is a destructive call, and those are switched off in \
             rCommander's MCP settings",
        )));
    }
    let arguments = next.request.arguments.as_ref();
    let root = stored_server(&context.db, id.0).await;
    let target = remote(context, tool, arguments).await;
    let shown = Remote {
        root: Some(root.clone()),
        ..target.unwrap_or_else(|| Remote::of(root))
    };
    let session = server.session(&next.context);
    let asked = crate::ask::ask(
        context,
        &settings,
        &session,
        tool,
        class,
        arguments,
        Some(&shown),
    );
    let gate = asked.await?;
    // The server whose files the person read about, or none (RC-130-31).
    if matches!(gate, Gate::Run(_)) && Some(stored_server(&context.db, id.0).await) != shown.root {
        return Ok(Some(crate::about::changed(tool)));
    }
    match gate {
        Gate::Answer(refusal) => return Ok(Some(refusal)),
        Gate::Run(Some(frozen)) => {
            next.request.arguments = Some(frozen.arguments);
            next.pins = Some(frozen.pins);
        }
        Gate::Run(None) => {}
    }
    audit.decision = Decision::Confirmed;
    next.judged = std::mem::take(&mut next.judged).as_root();
    Ok(None)
}

fn no_window(tool: &str) -> CallToolResult {
    error_result(
        "headless_ask_denied",
        &format!(
            "{tool} reaches a server's files as root, and no rCommander window is open to ask a \
             person in; nothing of them is answered"
        ),
    )
}

fn in_a_program() -> CallToolResult {
    error_result(
        ASK_CODE,
        "a person must first allow reading this server's files as root, and a program asks nobody: \
         call a tool that reads them directly once, then run the program again",
    )
}

#[cfg(test)]
#[path = "root_ask_tests.rs"]
mod tests;
