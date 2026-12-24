//! The connections of connection plugins (RC-130-09): which there are and whether each can be
//! opened. Setting one up, its address, its approval and its secrets are the person's
//! (`plugin_connections.save`, `plugin_connections.place`, `plugin_connections.delete`:
//! `CommandClass::GuiOnly`, omitted in `coverage.rs`). The engine leaves what was entered out of an
//! answer for MCP.

use rc_engine::Command;
use rmcp::{tool, tool_router};

use crate::{RcMcpServer, answer::ToolResult};

#[tool_router(router = plugin_connections_router, vis = "pub(crate)")]
impl RcMcpServer {
    #[tool(
        description = "List the connections of connection plugins (S3-compatible storage and others): each connection's id, folder, name, plugin, plugin_name, location (<scheme>://<id>/, for panel_open, list_dir, files_stat, files_read_text and the ops tools), ready, and the reason when it cannot be opened (plugin_missing, plugin_disabled, plugin_key_changed, plugin_not_approved, plugin_secret_missing); and the installed connection plugins (id, name, version, scheme). Never an address, a field of the form or a secret. A connection is set up, approved and removed only by the person in rCommander."
    )]
    pub(crate) async fn plugin_connections_list(&self) -> ToolResult {
        self.dispatch_mcp(Command::ListPluginConnections {}).await
    }
}

#[cfg(test)]
#[path = "plugin_connections_tests.rs"]
mod tests;
