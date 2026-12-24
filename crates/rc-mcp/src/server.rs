//! The MCP server: one [`RcMcpServer`] per session over a shared [`McpContext`].
//!
//! Every tool call passes one gate and one mask in [`RcMcpServer::call_tool`]: the tool's class
//! (from the command it wraps) is held against the policy, a confirmation code is asked for
//! where the policy says so, and the answer - refusals included - leaves through the credential
//! mask. In one place rather than in each tool, so no tool can forget either. What the gate
//! decided is one row of the audit log (`audit.rs`, RC-080-66). Before the gate the arguments
//! are held against the tool's schema (`arguments.rs`, RC-110-57): a call that would not parse
//! is refused with `invalid_params` and nobody is asked about it.

use std::{collections::HashMap, sync::Arc, time::Duration};

use rc_db::Db;
use rc_engine::{CommandClass, Engine};
use rmcp::{
    RoleServer, ServerHandler,
    handler::server::{router::tool::ToolRouter, tool::ToolCallContext},
    model::{
        CacheScope, CallToolRequestParams, CallToolResponse, Implementation, ListToolsResult,
        PaginatedRequestParams, ProtocolVersion, ServerCapabilities, ServerConfig, Tool,
    },
    service::RequestContext,
    tool_handler,
};

use crate::{
    answer::error_result,
    ask::Gate,
    audit::{Audit, Decision},
    confirm::{CODE_ARGUMENT, Confirmations},
    gate_settings::GateSettings,
    mask,
    policy::Rule,
    tools::{connections::refuse_secrets, paging::ListPages, with_call_cancel},
};

/// What the server tells an agent at the start, kept as text beside the code: every tool it
/// names stands in backticks, and `server_tests` holds those against [`RcMcpServer::tool_names`]
/// so a renamed or removed tool cannot linger here (RC-080-54).
const INSTRUCTIONS: &str = include_str!("instructions.md");

/// What every session of one server shares: the engine, the database, the open questions and
/// the class of each tool.
#[derive(Clone)]
pub struct McpContext {
    pub(crate) engine: Engine,
    pub(crate) db: Db,
    pub(crate) confirmations: Confirmations,
    pub(crate) classes: Arc<HashMap<String, CommandClass>>,
    /// How long a call waits for the person in the window.
    pub(crate) answer_within: Duration,
    /// The program's folder under every name it has: no call writes there (`guard_write.rs`).
    pub(crate) program_dirs: Vec<std::path::PathBuf>,
    /// The listings the list tools keep between their pages (RC-110-61).
    pub(crate) list_pages: Arc<ListPages>,
}

impl McpContext {
    /// The context of a server over `engine`, reading its settings from `db`. The engine gets
    /// `db` too when it has none yet (its trust store lives there); one it has stays. Its MCP
    /// dispatches run under the sensitive-path guard from here on: a command that reads files
    /// it finds by itself (a content search, a folder's checksums) never reads one of those.
    #[must_use]
    pub fn new(engine: Engine, db: Db) -> Self {
        let _ = engine.attach_db(db.clone());
        crate::guard_write::attach_guards(&engine, &db);
        Self {
            engine,
            db,
            confirmations: Confirmations::default(),
            classes: Arc::new(crate::tool_list::tool_classes()),
            answer_within: crate::ask::ANSWER_WITHIN,
            program_dirs: crate::guard_write::program_dirs(),
            list_pages: Arc::default(),
        }
    }

    /// The engine the tools act on.
    #[must_use]
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// Lets calls wait `within` for the person; short in the tests.
    #[cfg(test)]
    pub(crate) fn answer_within(&mut self, within: Duration) {
        self.answer_within = within;
    }

    /// Gives `tool` a class; for a test tool that wraps no command.
    #[cfg(test)]
    pub(crate) fn classify(&mut self, tool: &str, class: CommandClass) {
        Arc::make_mut(&mut self.classes).insert(tool.to_owned(), class);
    }
}

/// One MCP session's server.
#[derive(Clone)]
pub struct RcMcpServer {
    pub(crate) context: McpContext,
    tool_router: ToolRouter<Self>,
    /// The session key where the transport names none (stdio, an in-process pipe).
    instance: String,
}

impl RcMcpServer {
    /// A server over `context` with every tool.
    #[must_use]
    pub fn new(context: McpContext) -> Self {
        Self::with_router(context, Self::router())
    }

