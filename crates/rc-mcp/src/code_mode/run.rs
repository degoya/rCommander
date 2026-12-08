//! A run's driver: starts the program's thread ([`super::js`]), takes its tool calls, runs each
//! through the server's own `call_tool` - the gate, the guards, the mask and the audit log, as a
//! direct call - at most [`CALLS_AT_ONCE`] at a time, and answers the program's result or why
//! it ended.
//!
//! The deadline, the call limit and the client's cancel stop the program wherever it is and
//! end its calls still running; their partial results are dropped. A queue job one of them
//! started goes on, as after a direct call.

use std::{
    collections::VecDeque,
    sync::{Arc, LazyLock},
    time::Instant,
};

use rmcp::{
    RoleServer, ServerHandler as _,
    model::{CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock},
    service::RequestContext,
};
use serde_json::{Map, Value, json};
use tokio::{
    sync::{Semaphore, mpsc},
    task::JoinSet,
};
use tokio_util::sync::CancellationToken;

use super::{
    CALLS_AT_ONCE, CODE_MAX_BYTES, MAX_CALLS, RUNS_AT_ONCE, TIME_LIMIT,
    js::{self, Finish, Program, Request},
};
use crate::{RcMcpServer, answer::ToolResult, recover::LogPanic as _};

/// The places for runs in this process ([`RUNS_AT_ONCE`]).
static RUNS: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(RUNS_AT_ONCE)));

/// Why a run ended.
#[derive(Debug)]
enum End {
    Finished(Finish),
    /// A limit the driver holds: time or calls.
    Limit {
        code: &'static str,
        message: String,
    },
    Cancelled,
}

/// Runs `code` with `input` for the call whose context is `context`, and answers its result:
/// `{"result", "calls", "run"}`, or an error with its `code`, the `message`, the program's
/// `line` where one is known, `calls` and `run`.
pub(crate) async fn execute(
    server: &RcMcpServer,
    code: String,
    input: Option<Value>,
    context: RequestContext<RoleServer>,
) -> ToolResult {
    let run = crate::confirm::random_hex(4);
    if code.len() > CODE_MAX_BYTES {
        return Ok(ended(
            "invalid_params",
            &format!(
                "the program has {} bytes; at most {CODE_MAX_BYTES} are taken",
                code.len()
            ),
            None,
            0,
            &run,
        ));
    }
    let cancel = context.ct.clone();
    let place = tokio::select! {
        place = RUNS.clone().acquire_owned() => place,
        () = cancel.cancelled() => return Ok(ended("cancelled", "the run was cancelled", None, 0, &run)),
    };
    let Ok(place) = place else {
        return Ok(ended("code_error", "no run can start", None, 0, &run));
    };
    let deadline = tokio::time::Instant::now() + TIME_LIMIT;
    let program = Program {
        code,
        input: input.unwrap_or(Value::Null).to_string(),
        deadline: Instant::now() + TIME_LIMIT,
    };
    // Dropped with this call, the guard stops the program even when nobody else does.
    let stop = CancellationToken::new();
    let _stop_on_drop = stop.clone().drop_guard();
    let (calls, mut requests) = mpsc::channel::<Request>(CALLS_AT_ONCE * 2);
    let mut finished = match js::spawn(program, calls, stop.clone(), place) {
        Ok(finished) => finished,
        Err(error) => {
            return Ok(ended(
                "code_error",
                &format!("the program's thread did not start: {error}"),
                None,
                0,
                &run,
            ));
        }
    };
    let mut running = JoinSet::new();
    let mut waiting = VecDeque::new();
    let mut count = 0;
    let end = loop {
        while running.len() < CALLS_AT_ONCE
            && let Some(request) = waiting.pop_front()
        {
            running.spawn(inner_call(
                server.clone(),
                context.clone(),
                run.clone(),
                request,
            ));
        }
        tokio::select! {
            biased;
            () = cancel.cancelled() => break End::Cancelled,
            () = tokio::time::sleep_until(deadline) => {
                break End::Limit {
                    code: "code_limit_time",
                    message: format!("the program ran longer than {} s", TIME_LIMIT.as_secs()),
                };
            }
            finish = &mut finished => {
                break End::Finished(finish.unwrap_or_else(|_| Finish::Failed {
                    code: "code_error",
                    message: "the program's thread ended without an answer".to_owned(),
                    line: None,
                }));
            }
            Some(request) = requests.recv() => {
                count += 1;
                if count > MAX_CALLS {
                    count = MAX_CALLS;
                    break End::Limit {
                        code: "code_limit_calls",
                        message: format!("the program made more than {MAX_CALLS} tool calls"),
                    };
                }
                waiting.push_back(request);
            }
            Some(joined) = running.join_next(), if !running.is_empty() => {
                let _ = joined.log_panic("code mode inner call");
            }
        }
    };
    // The program's thread ends on the stop and frees its place then.
    stop.cancel();
    running.abort_all();
    Ok(match end {
        End::Finished(Finish::Value(text)) => match serde_json::from_str::<Value>(&text) {
            Ok(result) => CallToolResult::success(vec![ContentBlock::text(
                json!({ "result": result, "calls": count, "run": run }).to_string(),
            )]),
            Err(error) => ended("code_error", &error.to_string(), None, count, &run),
        },
        End::Finished(Finish::Failed {
            code,
            message,
            line,
        }) => ended(code, &message, line, count, &run),
        End::Finished(Finish::Stopped) | End::Cancelled => {
            ended("cancelled", "the run was cancelled", None, count, &run)
        }
        End::Limit { code, message } => ended(code, &message, None, count, &run),
    })
}

