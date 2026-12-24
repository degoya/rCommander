//! rCommander's MCP server: every tool is a thin wrapper over an `rc-engine` command, so an
//! agent drives the same panels the keyboard does.
//!
//! Two transports: Streamable HTTP on `127.0.0.1` inside the running app ([`serve_http`],
//! bearer token, `Host`/`Origin` checks against DNS rebinding, an instance file for the stdio
//! side) and stdio as `rcommander mcp` ([`run_stdio`]: forwards to the running app, or starts
//! the engine headless).
//!
//! Every call passes one gate and one mask (`server.rs`): the tool's command class is held
//! against the per-class policy (`mcp.policy`: allowed, ask, deny), `ask` - always for
//! destructive and exec tools - waits for the person's answer in the window (`ask.rs`; headless,
//! a single-use confirmation code where the person allowed that, `confirm.rs`), and every answer
//! has its credentials masked (`mask.rs`). Before the gate, arguments the tool's schema does not
//! take are refused (`arguments.rs`) and a path argument that reaches a share on another machine
//! is refused (`unc.rs`). `coverage.rs` says which tool covers
//! each engine command (the rows in `coverage/<group>.rs`, one file per registry group), and `tests/mcp/mcp_coverage.rs` fails when a command has no entry.
//! `tool_list.rs` gives each tool its class and the MCP hints of it, and leaves the tools the
//! policy denies out of `tools/list`; `tests/mcp/tool_contract.rs` holds every tool's name, class
//! and schema against the snapshot `tests/tools.json`.
//! `config.rs` reads the switch and the port; switched off, neither transport serves.
//! `code_mode.rs` is Code Mode (RC-120-10): one JavaScript program whose tool calls each pass
//! the gate above, read tools only, off unless `mcp.code_mode` is on.

#![warn(unreachable_pub)]

mod about;
mod answer;
mod arguments;
mod ask;
mod audit;
mod code_mode;
mod codes;
pub mod config;
mod confirm;
pub mod coverage;
mod freeze;
mod gate_settings;
mod guard;
mod guard_write;
mod http;
pub mod instance;
mod mask;
mod named;
mod policy;
mod recover;
mod redact;
mod remote_ask;
mod root_ask;
mod roots;
mod server;
mod stdio;
mod switched;
#[cfg(test)]
mod test_support;
mod token;
mod tool_list;
mod tools;
mod unc;
mod workspace_shown;
mod written;

/// The argument check before the gate, for the fuzz target (`fuzz/`, RC-110-68); not an API.
#[doc(hidden)]
pub use arguments::check as check_arguments;
pub use codes::ALL_CODES;
pub use guard::sensitive_path;
pub use guard_write::{attach_guards, protected_target};
pub use http::{HttpHandle, McpHttpConfig, serve_http};
pub use policy::{POLICY_KEY, Policy, Rule};
/// The folder of database backups beside `rcommander.db`, where `db_backup` writes; the MCP read
/// guard of RC-020-07 keeps agents out of it. One name for both, from `rc-db`.
pub use rc_db::BACKUP_DIR;
pub use server::{McpContext, RcMcpServer};
pub use stdio::{proxy_io, run_stdio, serve_io};
pub use token::{McpToken, TOKEN_KEY};
pub use tool_list::tool_classes;
