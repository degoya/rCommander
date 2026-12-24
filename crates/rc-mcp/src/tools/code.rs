//! The `code` tool group (RC-120-10): Code Mode's two tools. `code_execute` runs a program that
//! calls the read tools itself (`crate::code_mode`), `code_api` lists what it can call. Both wrap
//! no engine command: they are the server's own (`coverage/server.rs`), and the gate holds them
//! to `mcp.code_mode` before anything else.

use rmcp::{
    RoleServer, handler::server::wrapper::Parameters, schemars, service::RequestContext, tool,
    tool_router,
};
use serde::Deserialize;
use serde_json::Value;

use crate::{
    RcMcpServer,
    answer::{ToolResult, json_result},
    gate_settings::GateSettings,
};

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExecuteParams {
    /// The program: the body of an async JavaScript function, at most 64 KiB. It calls tools with
    /// `await rc.call("<tool>", {<arguments>})` and ends with `return <value>`, a JSON value.
    pub code: String,
    /// Any JSON value; the program reads it as `input`.
    #[serde(default)]
    pub input: Option<Value>,
}

#[tool_router(router = code_router, vis = "pub(crate)")]
impl RcMcpServer {
    #[tool(
        description = "Code Mode: run one short JavaScript program that calls rCommander's read tools itself and answer only its result, instead of many calls whose answers all pass through you. The program is the body of an async function, for example `const a = await rc.call(\"list_dir\", {panel: \"left\"}); const b = await rc.call(\"list_dir\", {panel: \"right\"}); return a.entries.length + b.entries.length;`. rc.call(tool, args) answers the tool's JSON as a direct call does, or throws an Error with .code and .message; every call is held to the same rules as a direct one. Only read tools can be called (code_api lists them with their arguments); any other ends in code_mode_read_only. No import, require, fetch, timers, files, network or environment. Limits: 10 s, 500 calls (8 at once), 1 MiB result, 64 MiB memory, 64 KiB of code. Answers {result, calls, run}. Errors: code_mode_off, code_limit_time, code_limit_calls, code_limit_result, code_limit_memory, code_error (with line), cancelled."
    )]
    pub(crate) async fn code_execute(
        &self,
        Parameters(params): Parameters<ExecuteParams>,
        context: RequestContext<RoleServer>,
    ) -> ToolResult {
        crate::code_mode::run::execute(self, params.code, params.input, context).await
    }

    #[tool(
        description = "Code Mode: how a code_execute program calls a tool, and every read tool it can call as one compact line - name({argument: type, optional?: type}) - first sentence of its description. Written from the tools' own schemas when called. Errors: code_mode_off."
    )]
    pub(crate) async fn code_api(&self) -> ToolResult {
        let settings = GateSettings::load(&self.context.db).await.ok();
        json_result(&crate::code_mode::api::describe(
            &crate::switched::listed(self.served_tools(), settings.as_ref()),
            &self.context.classes,
        ))
    }
}

#[cfg(test)]
#[path = "code_tests.rs"]
mod tests;
