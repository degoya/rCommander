//! A program's own thread: QuickJS with the run's limits and `rc.call` as its one way out.
//!
//! The thread runs a current-thread tokio runtime that drives QuickJS's promises; a blocking
//! loop in the program therefore blocks only this thread, never one of the server's workers.
//! The runtime has a memory limit ([`MEMORY_LIMIT_BYTES`]), a stack limit
//! ([`STACK_LIMIT_BYTES`]) and an interrupt handler that ends a running program at the deadline
//! or when the run is stopped. The context has only the base objects and `Date`, `eval`,
//! `RegExp`, `JSON`, `Map`/`Set` and `Promise`: no module loader (`import` fails), no
//! `performance` clock, no `std`/`os` module, nothing of the host but `rc.call`. The program runs
//! in strict mode.
//!
//! `rc.call(tool, args)` sends the call to the run's driver ([`super::run`]) as JSON text and
//! resolves with the tool's answer, or throws an `Error` with the answer's `code`.

use std::time::Instant;

use rquickjs::{
    AsyncContext, AsyncRuntime, CatchResultExt as _, CaughtError, Ctx, Function, Promise, Value,
    context::{EvalOptions, intrinsic},
    prelude::Async,
};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use super::{MEMORY_LIMIT_BYTES, RESULT_MAX_BYTES, STACK_LIMIT_BYTES};

/// The program's file name in its errors' stacks: where [`line_of`] finds the line.
const FILE_NAME: &str = "program";

/// The intrinsics a program gets beside the base objects.
type Intrinsics = (
    intrinsic::Date,
    intrinsic::Eval,
    intrinsic::RegExpCompiler,
    intrinsic::RegExp,
    intrinsic::Json,
    intrinsic::MapSet,
    intrinsic::Promise,
);

/// Sets up `rc` and `input` from the host's call function and the input's JSON text, read-only
/// and not enumerable; the host function itself is never a global.
const PRELUDE: &str = r#"(function (call, input) {
  "use strict";
  const parse = JSON.parse, stringify = JSON.stringify;
  const rc = Object.freeze({
    call: async function (tool, args) {
      // Made before the await: only then does its stack hold the program's line.
      const error = new Error();
      const reply = parse(await call(String(tool), stringify(args === undefined ? {} : args)));
      if (reply.error !== undefined) {
        error.message = reply.error.message;
        error.code = reply.error.code;
        error.tool = String(tool);
        throw error;
      }
      return reply.ok;
    },
  });
  const fixed = { enumerable: false, writable: false, configurable: false };
  Object.defineProperty(globalThis, "rc", Object.assign({ value: rc }, fixed));
  Object.defineProperty(globalThis, "input", Object.assign({ value: parse(input) }, fixed));
})"#;

/// What `rc.call` resolves with when the run is stopped while it waits.
const STOPPED_REPLY: &str = r#"{"error":{"code":"cancelled","message":"the run was stopped"}}"#;

/// One tool call of a program, for the run's driver.
#[derive(Debug)]
pub(crate) struct Request {
    pub(crate) tool: String,
    /// The arguments as JSON text, as the program gave them.
    pub(crate) arguments: String,
    /// Takes the reply: `{"ok": <answer>}` or `{"error": {"code", "message"}}` as JSON text.
    pub(crate) reply: oneshot::Sender<String>,
}

/// What the program's thread is given.
#[derive(Debug, Clone)]
pub(crate) struct Program {
    pub(crate) code: String,
    /// The input as JSON text (`null` without one).
    pub(crate) input: String,
    /// When the interrupt handler ends a running program.
    pub(crate) deadline: Instant,
}

/// How a program ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Finish {
    /// Its value, as JSON text of at most [`RESULT_MAX_BYTES`].
    Value(String),
    /// An error of its own: a syntax error, a thrown exception, a limit it ran into.
    Failed {
        code: &'static str,
        message: String,
        /// The program's line the error names, from 1.
        line: Option<u32>,
    },
    /// Stopped from outside (deadline, call limit, cancel): the driver knows why.
    Stopped,
}