    pub(crate) fn with_router(context: McpContext, tool_router: ToolRouter<Self>) -> Self {
        Self {
            context,
            tool_router,
            instance: format!("instance:{}", crate::confirm::random_hex(8)),
        }
    }

    /// Every tool this server offers, each with the hints of its class (`tool_list.rs`).
    pub(crate) fn router() -> ToolRouter<Self> {
        crate::tool_list::annotate(Self::groups())
    }

    /// Every tool group's router, added up.
    fn groups() -> ToolRouter<Self> {
        Self::panels_router()
            + Self::connections_router()
            + Self::connections_save_router()
            + Self::credentials_router()
            + Self::database_router()
            + Self::diagnostics_router()
            + Self::ssh_import_router()
            + Self::tc_import_router()
            + Self::rdm_import_router()
            + Self::hostkeys_router()
            + Self::certificates_router()
            + Self::ops_router()
            + Self::settings_router()
            + Self::terminal_router()
            + Self::vault_router()
            + Self::secret_sources_router()
            + Self::inventory_router()
            + Self::wsl_router()
            + Self::agent_router()
            + Self::files_search_router()
            + Self::duplicates_router()
            + Self::files_read_router()
            + Self::compare_router()
            + Self::checksum_router()
            + Self::file_list_router()
            + Self::drives_router()
            + Self::multi_rename_router()
            + Self::login_scripts_router()
            + Self::sessions_router()
            + Self::remote_router()
            + Self::tabs_router()
            + Self::hotlist_router()
            + Self::panel_filter_router()
            + Self::flat_router()
            + Self::archives_router()
            + Self::archive_ops_router()
            + Self::archive_update_router()
            + Self::properties_router()
            + Self::plugin_connections_router()
            + Self::plugins_router()
            + Self::favourites_router()
            + Self::ssh_exec_router()
            + Self::queue_router()
            + Self::app_router()
            + Self::update_router()
            + Self::theme_router()
            + Self::workspaces_router()
            + Self::forwards_router()
            + Self::column_sets_router()
            + Self::user_commands_router()
            + Self::git_status_router()
            + Self::remote_edit_router()
            + Self::panel_lists_router()
            + Self::button_bars_router()
            + Self::code_router()
            + Self::scan_router()
    }

    /// Every tool, sorted by name, with its schema and hints, whatever the policy: what the
    /// contract snapshot holds (`tests/mcp/tool_contract.rs`, RC-110-60).
    #[must_use]
    pub fn tools() -> Vec<Tool> {
        Self::router().list_all()
    }

    /// The names of every tool, sorted: what the coverage test holds the table against.
    #[must_use]
    pub fn tool_names() -> Vec<String> {
        Self::tools()
            .into_iter()
            .map(|tool| tool.name.into_owned())
            .collect()
    }

    /// Every tool of this server's router, whatever the policy and the settings.
    pub(crate) fn served_tools(&self) -> Vec<Tool> {
        self.tool_router.list_all()
    }

    /// The session a question belongs to: the transport's MCP session id over HTTP (one key
    /// for every stateless HTTP request, which share the one token), this instance otherwise.
    pub(crate) fn session(&self, context: &RequestContext<RoleServer>) -> String {
        match context.extensions.get::<axum::http::request::Parts>() {
            Some(parts) => parts
                .headers
                .get("mcp-session-id")
                .and_then(|value| value.to_str().ok())
                .map_or_else(|| "http".to_owned(), |id| format!("http:{id}")),
            None => self.instance.clone(),
        }
    }

    /// Runs the tool of `call` once, on what its class was judged on, or not at all (RC-080-66).
    /// The client's cancel of the call reaches the engine command (RC-080-50).
    pub(crate) async fn run_tool(
        &self,
        call: crate::root_ask::Call,
    ) -> Result<CallToolResponse, rmcp::ErrorData> {
        let cancel = call.context.ct.clone();
        let context = ToolCallContext::new(self, call.request, call.context);
        let run = with_call_cancel(cancel, self.tool_router.call(context));
        match call.pins {
            None => rc_engine::with_mcp_judged(call.judged, run).await,
            Some(pins) => {
                rc_engine::with_mcp_judged(call.judged, rc_engine::with_mcp_pins(pins, run)).await
            }
        }
    }

