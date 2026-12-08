use std::{fs, time::Duration};

use rc_engine::settings::MCP_CODE_MODE_KEY;
use rmcp::{
    model::{CallToolRequest, CallToolRequestParams, ClientRequest},
    service::PeerRequestOptions,
};
use serde_json::{Value, json};

use crate::{
    policy::{Policy, Rule},
    test_support::{Built, Fixture, call},
};

/// A fixture with Code Mode switched on and `sub/` beside `a.txt` and `b.txt` in its root.
async fn switched_on() -> Built {
    let fixture = Fixture::new();
    fs::write(fixture.root().join("a.txt"), "a").expect("write");
    fs::write(fixture.root().join("b.txt"), "b").expect("write");
    fs::create_dir(fixture.root().join("sub")).expect("mkdir");
    fs::write(fixture.root().join("sub").join("c.txt"), "c").expect("write");
    let built = fixture.build().await;
    built
        .db
        .set(MCP_CODE_MODE_KEY, &true)
        .await
        .expect("switched on");
    built
}

/// `code_execute` with `code` and `input`.
fn program(code: &str, input: Value) -> Value {
    json!({ "code": code, "input": input })
}

#[tokio::test]
async fn switched_off_the_tools_are_not_listed_and_refuse() {
    let built = Fixture::new().build().await;
    let client = built.client().await;
    let names = |tools: Vec<rmcp::model::Tool>| -> Vec<String> {
        tools
            .into_iter()
            .map(|tool| tool.name.into_owned())
            .collect()
    };
    let listed = names(client.list_all_tools().await.expect("tools"));
    assert!(
        !listed.iter().any(|name| name.starts_with("code_")),
        "{listed:?}"
    );
    for (tool, arguments) in [
        ("code_execute", program("return 1;", Value::Null)),
        ("code_api", json!({})),
    ] {
        let answer = call(&client, tool, arguments).await;
        assert_eq!(answer["code"], "code_mode_off", "{tool}: {answer}");
    }
    built
        .db
        .set(MCP_CODE_MODE_KEY, &true)
        .await
        .expect("switched on");
    let listed = names(client.list_all_tools().await.expect("tools"));
    for tool in ["code_execute", "code_api"] {
        assert!(listed.iter().any(|name| name == tool), "{tool}: {listed:?}");
    }
}

/// The acceptance's own example: both panels listed and joined in one program; the answer holds
/// the program's result, the count of its calls and the run, never the listings themselves.
#[tokio::test]
async fn a_program_lists_both_panels_and_answers_only_its_result() {
    let built = switched_on().await;
    let client = built.client().await;
    let code = "const [left, right] = await Promise.all([\n\
                  rc.call('list_dir', { panel: 'left' }),\n\
                  rc.call('list_dir', { panel: 'right', path: input.sub }),\n\
                ]);\n\
                const names = (listing) => listing.entries.map((entry) => entry.name);\n\
                return names(left).concat(names(right)).sort();";
    let answer = call(
        &client,
        "code_execute",
        program(code, json!({ "sub": "sub" })),
    )
    .await;
    assert_eq!(
        answer["result"],
        json!(["a.txt", "b.txt", "c.txt", "sub"]),
        "{answer}"
    );
    assert_eq!(answer["calls"], 2);
    let mut keys: Vec<&String> = answer.as_object().expect("object").keys().collect();
    keys.sort();
    assert_eq!(keys, ["calls", "result", "run"]);

    // One row for the run, one per inner call under the run's session.
    let run = answer["run"].as_str().expect("run id");
    let rows = built.db.mcp_audit_log(None, 50).await.expect("log");
    let inner: Vec<_> = rows
        .iter()
        .filter(|row| row.session.ends_with(&format!(" code:{run}")))
        .collect();
    assert_eq!(inner.len(), 2, "{rows:?}");
    assert!(
        inner
            .iter()
            .all(|row| row.tool == "list_dir" && row.code == "ok")
    );
    let own = rows
        .iter()
        .find(|row| row.tool == "code_execute")
        .expect("the run's row");
    assert_eq!(own.code, "ok");
    let logged: Value = serde_json::from_str(&own.arguments).expect("json");
    assert_eq!(logged["run"], run);
    assert_eq!(logged["calls"], 2);
    assert!(
        logged["code"]
            .as_str()
            .is_some_and(|code| code.contains("list_dir"))
    );
}

/// Stage 1: a program reaches read tools only; a write tool ends in `code_mode_read_only` before
/// anyone is asked, even where the policy would ask, and nothing is written. A class the policy
/// denies stays `policy_denied`, and no program starts another.
#[tokio::test]
async fn a_program_may_only_read() {
    let built = switched_on().await;
    Policy {
        write: Rule::Ask,
        ..Policy::default()
    }
    .store(&built.db)
    .await
    .expect("policy");
    let client = built.client().await;
    let code = "const codes = [];\n\
                for (const [tool, args] of input) {\n\
                  try { await rc.call(tool, args); codes.push('ok'); }\n\
                  catch (e) { codes.push(e.code); }\n\
                }\n\
                return codes;";
    let calls = json!([
        ["ops_mkdir", { "path": "made" }],
        ["ops_delete", { "sources": ["a.txt"] }],
        ["code_execute", { "code": "return 1;" }],
        ["get_panel_state", {}],
    ]);
    let answer = call(&client, "code_execute", program(code, calls)).await;
    assert_eq!(
        answer["result"],
        json!([
            "code_mode_read_only",
            "code_mode_read_only",
            "code_mode_nested",
            "ok"
        ]),
        "{answer}"
    );
    assert!(!built.root.path().join("made").exists());
    assert!(built.root.path().join("a.txt").exists());

    Policy {
        write: Rule::Deny,
        ..Policy::default()
    }
    .store(&built.db)
    .await
    .expect("policy");
    let denied = call(
        &client,
        "code_execute",
        program(code, json!([["ops_mkdir", { "path": "made" }]])),
    )
    .await;
    assert_eq!(denied["result"], json!(["policy_denied"]), "{denied}");
}

