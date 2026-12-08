use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::{Finish, Program, Request, line_of, spawn};

/// Runs `code` with `input`; every `rc.call` answers `{"ok": {"tool": <tool>, "args": <args>}}`.
async fn run_with(code: &str, input: Value, within: Duration) -> (Finish, usize) {
    let (calls, mut requests) = mpsc::channel::<Request>(16);
    let program = Program {
        code: code.to_owned(),
        input: input.to_string(),
        deadline: Instant::now() + within,
    };
    let finish = spawn(program, calls, CancellationToken::new(), ()).expect("thread");
    let answering = tokio::spawn(async move {
        let mut count = 0;
        while let Some(request) = requests.recv().await {
            count += 1;
            let args: Value = serde_json::from_str(&request.arguments).expect("json arguments");
            let reply = json!({ "ok": { "tool": request.tool, "args": args } });
            let _ = request.reply.send(reply.to_string());
        }
        count
    });
    let finish = finish.await.expect("the thread answers");
    let count = answering.await.expect("answering");
    (finish, count)
}

async fn run(code: &str) -> Finish {
    run_with(code, Value::Null, Duration::from_secs(10)).await.0
}

fn value(finish: &Finish) -> Value {
    match finish {
        Finish::Value(text) => serde_json::from_str(text).expect("json"),
        other => panic!("a value: {other:?}"),
    }
}

fn code_of(finish: &Finish) -> &'static str {
    match finish {
        Finish::Failed { code, .. } => code,
        other => panic!("a failure: {other:?}"),
    }
}

#[tokio::test]
async fn a_program_returns_its_value_as_json() {
    assert_eq!(value(&run("return 1 + 2;").await), json!(3));
    assert_eq!(
        value(&run("return { a: [1, 'b'] };").await),
        json!({ "a": [1, "b"] })
    );
    assert_eq!(value(&run("let x = 1;").await), Value::Null);
}

#[tokio::test]
async fn input_reaches_the_program_and_rc_call_the_host() {
    let (finish, calls) = run_with(
        "input.x = 9; const a = await rc.call('list_dir', { path: input.dir });\n\
         const [b, c] = await Promise.all([rc.call('x'), rc.call('y', {})]);\n\
         return [a, b.tool, c.args, input.x];",
        json!({ "dir": "/tmp", "x": 1 }),
        Duration::from_secs(10),
    )
    .await;
    assert_eq!(
        value(&finish),
        json!([{ "tool": "list_dir", "args": { "path": "/tmp" } }, "x", {}, 9])
    );
    assert_eq!(calls, 3);
}

#[tokio::test]
async fn an_error_reply_throws_with_its_code() {
    let (calls, mut requests) = mpsc::channel::<Request>(4);
    let program = Program {
        code: "try { await rc.call('ops_delete', {}); } catch (e) { return [e.code, e.message, e.tool]; }"
            .to_owned(),
        input: "null".to_owned(),
        deadline: Instant::now() + Duration::from_secs(10),
    };
    let finish = spawn(program, calls, CancellationToken::new(), ()).expect("thread");
    let request = requests.recv().await.expect("a call");
    let reply = json!({ "error": { "code": "code_mode_read_only", "message": "read only" } });
    request.reply.send(reply.to_string()).expect("reply");
    assert_eq!(
        value(&finish.await.expect("end")),
        json!(["code_mode_read_only", "read only", "ops_delete"])
    );
}

#[tokio::test]
async fn the_host_is_out_of_reach() {
    let answer = run(
        "return [typeof fetch, typeof require, typeof process, typeof std, typeof os, \
         typeof performance, typeof __rc_call, typeof setTimeout, Object.keys(globalThis)];",
    )
    .await;
    assert_eq!(
        value(&answer),
        json!([
            "undefined",
            "undefined",
            "undefined",
            "undefined",
            "undefined",
            "undefined",
            "undefined",
            "undefined",
            []
        ])
    );
    let required = run("return require('fs');").await;
    assert_eq!(code_of(&required), "code_error");
    let imported = run("const fs = await import('fs');\nreturn fs;").await;
    assert_eq!(code_of(&imported), "code_error", "{imported:?}");
    let fetched = run("return await fetch('https://example.org');").await;
    assert_eq!(code_of(&fetched), "code_error");
    let static_import = run("import fs from 'fs';").await;
    assert_eq!(code_of(&static_import), "code_error");
}

/// The program runs in strict mode: replacing `rc`, its `call` or `input` throws.
#[tokio::test]
async fn rc_and_input_cannot_be_replaced() {
    let answer = run(
        "const tries = [];\n\
         for (const change of [() => { rc.call = 1; }, () => { globalThis.rc = 2; }, () => { input = 3; }]) {\n\
           try { change(); tries.push('changed'); } catch (e) { tries.push(e.name); }\n\
         }\n\
         return [tries, typeof rc.call, input];",
    )
    .await;
    assert_eq!(
        value(&answer),
        json!([["TypeError", "TypeError", "TypeError"], "function", null])
    );
}