impl Finish {
    fn failed(code: &'static str, message: impl Into<String>) -> Self {
        Self::Failed {
            code,
            message: message.into(),
            line: None,
        }
    }
}

/// Starts `program` on a thread of its own; its calls arrive on `calls`, its end on the answer.
/// `stop` ends it wherever it is; `keep` (a run's place) is held until the thread ends.
///
/// # Errors
///
/// The thread cannot be started.
pub(crate) fn spawn<K: Send + 'static>(
    program: Program,
    calls: mpsc::Sender<Request>,
    stop: CancellationToken,
    keep: K,
) -> std::io::Result<oneshot::Receiver<Finish>> {
    let (finished, finish) = oneshot::channel();
    std::thread::Builder::new()
        .name("rc-mcp-code".to_owned())
        // Room above QuickJS's own stack limit: it checks against the limit, the thread's real
        // stack must be larger.
        .stack_size(STACK_LIMIT_BYTES * 8)
        .spawn(move || {
            let end = match tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
            {
                Ok(runtime) => runtime.block_on(run(program, calls, stop)),
                Err(error) => Finish::failed(
                    "code_error",
                    format!("the program's runtime did not start: {error}"),
                ),
            };
            let _ = finished.send(end);
            drop(keep);
        })?;
    Ok(finish)
}

/// The program from the runtime's start to its end.
async fn run(program: Program, calls: mpsc::Sender<Request>, stop: CancellationToken) -> Finish {
    let runtime = match AsyncRuntime::new() {
        Ok(runtime) => runtime,
        Err(error) => return Finish::failed("code_error", error.to_string()),
    };
    runtime.set_memory_limit(MEMORY_LIMIT_BYTES).await;
    runtime.set_max_stack_size(STACK_LIMIT_BYTES).await;
    let interrupt = stop.clone();
    let deadline = program.deadline;
    runtime
        .set_interrupt_handler(Some(Box::new(move || {
            interrupt.is_cancelled() || Instant::now() >= deadline
        })))
        .await;
    let context = match AsyncContext::custom::<Intrinsics>(&runtime).await {
        Ok(context) => context,
        Err(error) => return Finish::failed("code_limit_memory", error.to_string()),
    };
    let ended = context
        .async_with(async |ctx| evaluate(&ctx, &program, calls, &stop).await)
        .await;
    let end = ended.unwrap_or_else(|error| Finish::failed("code_error", error.to_string()));
    if stop.is_cancelled() {
        Finish::Stopped
    } else if Instant::now() >= deadline && end != Finish::Stopped {
        Finish::failed("code_limit_time", "the program ran out of time")
    } else {
        end
    }
}

/// The program's source as the body of an async function, its first line on line 1.
fn wrapped(code: &str) -> String {
    format!("(async () => {{{code}\n}})()")
}

/// Sets up `rc` and `input`, runs the program and reads its value.
async fn evaluate<'js>(
    ctx: &Ctx<'js>,
    program: &Program,
    calls: mpsc::Sender<Request>,
    stop: &CancellationToken,
) -> Finish {
    let call = Function::new(
        ctx.clone(),
        Async(move |tool: String, arguments: String| {
            let calls = calls.clone();
            async move {
                let (reply, answer) = oneshot::channel();
                let request = Request {
                    tool,
                    arguments,
                    reply,
                };
                if calls.send(request).await.is_err() {
                    return Ok::<_, rquickjs::Error>(STOPPED_REPLY.to_owned());
                }
                Ok(answer.await.unwrap_or_else(|_| STOPPED_REPLY.to_owned()))
            }
        }),
    );
    let set_up = call.and_then(|call| {
        let prelude: Function = ctx.eval(PRELUDE)?;
        prelude.call::<_, ()>((call, program.input.as_str()))
    });
    if let Err(error) = set_up.catch(ctx) {
        return failure(&error);
    }
    let mut options = EvalOptions::default();
    options.strict = true;
    options.filename = Some(FILE_NAME.to_owned());
    let promise: Promise = match ctx
        .eval_with_options(wrapped(&program.code), options)
        .catch(ctx)
    {
        Ok(promise) => promise,
        Err(error) => return failure(&error),
    };
    let value = tokio::select! {
        value = promise.into_future::<Value>() => value,
        () = stop.cancelled() => return Finish::Stopped,
    };
    match value.catch(ctx) {
        Ok(value) => result_text(ctx, value),
        Err(error) => failure(&error),
    }
}

