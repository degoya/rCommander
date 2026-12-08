use rc_db::MCP_AUDIT_ARGUMENTS_MAX_BYTES;
use rmcp::model::{CallToolResult, ContentBlock};
use serde_json::{Map, Value, json};

use super::{RunFacts, logged_run, run_of};
use crate::test_support::Fixture;

fn arguments(value: Value) -> Map<String, Value> {
    value.as_object().cloned().expect("object")
}

#[test]
fn a_run_is_read_from_code_execute_s_answer_only() {
    let answer = Ok(CallToolResult::success(vec![ContentBlock::text(
        r#"{"result":1,"calls":3,"run":"ab12cd34"}"#,
    )])
    .into());
    let facts = RunFacts {
        id: "ab12cd34".to_owned(),
        calls: 3,
    };
    assert_eq!(run_of("code_execute", &answer), Some(facts));
    assert_eq!(run_of("list_dir", &answer), None);
    let refused = Ok(crate::answer::error_result("policy_denied", "no").into());
    assert_eq!(run_of("code_execute", &refused), None);
}

/// A program at the size limit is cut; the run's id and count are kept, the row stays within
/// its bound.
#[tokio::test]
async fn a_long_program_is_cut_and_the_run_kept() {
    let built = Fixture::new().build().await;
    let run = RunFacts {
        id: "ab12cd34".to_owned(),
        calls: 7,
    };
    let code = "\"quoted\"\n".repeat(7000);
    let given = arguments(json!({ "code": code, "input": { "big": "y".repeat(5000) } }));
    let text = logged_run(&built.context, Some(&given), &run);
    assert!(
        text.len() <= MCP_AUDIT_ARGUMENTS_MAX_BYTES,
        "{}",
        text.len()
    );
    let row: Value = serde_json::from_str(&text).expect("the row is whole JSON");
    assert_eq!(row["run"], "ab12cd34");
    assert_eq!(row["calls"], 7);
    assert!(
        row["code"]
            .as_str()
            .is_some_and(|logged| logged.len() < code.len()),
        "the program is cut"
    );
    assert!(
        row["input"]
            .as_str()
            .is_some_and(|input| input.len() <= 256 + 3)
    );
    let short = logged_run(
        &built.context,
        Some(&arguments(json!({ "code": "return 1;" }))),
        &run,
    );
    assert_eq!(
        serde_json::from_str::<Value>(&short).expect("json"),
        json!({ "calls": 7, "code": "return 1;", "run": "ab12cd34" })
    );
}