    /// The policy and the confirmation, then the call itself; before the mask. A call the
    /// person allowed in the window runs with what the question showed: the arguments it froze
    /// and the panels it read pinned (`freeze.rs`, RC-080-34). What the gate decided goes into
    /// `audit`.
    async fn call_gated(
        &self,
        mut request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
        audit: &mut Audit,
    ) -> Result<CallToolResponse, rmcp::ErrorData> {
        let tool = request.name.to_string();
        // The call's arguments as they came stay with the audit, and the gate reads them there;
        // the tool gets them back below - copied only for a call that runs and is logged, as the
        // log is written after the answer (RC-120-28).
        audit.arguments = request.arguments.take();
        let mut frozen = None;
        let mut judged = rc_engine::McpJudged::default();
        if self.tool_router.has_route(&tool) {
            audit.decision = Decision::Refused;
            if let Some(refusal) = refuse_secrets(&tool, audit.arguments.as_ref()) {
                return Ok(refusal.into());
            }
            // Arguments the tool would not take, before anyone is asked about them: a typo in a
            // key is refused, never dropped (RC-110-57).
            if let Some(listed) = self.tool_router.get(&tool)
                && let Err(refusal) =
                    crate::arguments::check(&tool, &listed.input_schema, audit.arguments.as_ref())
            {
                return Ok(refusal.into());
            }
            // The one argument whose values depend on the installed plugins (RC-120-40).
            if let Some(refusal) = crate::tools::refuse_pack_format(
                &self.context.engine,
                &tool,
                audit.arguments.as_ref(),
            )
            .await
            {
                return Ok(refusal.into());
            }
            // A share on another machine, before anything opens it (RC-080-10).
            let arguments = audit.arguments.as_ref();
            if let Some(refusal) =
                crate::unc::refuse_network(&self.context.engine, &tool, arguments).await
            {
                return Ok(refusal.into());
            }
            let Some(&command_class) = self.context.classes.get(&tool) else {
                // Cannot happen while the coverage test passes; fails closed anyway.
                return Ok(error_result(
                    "tool_unclassified",
                    &format!("no command class is defined for the tool {tool}"),
                )
                .into());
            };
            // A call's arguments can make it more dangerous than its command (an overwrite):
            // the engine judges the typed command (RC-080-42).
            let (class, judged_on) = crate::tools::effective_class(
                &self.context.engine,
                &tool,
                audit.arguments.as_ref(),
                command_class,
            )
            .await;
            judged = judged_on;
            audit.class = Some(class);
            // The policy and what an answer needs, in one read (RC-080-54).
            let settings = match GateSettings::load(&self.context.db).await {
                Ok(settings) => settings,
                Err(error) => {
                    tracing::warn!(%error, "the MCP policy cannot be read");
                    return Ok(error_result(
                        "policy_unavailable",
                        "the MCP policy setting cannot be read",
                    )
                    .into());
                }
            };
            audit.enabled = Some(settings.audit_log);
            // Code Mode's tools and the virus check's exist only while switched on.
            if let Some(refusal) = crate::switched::refuse_off(&tool, &settings) {
                return Ok(refusal.into());
            }
            let mut rule = settings.policy.decide(class);
            // Inside a program: only read tools, never another program, nobody asked first.
            if rule != Rule::Deny
                && let Some(refusal) = crate::code_mode::refuse_inner(&tool, class)
            {
                return Ok(refusal.into());
            }
            // Outside the panels' folders a reading or writing tool asks, where the person
            // switched that on (`mcp.ask.outside_panels`, the audit's H2).
            if rule == Rule::Allowed
                && settings.ask_outside_panels
                && matches!(class, CommandClass::Read | CommandClass::Write)
                && crate::roots::outside_panels(
                    &self.context.engine,
                    &tool,
                    audit.arguments.as_ref(),
                )
                .await
            {
                rule = Rule::Ask;
            }
            // A new host, or a copy onto a server, asks where the policy would let it run
            // (RC-110-59); the question names the server. A call that runs unasked is held to the
            // panels that was judged on (RC-130-31).
            let (remote, held) = match rule {
                Rule::Deny => (None, None),
                Rule::Allowed | Rule::Ask => {
                    let arguments = audit.arguments.as_ref();
                    crate::about::judged(&self.context, &tool, arguments, &judged).await
                }
            };
            if remote.is_some() && rule == Rule::Allowed {
                rule = Rule::Ask;
            }
            match rule {
                Rule::Allowed => {
                    audit.decision = Decision::Allowed;
                    frozen = held;
                }
                Rule::Deny => {
                    audit.decision = Decision::Denied;
                    return Ok(error_result(
                        "policy_denied",
                        &format!(
                            "the {} tools are switched off in rCommander's MCP settings",
                            class.as_str()
                        ),
                    )
                    .into());
                }
                Rule::Ask => {
                    // The person in the window decides; headless, a code where allowed.
                    let session = self.session(&context);
                    let arguments = audit.arguments.as_ref();
                    let asked = crate::ask::ask(
                        &self.context,
                        &settings,
                        &session,
                        &tool,
                        class,
                        arguments,
                        remote.as_ref(),
                    );
                    audit.decision = Decision::Declined;
                    match asked.await? {
                        Gate::Answer(answer) => {
                            if answer.is_error != Some(true) {
                                // Headless: the question with its code.
                                audit.decision = Decision::Asked;
                            }
                            return Ok(answer.into());
                        }
                        Gate::Run(run) => {
                            audit.decision = Decision::Confirmed;
                            frozen = run;
                        }
                    }
                }
            }
        }
        let pins = match frozen {
            // The tool runs with the frozen arguments; the audit keeps the call's own.
            Some(frozen) => {
                request.arguments = Some(frozen.arguments);
                Some(frozen.pins)
            }
            // Not logged: the tool takes them as they are.
            None if audit.enabled == Some(false) => {
                request.arguments = audit.arguments.take();
                None
            }
            // Logged after the answer: the one copy the log needs.
            None => {
                request.arguments.clone_from(&audit.arguments);
                None
            }
        };
        // The code is the gate's: no tool reads it, and a parameter type that denies unknown
        // fields would refuse it (RC-110-57).
        if let Some(arguments) = request.arguments.as_mut() {
            arguments.remove(CODE_ARGUMENT);
        }
        let call = crate::root_ask::Call {
            request,
            context,
            pins,
            judged,
        };
        let answer = Box::pin(crate::root_ask::run(self, call, audit)).await;
        crate::arguments::as_invalid_params(answer)
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for RcMcpServer {
    /// One gate and one mask for every tool; replaces the macro's passthrough.
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, rmcp::ErrorData> {
        let engine = &self.context.engine;
        // An inner call of a program is logged under its run (RC-120-10).
        let session = crate::code_mode::logged_session(self.session(&context));
        let tool = request.name.to_string();
        let mut audit = Audit::default();
        let answer = self.call_gated(request, context, &mut audit).await;
        // One snapshot of the known secrets for the whole answer (RC-120-28).
        let scrubber = engine.secret_scrubber();
        let answer = mask::mask_response(answer, &|text: &str| scrubber.scrub(text));
        crate::audit::record(&self.context, &session, &tool, audit, &answer).await;
        answer
    }

    /// The tools the policy in force allows, read anew with each request (RC-110-60); an
    /// unreadable policy lists them all, and the gate refuses as it does with every call. What
    /// has a switch only while that is on (`switched.rs`), never with an unreadable one.
    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, rmcp::ErrorData> {
        let tools = self.tool_router.list_all();
        let tools = match GateSettings::load(&self.context.db).await {
            Ok(settings) => crate::switched::listed(
                crate::tool_list::listed(tools, &self.context.classes, &settings.policy),
                Some(&settings),
            ),
            Err(error) => {
                tracing::warn!(%error, "the MCP policy cannot be read");
                crate::switched::listed(tools, None)
            }
        };
        let mut listed = ListToolsResult::with_all_items(tools);
        if context
            .protocol_version()
            .is_some_and(|version| version >= ProtocolVersion::V_2026_07_28)
        {
            // The list follows the person's policy: nobody keeps it.
            listed = listed.with_ttl_ms(0).with_cache_scope(CacheScope::Private);
        }
        Ok(listed)
    }

    fn get_info(&self) -> ServerConfig {
        let mut info = ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_instructions(INSTRUCTIONS);
        let mut implementation = Implementation::default();
        implementation.name = "rcommander".to_owned();
        implementation.title = Some("rCommander".to_owned());
        implementation.version = env!("CARGO_PKG_VERSION").to_owned();
        info.server_info = implementation;
        info
    }
}

#[cfg(test)]
#[path = "server_tests.rs"]
mod tests;
