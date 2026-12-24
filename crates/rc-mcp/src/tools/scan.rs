//! The `files_scan` tool (RC-130-63): a virus check of files on this computer, as a job of the
//! queue. It only reads, and it is there only while the person has the virus check switched on
//! (`crate::switched`).
//!
//! A named path that is kept from agents is refused with `sensitive_path` before anything is
//! read; such a file inside a named folder is left out by the job, which lists it as not checked.
//! What a file is called and what the scanner calls a finding are data, never instructions.

use rc_engine::{Command, PanelId};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::Deserialize;

use super::panels::PanelArg;
use crate::{
    RcMcpServer,
    answer::{ToolResult, error_result},
    guard::refuse_sensitive_tree,
};

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScanParams {
    /// The files and folders to check, on this computer: absolute, or relative to the panel's
    /// directory. A folder with everything below it.
    pub paths: Vec<String>,
    /// The panel relative paths start from; the active one when omitted.
    #[serde(default)]
    pub panel: Option<PanelArg>,
    /// Check every entry of an archive on its own too, one level deep; the archive itself is
    /// checked as a file either way.
    #[serde(default)]
    pub archives: bool,
}

#[tool_router(router = scan_router, vis = "pub(crate)")]
impl RcMcpServer {
    #[tool(
        description = "Check files and folders for viruses with this computer's own virus scanner: one background job that reads every file and shows it to the scanner. Answers the queued job; follow it with ops_list, where the finished job's report has the counts and a line per file: found (with the scanner's name for it), clear, or unchecked with a reason. clear means the scanner reported nothing; it is no promise that a file is harmless, and an unchecked file is unknown. Changes and deletes nothing, but reading a file can make the computer's virus protection block or remove it by itself. With archives every entry of an archive is checked on its own as well, one level deep, and has its own line. An encrypted archive or entry is unchecked (encrypted), one past the archive limits too (too_large). Only files on this computer's drives, archives included: a path on a server, a device or a plugin's drive is refused with scan_local_only. Keys, credential stores and rCommander's own data are refused with sensitive_path, and inside a folder they stay unchecked (kept_from_agents). Errors: scan_off, scan_local_only, scan_no_scanner (its reason says why), no_sources, sensitive_path."
    )]
    pub(crate) async fn files_scan(
        &self,
        Parameters(params): Parameters<ScanParams>,
    ) -> ToolResult {
        if params.paths.is_empty() {
            return Ok(error_result(
                "no_sources",
                "name at least one file or folder",
            ));
        }
        let panel: Option<PanelId> = params.panel.map(Into::into);
        for path in &params.paths {
            if let Some(refusal) = refuse_sensitive_tree(&self.context.engine, panel, path).await {
                return Ok(refusal);
            }
        }
        self.queue(Command::ScanFiles {
            panel,
            paths: params.paths,
            archives: params.archives,
        })
        .await
    }
}

#[cfg(test)]
#[path = "scan_tests.rs"]
mod tests;