/// An uncaught refusal ends the run with `code_error`, the refusal's text and the line.
#[tokio::test]
async fn an_uncaught_refusal_ends_the_run_with_its_line() {
    let built = switched_on().await;
    let client = built.client().await;
    let answer = call(
        &client,
        "code_execute",
        program(
            "const a = 1;\nawait rc.call('ops_mkdir', { path: 'x' });",
            Value::Null,
        ),
    )
    .await;
    assert_eq!(answer["code"], "code_error", "{answer}");
    assert_eq!(answer["line"], 2, "{answer}");
    assert!(
        answer["error"]
            .as_str()
            .is_some_and(|text| text.contains("read tools"))
    );
    let syntax = call(&client, "code_execute", program("return (1;", Value::Null)).await;
    assert_eq!(syntax["code"], "code_error");
    assert_eq!(syntax["line"], 1, "{syntax}");
}

#[tokio::test]
async fn more_than_500_calls_end_the_run() {
    let built = switched_on().await;
    let client = built.client().await;
    let answer = call(
        &client,
        "code_execute",
        program(
            "await Promise.all(Array.from({ length: 501 }, () => rc.call('app_about')));\nreturn 1;",
            Value::Null,
        ),
    )
    .await;
    assert_eq!(answer["code"], "code_limit_calls", "{answer}");
    assert_eq!(answer["calls"], 500);
    assert!(answer.get("result").is_none());
}

#[tokio::test]
async fn an_endless_program_ends_after_ten_seconds() {
    let built = switched_on().await;
    let client = built.client().await;
    let started = std::time::Instant::now();
    let answer = call(
        &client,
        "code_execute",
        program("while (true) {}", Value::Null),
    )
    .await;
    assert_eq!(answer["code"], "code_limit_time", "{answer}");
    assert!(started.elapsed() < Duration::from_secs(15));
    // The server goes on.
    let after = call(
        &client,
        "code_execute",
        program("return 'alive';", Value::Null),
    )
    .await;
    assert_eq!(after["result"], "alive");
}

#[tokio::test]
async fn memory_and_result_limits_end_the_run() {
    let built = switched_on().await;
    let client = built.client().await;
    let hog = call(
        &client,
        "code_execute",
        program(
            "const a = []; for (;;) a.push('x'.repeat(1 << 20) + a.length);",
            Value::Null,
        ),
    )
    .await;
    assert_eq!(hog["code"], "code_limit_memory", "{hog}");
    let large = call(
        &client,
        "code_execute",
        program("return 'x'.repeat(2 * 1024 * 1024);", Value::Null),
    )
    .await;
    assert_eq!(large["code"], "code_limit_result", "{large}");
    let long = "x".repeat(64 * 1024 + 1);
    let refused = call(&client, "code_execute", program(&long, Value::Null)).await;
    assert_eq!(refused["code"], "invalid_params", "{refused}");
}

/// A client's cancel ends the run at once; its row says `cancelled`.
#[tokio::test]
async fn a_cancel_ends_the_run() {
    let built = switched_on().await;
    let client = built.client().await;
    let request = ClientRequest::CallToolRequest(CallToolRequest::new(
        CallToolRequestParams::new("code_execute").with_arguments(
            program("while (true) {}", Value::Null)
                .as_object()
                .cloned()
                .expect("object"),
        ),
    ));
    let started = std::time::Instant::now();
    let handle = client
        .send_cancellable_request(request, PeerRequestOptions::no_options())
        .await
        .expect("sent");
    tokio::time::sleep(Duration::from_millis(300)).await;
    handle.cancel(None).await.expect("cancelled");
    let row = loop {
        let rows = built.db.mcp_audit_log(None, 10).await.expect("log");
        if let Some(row) = rows.into_iter().find(|row| row.tool == "code_execute") {
            break row;
        }
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the run went on"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(row.code, "cancelled");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn code_api_lists_the_read_tools_and_no_other() {
    let built = switched_on().await;
    let client = built.client().await;
    let answer = call(&client, "code_api", json!({})).await;
    let lines: Vec<&str> = answer["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let named = |tool: &str| {
        lines
            .iter()
            .any(|line| line.starts_with(&format!("{tool}(")))
    };
    assert!(named("list_dir") && named("files_checksum") && named("code_api"));
    assert!(!named("ops_delete") && !named("ops_mkdir") && !named("code_execute"));
    let checksum = lines
        .iter()
        .find(|line| line.starts_with("files_checksum("))
        .expect("files_checksum");
    assert!(checksum.contains("paths: string[]"), "{checksum}");
    assert!(checksum.contains("algorithm: \"crc32\"|"), "{checksum}");
    let text = answer.to_string();
    // The size an agent pays for the whole list, in the verification note (RC-120-10).
    println!("code_api: {} lines, {} bytes", lines.len(), text.len());
    assert!(text.len() < 40 * 1024, "{} bytes", text.len());
}