#[tokio::test]
async fn a_syntax_error_names_its_line() {
    let answer = run("const a = 1;\nconst b = 2;\nreturn a +* b;").await;
    let Finish::Failed {
        code,
        message,
        line,
    } = answer
    else {
        panic!("a failure: {answer:?}");
    };
    assert_eq!(code, "code_error");
    assert!(message.contains("SyntaxError"), "{message}");
    assert_eq!(line, Some(3), "{message}");
}

#[tokio::test]
async fn a_thrown_error_names_its_line() {
    let answer = run("let a = 1;\n\nthrow new TypeError('bad ' + a);").await;
    assert_eq!(
        answer,
        Finish::Failed {
            code: "code_error",
            message: "TypeError: bad 1".to_owned(),
            line: Some(3),
        }
    );
    let thrown = run("throw 'plain';").await;
    assert!(
        matches!(thrown, Finish::Failed { code: "code_error", ref message, .. } if message == "plain")
    );
    // A bare `null` is what QuickJS throws when it cannot build its out-of-memory error.
    assert_eq!(code_of(&run("throw null;").await), "code_limit_memory");
    assert_eq!(code_of(&run("throw 'null';").await), "code_error");
}

#[tokio::test]
async fn an_endless_loop_ends_at_the_deadline() {
    let started = Instant::now();
    let (answer, _) = run_with("while (true) {}", Value::Null, Duration::from_millis(300)).await;
    assert_eq!(code_of(&answer), "code_limit_time");
    assert!(started.elapsed() < Duration::from_secs(5));
    // Not even a catch keeps it going.
    let (caught, _) = run_with(
        "for (;;) { try { while (true) {} } catch (e) {} }",
        Value::Null,
        Duration::from_millis(300),
    )
    .await;
    assert_eq!(code_of(&caught), "code_limit_time");
}

#[tokio::test]
async fn a_memory_hog_ends_at_the_memory_limit() {
    let answer = run("const a = []; for (;;) { a.push('x'.repeat(1 << 20) + a.length); }").await;
    assert_eq!(code_of(&answer), "code_limit_memory", "{answer:?}");
    let big_eval = run("return eval('1+'.repeat(1 << 26) + '1');").await;
    assert_eq!(code_of(&big_eval), "code_limit_memory", "{big_eval:?}");
    let deep = run("function f(n) { return f(n + 1) + 1; }\nreturn f(0);").await;
    assert_eq!(code_of(&deep), "code_limit_memory", "{deep:?}");
}

#[tokio::test]
async fn a_result_over_the_limit_is_refused() {
    let answer = run("return 'x'.repeat(1024 * 1024 + 1);").await;
    assert_eq!(code_of(&answer), "code_limit_result");
    let fits = run("return 'x'.repeat(1000);").await;
    assert!(matches!(fits, Finish::Value(_)));
}

#[tokio::test]
async fn stop_ends_a_waiting_and_a_running_program() {
    for code in ["await rc.call('slow');", "while (true) {}"] {
        let (calls, mut requests) = mpsc::channel::<Request>(4);
        let stop = CancellationToken::new();
        let program = Program {
            code: code.to_owned(),
            input: "null".to_owned(),
            deadline: Instant::now() + Duration::from_secs(30),
        };
        let finish = spawn(program, calls, stop.clone(), ()).expect("thread");
        let held = tokio::spawn(async move { requests.recv().await });
        tokio::time::sleep(Duration::from_millis(100)).await;
        stop.cancel();
        let end = tokio::time::timeout(Duration::from_secs(5), finish)
            .await
            .expect("ends in time")
            .expect("answers");
        assert_eq!(end, Finish::Stopped, "{code}");
        held.abort();
    }
}

/// Cold start and memory for the job's verification note (RC-120-10): a run from the thread's
/// start to its result, and QuickJS's memory once a context stands.
#[tokio::test]
async fn cold_start_and_memory_are_measured() {
    let started = Instant::now();
    for _ in 0..20 {
        assert!(matches!(run("return 1;").await, Finish::Value(_)));
    }
    let each = started.elapsed() / 20;
    let runtime = rquickjs::AsyncRuntime::new().expect("runtime");
    let _context = rquickjs::AsyncContext::custom::<super::Intrinsics>(&runtime)
        .await
        .expect("context");
    let usage = runtime.memory_usage().await;
    println!(
        "code mode: {each:?} per run from thread start to result; {} bytes used, {} bytes malloc'd after the context",
        usage.memory_used_size, usage.malloc_size
    );
    assert!(each < Duration::from_millis(500));
}

#[test]
fn the_line_is_read_from_the_stack() {
    assert_eq!(line_of("    at <anonymous> (program:7:3)\n"), Some(7));
    assert_eq!(line_of("SyntaxError at program:12"), Some(12));
    assert_eq!(line_of("at <eval> (other:3:1)"), None);
}
