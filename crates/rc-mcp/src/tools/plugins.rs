//! The `plugins` tool group: reading the installed plugins (RC-100-09, `docs/plugins.md` "MCP").
//!
//! There is deliberately no tool that installs, previews, switches on or off, rolls back, resumes
//! or removes a plugin: those `plugins.*` commands are `CommandClass::GuiOnly`, omitted in
//! `coverage.rs` and refused by `Engine::dispatch_mcp` - they decide which foreign code runs.
//! The plugins' settings (`plugins.*`, `plugin.*`) are protected from `settings_set` as well.

use rc_engine::{Command, Outcome, PluginsOutcome};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::Deserialize;

use crate::{
    RcMcpServer,
    answer::{ToolResult, error_result, json_result},
};

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ListParams {
    /// Only the plugin with this id (a UUIDv7), with the summary of its calls and the latest of
    /// them.
    #[serde(default)]
    pub id: Option<String>,
}

#[tool_router(router = plugins_router, vis = "pub(crate)")]
impl RcMcpServer {
    #[tool(
        description = "List the installed rCommander plugins: id, name, kind (viewer, secrets, inventory, compare, packer, content, filesystem, connection), the version that runs, every installed version with its state (active, previous, staged, pending, refused and why), enabled, suspended (after repeated failures), bundled, signed, refused (no version verifies: the newest one's code), permissions (claimed extensions, claimed file names, outputs, capabilities), packer (only for a packer plugin: the archive format it reads and its declared features pack, modify, delete), filesystem (for a file-system plugin: the scheme of its locations, <scheme>:///<path>, for list_dir, files_stat, files_read_text and the ops tools; for a connection plugin see plugin_connections_list; and its declared features write, append, rename, rename_folders, mkdir, delete, set_mtime, set_attributes, free_space, whole_writes), signing key id and fingerprint, and the plugin's own settings. With id: that plugin, the summary of its retained calls (calls, failures, last_failure code, mean_duration_ms) and its latest calls (export, outcome, failure code, duration), at most calls_shown of them (the setting plugins.recent_calls_shown; 0 lists none). plugins_enabled and development_mode are the master switch and whether unsigned packages are accepted. Installing, enabling, rolling back, resuming and removing are the person's in the window. Errors: plugins_unavailable, plugin_not_found."
    )]
    pub(crate) async fn plugins_list(
        &self,
        Parameters(params): Parameters<ListParams>,
    ) -> ToolResult {
        match self
            .context
            .engine
            .dispatch_mcp(Command::ListPlugins { id: params.id })
            .await
        {
            Ok(Outcome::Plugins(outcome)) => match *outcome {
                PluginsOutcome::List {
                    plugins,
                    executions,
                    summary,
                    calls_shown,
                    plugins_enabled,
                    development_mode,
                } => json_result(&serde_json::json!({
                    "plugins": plugins,
                    "executions": executions,
                    "summary": summary,
                    "calls_shown": calls_shown,
                    "plugins_enabled": plugins_enabled,
                    "development_mode": development_mode,
                })),
                other => unexpected(&format!("{other:?}")),
            },
            Ok(other) => unexpected(&format!("{other:?}")),
            Err(error) => Ok(error_result(error.code(), &error.to_string())),
        }
    }
}

/// An outcome this tool does not expect (cannot happen while the engine keeps its contract), as
/// an internal error rather than a guess.
fn unexpected(outcome: &str) -> ToolResult {
    tracing::warn!(outcome, "plugins.list answered something unexpected");
    Err(rmcp::ErrorData::internal_error(
        "the command answered something this tool does not expect",
        None,
    ))
}

#[cfg(test)]
#[path = "plugins_tests.rs"]
mod tests;
