//! A run's row in the MCP audit log: the run's id, how many tools it called and its program cut
//! and masked, with the input's start; its result code is the row's code. Each inner call is a
//! row of its own, under the session `<session> code:<run>` ([`super::logged_session`]), so the
//! settings dialog lists a run's calls together and the run's row names the same id. No schema
//! change: the run's facts are in the row's arguments, which the log keeps anyway.

use rc_db::{MCP_AUDIT_ARGUMENTS_MAX_BYTES, cut_to_bytes};
use rmcp::model::CallToolResponse;
use serde_json::{Map, Value, json};

use super::EXECUTE_TOOL;
use crate::{
    audit::{cut_logged, rendered_arguments},
    mask,
    server::McpContext,
};

/// The most bytes of the input's JSON a run's row keeps.
const INPUT_MAX_BYTES: usize = 256;

/// What a run's answer says about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RunFacts {
    pub(crate) id: String,
    pub(crate) calls: u64,
}

/// The run behind `answer` when `tool` is `code_execute` and it ran; `None` for a call the gate
/// refused before it, and for every other tool.
pub(crate) fn run_of(
    tool: &str,
    answer: &Result<CallToolResponse, rmcp::ErrorData>,
) -> Option<RunFacts> {
    if tool != EXECUTE_TOOL {
        return None;
    }
    let Ok(CallToolResponse::Complete(result)) = answer else {
        return None;
    };
    let text = &result.content.first()?.as_text()?.text;
    let body: Value = serde_json::from_str(text).ok()?;
    Some(RunFacts {
        id: body.get("run")?.as_str()?.to_owned(),
        calls: body.get("calls")?.as_u64()?,
    })
}

/// The run's row arguments: `calls`, `code` (cut to fit), `input` (its JSON's start) and `run`,
/// masked first and spelled out as every row's arguments are, within the row's bound - the program is
/// cut first, so the run's id is never.
pub(crate) fn logged_run(
    context: &McpContext,
    arguments: Option<&Map<String, Value>>,
    run: &RunFacts,
) -> String {
    // Masked before anything is cut: a secret cut in two would no longer be known, and one
    // inside the input's JSON text would be escaped there (review of RC-120-28).
    let scrubber = context.engine.secret_scrubber();
    let known = |text: &str| scrubber.scrub(text);
    let mut code = arguments
        .and_then(|arguments| arguments.get("code"))
        .filter(|code| code.is_string())
        .cloned()
        .unwrap_or_else(|| Value::String(String::new()));
    mask::mask_value_with(&mut code, &known);
    let code = code.as_str().unwrap_or_default();
    let input = arguments
        .and_then(|arguments| arguments.get("input"))
        .filter(|input| !input.is_null())
        .cloned()
        .map(|mut input| {
            mask::mask_value_with(&mut input, &known);
            input.to_string()
        });
    let mut budget = code.len();
    loop {
        let mut row = Map::new();
        row.insert("calls".to_owned(), json!(run.calls));
        row.insert("code".to_owned(), json!(cut(code, budget)));
        if let Some(input) = &input {
            row.insert("input".to_owned(), json!(cut(input, INPUT_MAX_BYTES)));
        }
        row.insert("run".to_owned(), json!(run.id));
        let text = rendered_arguments(context, Some(row));
        if text.len() <= MCP_AUDIT_ARGUMENTS_MAX_BYTES || budget == 0 {
            return cut_logged(text);
        }
        budget = budget.saturating_sub(text.len() - MCP_AUDIT_ARGUMENTS_MAX_BYTES + 3);
    }
}

/// `text` cut to `max` bytes with `...` when it was longer.
fn cut(text: &str, max: usize) -> String {
    if text.len() <= max {
        text.to_owned()
    } else {
        format!("{}...", cut_to_bytes(text, max))
    }
}

#[cfg(test)]
#[path = "audit_tests.rs"]
mod tests;