/// The program's value as JSON text: `null` for `undefined` or a function.
fn result_text<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Finish {
    let text = match ctx.json_stringify(value).catch(ctx) {
        Ok(None) => return Finish::Value("null".to_owned()),
        Ok(Some(text)) => text.to_string(),
        Err(error) => return failure(&error),
    };
    match text {
        Ok(text) if text.len() > RESULT_MAX_BYTES => Finish::failed(
            "code_limit_result",
            format!(
                "the result has {} bytes as JSON; at most {RESULT_MAX_BYTES} are answered",
                text.len()
            ),
        ),
        Ok(text) => Finish::Value(text),
        Err(error) => Finish::failed("code_error", error.to_string()),
    }
}

/// A caught error as the run's end: a limit QuickJS enforced, or the program's own error.
fn failure(error: &CaughtError<'_>) -> Finish {
    let (message, stack) = match error {
        CaughtError::Exception(exception) => (
            exception.message().unwrap_or_default(),
            exception.stack().unwrap_or_default(),
        ),
        // QuickJS throws a bare `null` where it cannot even build its "out of memory" error
        // (macOS on arm64); a program's own `throw null` is told the same.
        CaughtError::Value(value) if value.is_null() => {
            return Finish::failed(
                "code_limit_memory",
                format!("the program ran out of memory ({MEMORY_LIMIT_BYTES} bytes) or threw null"),
            );
        }
        CaughtError::Value(value) => (thrown_text(value), String::new()),
        CaughtError::Error(rquickjs::Error::Allocation) => {
            return Finish::failed("code_limit_memory", "the program ran out of memory");
        }
        CaughtError::Error(other) => (other.to_string(), String::new()),
    };
    let lowered = message.to_ascii_lowercase();
    if lowered.contains("out of memory") {
        return Finish::failed(
            "code_limit_memory",
            format!("the program ran out of memory ({MEMORY_LIMIT_BYTES} bytes)"),
        );
    }
    if lowered.contains("stack overflow") || lowered.contains("call stack size") {
        return Finish::failed(
            "code_limit_memory",
            format!("the program ran out of stack ({STACK_LIMIT_BYTES} bytes)"),
        );
    }
    let name = match error {
        CaughtError::Exception(exception) => exception
            .get::<_, Option<String>>("name")
            .ok()
            .flatten()
            .unwrap_or_default(),
        _ => String::new(),
    };
    let message = if name.is_empty() {
        message
    } else {
        format!("{name}: {message}")
    };
    Finish::Failed {
        code: "code_error",
        message,
        line: line_of(&stack),
    }
}

/// A thrown value that is no `Error` (`throw "x"`), as text.
fn thrown_text(value: &Value<'_>) -> String {
    if let Some(text) = value.as_string().and_then(|text| text.to_string().ok()) {
        return text;
    }
    value
        .ctx()
        .json_stringify(value.clone())
        .ok()
        .flatten()
        .and_then(|text| text.to_string().ok())
        .unwrap_or_else(|| format!("a thrown {}", value.type_name()))
}

/// The program's line in an error's stack: the first `program:<line>` in it.
pub(crate) fn line_of(stack: &str) -> Option<u32> {
    let marker = format!("{FILE_NAME}:");
    stack.match_indices(&marker).find_map(|(at, _)| {
        let digits: String = stack[at + marker.len()..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        digits.parse().ok()
    })
}

#[cfg(test)]
#[path = "js_tests.rs"]
mod tests;
