//! The codes the MCP server answers with itself, beside the engine's (`EngineError::code`)
//! that tool errors pass through.

/// Every code of the server's own refusals and errors: the HTTP guard's (`http.rs`), the gate's
/// (`server.rs`) and the tools' parameter checks. The GUI keys its messages on them like on
/// the engine's codes; `codes_tests.rs` fails when a source uses a code missing here.
pub const ALL_CODES: &[&str] = &[
    "unauthorized",
    "nonce_required",
    "host_rejected",
    "origin_rejected",
    "policy_denied",
    "policy_unavailable",
    "tool_unclassified",
    "invalid_params",
    "secret_not_accepted",
    "cancelled",
    "sensitive_path",
    "network_path",
    "protected_target",
    "denied_by_user",
    "timed_out",
    "headless_ask_denied",
    "too_many_questions",
    "workspace_changed",
    "target_changed",
    "answer_unmaskable",
    // Code Mode (RC-120-10): switched off, a call a program may not make, and how a run ends.
    "code_mode_off",
    "code_mode_read_only",
    "code_mode_nested",
    "code_limit_time",
    "code_limit_calls",
    "code_limit_result",
    "code_limit_memory",
    "code_error",
    // Engine codes a tool answers before the engine is asked: the virus check switched off
    // (`ScanError`), an archive test without archives
    // (`OpsError`), a property argument the tool cannot take, an archive no panel shows any more
    // (`EngineError`).
    "scan_off",
    "no_sources",
    "panel_changed",
    "property_invalid",
    // A packer plugin that only reads, asked to pack (RC-120-40).
    "packer_feature_missing",
    // A content plugin's field no enabled plugin has (RC-130-03, RC-130-04).
    "plugin_field_unknown",
];

#[cfg(test)]
#[path = "codes_tests.rs"]
mod tests;
