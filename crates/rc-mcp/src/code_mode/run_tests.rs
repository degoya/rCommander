use rmcp::model::{CallToolResponse, CallToolResult, ContentBlock};
use serde_json::{Value, json};

use super::reply_of;
use crate::answer::error_result;

fn reply(answer: Result<CallToolResponse, rmcp::ErrorData>) -> Value {
    serde_json::from_str(&reply_of(&answer)).expect("json")
}

#[test]
fn a_success_is_the_answer_s_json() {
    let answer = CallToolResult::success(vec![ContentBlock::text(r#"{"a":[1,2]}"#)]);
    assert_eq!(reply(Ok(answer.into())), json!({ "ok": { "a": [1, 2] } }));
    let text = CallToolResult::success(vec![ContentBlock::text("plain")]);
    assert_eq!(reply(Ok(text.into())), json!({ "ok": "plain" }));
}

#[test]
fn a_refusal_carries_its_code_and_message() {
    let refused = error_result("sensitive_path", "a key is not read");
    assert_eq!(
        reply(Ok(refused.into())),
        json!({ "error": { "code": "sensitive_path", "message": "a key is not read" } })
    );
    let rpc = rmcp::ErrorData::invalid_params("no such tool", None);
    assert_eq!(
        reply(Err(rpc)),
        json!({ "error": { "code": "rpc_-32602", "message": "no such tool" } })
    );
}
