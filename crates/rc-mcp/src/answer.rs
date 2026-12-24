//! How tools answer: JSON text on success, an `is_error` result with a stable code on failure.

use rc_engine::EngineError;
use rmcp::model::{CallToolResult, ContentBlock};
use serde::Serialize;

/// What a tool method returns.
pub(crate) type ToolResult = Result<CallToolResult, rmcp::ErrorData>;

/// A success payload as compact JSON text: an agent reads it, and indentation only made a long
/// answer longer (RC-110-61).
pub(crate) fn json_result(value: &impl Serialize) -> ToolResult {
    let text = serde_json::to_string(value).map_err(|error| {
        rmcp::ErrorData::internal_error(format!("failed to serialize tool result: {error}"), None)
    })?;
    Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
}

/// A failure the model can read and act on: `{"error": ..., "code": ...}`. The code is the
/// stable one, the same i18n key the GUI shows the message under.
pub(crate) fn error_result(code: &str, message: &str) -> CallToolResult {
    coded(&serde_json::json!({ "error": message, "code": code }))
}

fn coded(body: &serde_json::Value) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(body.to_string())])
}

/// An engine result as a tool answer.
pub(crate) fn respond<T: Serialize>(result: Result<T, EngineError>) -> ToolResult {
    match result {
        Ok(value) => json_result(&value),
        Err(error) => Ok(refused(&error)),
    }
}

/// `error` as a tool's answer: the stable code, and a plugin's own words for it behind the
/// message, marked as the plugin's. Where the virus scanner could not be asked, `reason` says why.
pub(crate) fn refused(error: &EngineError) -> CallToolResult {
    let mut message = error.to_string();
    if let Some(said) = error.plugin_words() {
        let marked = format!("the plugin {:?} says: {:?}", said.plugin, said.text);
        // A tree's message has them already.
        if !message.contains(&marked) {
            message = format!("{message}; {marked}");
        }
    }
    match error.scan_reason() {
        Some(reason) => coded(
            &serde_json::json!({ "error": message, "code": error.code(), "reason": reason.code() }),
        ),
        None => error_result(error.code(), &message),
    }
}

#[cfg(test)]
#[path = "answer_tests.rs"]
mod tests;
