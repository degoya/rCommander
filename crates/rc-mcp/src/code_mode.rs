//! Code Mode (RC-120-10, `docs/adr/0005-mcp-code-mode.md`): an agent sends one JavaScript
//! program (`code_execute`) that calls rCommander's tools itself with `await rc.call(tool, args)`
//! and answers only its result.
//!
//! The program runs in QuickJS on a thread of its own ([`js`]), with a memory and a stack limit
//! and an interrupt handler for the deadline; it has no module loader, no `std`/`os` modules,
//! no network, no file system and no environment: `rc.call` is its only way out. Every call goes
//! through the server's own `call_tool` ([`run`]): the arguments check, the network-share check,
//! the policy, the guards, the mask and the audit log, as a direct call does. Stage 1 lets a
//! program call only `Read` tools; any other class ends in `code_mode_read_only` before anyone
//! is asked ([`refuse_inner`]), and `code_execute` cannot call itself.
//!
//! Off by default: the protected setting `mcp.code_mode` is switched only in the settings
//! dialog. Off, `code_execute` and `code_api` are left out of `tools/list` and a call of either
//! answers `code_mode_off`.

pub(crate) mod api;
pub(crate) mod audit;
pub(crate) mod js;
pub(crate) mod run;

use std::time::Duration;

use rc_engine::CommandClass;
use rmcp::model::{CallToolResult, Tool};

use crate::{answer::error_result, config::SETTINGS_PAGE};

/// The tool that runs a program.
pub(crate) const EXECUTE_TOOL: &str = "code_execute";

/// The tool that describes the `Read` tools a program can call.
pub(crate) const API_TOOL: &str = "code_api";

/// How long a run may take, from its start to its answer.
pub(crate) const TIME_LIMIT: Duration = Duration::from_secs(10);

/// How many tool calls one run may make.
pub(crate) const MAX_CALLS: usize = 500;

/// How many of a run's tool calls run at once; the rest wait their turn.
pub(crate) const CALLS_AT_ONCE: usize = 8;

/// The most bytes of a run's result, as JSON text.
pub(crate) const RESULT_MAX_BYTES: usize = 1024 * 1024;

/// The most memory QuickJS may allocate for one run.
pub(crate) const MEMORY_LIMIT_BYTES: usize = 64 * 1024 * 1024;

/// The most stack one run's JavaScript may use.
pub(crate) const STACK_LIMIT_BYTES: usize = 1024 * 1024;

/// The most bytes of a program's source.
pub(crate) const CODE_MAX_BYTES: usize = 64 * 1024;

/// How many runs go at once in this process; a further one waits for a free place. Each holds a
/// thread and up to [`MEMORY_LIMIT_BYTES`].
pub(crate) const RUNS_AT_ONCE: usize = 4;

tokio::task_local! {
    /// The run an inner call belongs to: its id.
    static RUN: String;
}

/// Runs `call`, one inner call of the run `id`: the gate refuses what a program may not call
/// ([`refuse_inner`]) and the audit log names the run ([`logged_session`]).
pub(crate) async fn within_run<F: std::future::Future>(id: String, call: F) -> F::Output {
    RUN.scope(id, call).await
}

/// The id of the run the current call is an inner call of; `None` for a direct call.
pub(crate) fn current_run() -> Option<String> {
    RUN.try_with(String::clone).ok()
}

/// The session an audit row names: `session` itself for a direct call, `session code:<run>` for
/// an inner call, so the settings dialog lists one run's calls together and the run's own row
/// (`run` among its arguments) names the same id.
pub(crate) fn logged_session(session: String) -> String {
    match current_run() {
        Some(run) => format!("{session} code:{run}"),
        None => session,
    }
}

/// Whether `tool` belongs to Code Mode and is held to `mcp.code_mode`.
pub(crate) fn is_code_tool(tool: &str) -> bool {
    tool == EXECUTE_TOOL || tool == API_TOOL
}

/// The refusal of a call of a Code Mode tool while `mcp.code_mode` is off.
pub(crate) fn refuse_off() -> CallToolResult {
    error_result(
        "code_mode_off",
        &format!("Code Mode is switched off; the person switches it on under {SETTINGS_PAGE}"),
    )
}

/// What the gate answers an inner call of a program that stage 1 does not let through: another
/// run (`code_execute` inside a program) or a tool of a class other than `Read`. `None` for a
/// direct call and for an inner `Read` call, which the gate goes on to hold like a direct one.
pub(crate) fn refuse_inner(tool: &str, class: CommandClass) -> Option<CallToolResult> {
    current_run()?;
    if tool == EXECUTE_TOOL {
        return Some(error_result(
            "code_mode_nested",
            "a program cannot start another program",
        ));
    }
    (class != CommandClass::Read).then(|| {
        error_result(
            "code_mode_read_only",
            &format!(
                "a program may call only read tools; {tool} is a {} tool, call it directly",
                class.as_str()
            ),
        )
    })
}

/// `tools` without the Code Mode tools while `code_mode` is off.
pub(crate) fn listed(tools: Vec<Tool>, code_mode: bool) -> Vec<Tool> {
    if code_mode {
        return tools;
    }
    tools
        .into_iter()
        .filter(|tool| !is_code_tool(tool.name.as_ref()))
        .collect()
}
