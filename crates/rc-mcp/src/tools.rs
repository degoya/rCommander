//! The tools, one module per tool group; each is a thin wrapper over engine commands.

mod agent;
mod app;
mod archive_ops;
mod archive_update;
mod archives;
mod button_bars;
mod certificates;
mod checksum;
mod classify;
mod code;
mod column_sets;
mod compare;
pub(crate) mod connections;
mod connections_args;
mod connections_page;
mod connections_save;
mod credentials;
mod database;
mod diagnostics;
mod drives;
mod duplicates;
mod favourites;
mod file_list;
mod files_read;
mod files_search;
mod flat;
mod forwards;
mod git_status;
mod hostkeys;
mod hotlist;
mod import_hosts;
mod inventory;
mod listed_fields;
mod login_scripts;
mod multi_rename;
mod ops;
mod pack_format;
pub(crate) mod paging;
mod panel_filter;
mod panel_lists;
mod panels;
mod plugin_connections;
mod plugin_field;
mod plugins;
mod properties;
mod proxies;
mod queue;
mod rdm_import;
mod remote;
mod remote_edit;
mod saved_searches;
mod scan;
mod secret_args;
mod secret_sources;
mod sessions;
mod settings;
mod ssh_exec;
mod ssh_import;
mod tabs;
mod tc_import;
mod terminal;
mod theme;
mod update;
mod user_commands;
mod vault;
mod workspaces;
mod wsl;

use std::future::Future;

use rc_engine::{Command, Outcome};
use serde::Serialize;
use tokio_util::sync::CancellationToken;

use crate::{
    RcMcpServer,
    answer::{ToolResult, respond},
};

tokio::task_local! {
    /// The running tool call's cancellation: the client's `notifications/cancelled` for it.
    static CALL_CANCEL: CancellationToken;
}

/// Runs `call`, one tool call, with `cancel` as the token its engine commands stop on
/// ([`call_cancel`]).
pub(crate) async fn with_call_cancel<F: Future>(cancel: CancellationToken, call: F) -> F::Output {
    CALL_CANCEL.scope(cancel, call).await
}

/// The running tool call's cancellation; outside one a token nobody cancels.
pub(crate) fn call_cancel() -> CancellationToken {
    CALL_CANCEL
        .try_with(CancellationToken::clone)
        .unwrap_or_default()
}

impl RcMcpServer {
    /// `command` dispatched as MCP, its outcome or error as the tool's answer (RC-080-27). A
    /// client that cancels the call stops the command (compare, synchronize: RC-080-50).
    pub(crate) async fn dispatch_mcp(&self, command: Command) -> ToolResult {
        self.dispatch_as(command, std::convert::identity).await
    }

    /// [`Self::dispatch_mcp`] with the outcome mapped by `view` before it is answered.
    pub(crate) async fn dispatch_as<T: Serialize>(
        &self,
        command: Command,
        view: impl FnOnce(Outcome) -> T,
    ) -> ToolResult {
        let engine = &self.context.engine;
        respond(
            engine
                .dispatch_mcp_cancellable(command, call_cancel())
                .await
                .map(view),
        )
    }
}

#[cfg(test)]
pub(crate) use classify::class_of;
pub(crate) use classify::effective_class;
pub(crate) use connections_save::{HOST_TOOLS, new_host};
pub(crate) use import_hosts::{IMPORT_TOOLS, imported_hosts};
pub(crate) use pack_format::refuse_pack_format;
pub(crate) use saved_searches::expand_saved;