/// A run's error answer.
fn ended(code: &str, message: &str, line: Option<u32>, calls: usize, run: &str) -> CallToolResult {
    let mut body = json!({ "error": message, "code": code, "calls": calls, "run": run });
    if let (Some(line), Some(fields)) = (line, body.as_object_mut()) {
        fields.insert("line".to_owned(), json!(line));
    }
    CallToolResult::error(vec![ContentBlock::text(body.to_string())])
}

/// One of the program's calls through the server's `call_tool`, as an inner call of `run`; the
/// reply goes back to the program.
async fn inner_call(
    server: RcMcpServer,
    context: RequestContext<RoleServer>,
    run: String,
    request: Request,
) {
    let reply = match serde_json::from_str::<Value>(&request.arguments) {
        Ok(Value::Object(arguments)) => {
            let mut inner = context;
            // The client's cancel of the run reaches every call it made.
            inner.ct = inner.ct.child_token();
            let call = CallToolRequestParams::new(request.tool).with_arguments(arguments);
            let answer = super::within_run(run, server.call_tool(call, inner)).await;
            reply_of(&answer)
        }
        Ok(_) | Err(_) => error_reply("invalid_params", "the arguments of rc.call are one object"),
    };
    let _ = request.reply.send(reply);
}

/// A tool's answer as the program's reply: `{"ok": <the answer's JSON>}`, or
/// `{"error": {"code", "message"}}` for a refusal or a failure.
pub(crate) fn reply_of(answer: &Result<CallToolResponse, rmcp::ErrorData>) -> String {
    let result = match answer {
        Ok(CallToolResponse::Complete(result)) => result,
        Ok(_) => {
            return error_reply(
                "code_error",
                "the tool answered with something a program cannot take",
            );
        }
        Err(error) => return error_reply(&crate::audit::code_of(answer), &error.message),
    };
    let body = result.structured_content.clone().unwrap_or_else(|| {
        let text = result
            .content
            .first()
            .and_then(|content| content.as_text())
            .map(|text| text.text.clone())
            .unwrap_or_default();
        serde_json::from_str(&text).unwrap_or(Value::String(text))
    });
    if result.is_error == Some(true) {
        let message = body
            .get("error")
            .and_then(Value::as_str)
            .map_or_else(|| body.to_string(), str::to_owned);
        return error_reply(&crate::audit::code_of(answer), &message);
    }
    let mut reply = Map::new();
    reply.insert("ok".to_owned(), body);
    Value::Object(reply).to_string()
}

fn error_reply(code: &str, message: &str) -> String {
    json!({ "error": { "code": code, "message": message } }).to_string()
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "run_guard_tests.rs"]
mod guard_tests;
