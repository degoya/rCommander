//! What a question names of a call that gives numbers (RC-130-31).
//!
//! "Run this on connection 3" or "delete hotlist entry 12" tells the person nothing: [`named`]
//! reads what the number stands for and the question shows it beside the arguments - the server
//! with its user, address and jump hosts, the entry's name, the program a button or a row of the
//! Start menu starts, a terminal's panel and shell - in the window (labels under
//! `mcp_confirm.shown.*`) and in the answer that carries a headless code alike. A delete names the
//! servers its entries lie on, and a panel's folder stands behind its server ([`place`]).
//! `workspaces_apply` writes its workspace out itself (`workspace_shown.rs`).
//!
//! No tool takes an argument of the names used here, so a call cannot bring its own.

use rc_engine::{
    ButtonAction, ButtonBarsOutcome, Command, CommandKind, CommandRef, ConnectionId, CredentialId,
    Engine, FolderId, LoginScriptId, McpPin, Outcome, PanelId, ProxyId, TermId,
    UserCommandsOutcome, VfsPath, mcp_readable as readable, with_mcp_pins,
};
use serde_json::{Map, Value};

use crate::{
    freeze::Frozen,
    remote_ask::{HOST_ARGUMENT, Remote, backend_server, servers_of, stored_server, together},
    server::McpContext,
};

/// The name of the entry a number stands for.
const ITEM: &str = "item_name";

/// The folder a hotlist entry opens.
const PLACE: &str = "item_place";

/// The login script a connection gets.
const SCRIPT: &str = "script_name";

/// What a button or a row of the Start menu runs.
const RUNS: &str = "runs";

/// The panel whose tab a terminal belongs to.
const TERMINAL_PANEL: &str = "terminal_panel";

/// The shell a terminal runs.
const TERMINAL_SHELL: &str = "terminal_shell";

/// How many own commands naming another one are written out.
const OWN_DEPTH: usize = 4;

/// The name of one thing, as the person reads it and as an agent is told it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Name {
    argument: &'static str,
    person: String,
    /// The same without an address an agent is not told ([`Remote::told`]).
    agent: String,
}

/// What a question names besides the call's arguments.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Named(Vec<Name>);

impl Named {
    fn add(&mut self, argument: &'static str, name: Option<String>) {
        if let Some(name) = name {
            self.0.push(Name {
                argument,
                agent: name.clone(),
                person: name,
            });
        }
    }

    fn add_server(&mut self, server: Option<Remote>) {
        if let Some(server) = server {
            self.0.push(Name {
                argument: HOST_ARGUMENT,
                agent: server.told().host,
                person: server.host,
            });
        }
    }

    /// As arguments a question shows: to the `person` in the window, or in an agent's answer.
    pub(crate) fn arguments(&self, person: bool) -> Map<String, Value> {
        self.0
            .iter()
            .map(|name| {
                let text = if person { &name.person } else { &name.agent };
                (name.argument.to_owned(), Value::from(text.clone()))
            })
            .collect()
    }
}

/// What the call `arguments` of `tool` names by a number, and the servers it deletes on, its
/// panels' folders as in `pins`; nothing for any other call, and nothing for a number that stands
/// for nothing, which the tool refuses itself.
pub(crate) async fn named(
    context: &McpContext,
    tool: &str,
    arguments: Option<&Map<String, Value>>,
    pins: &[McpPin],
) -> Named {
    let (engine, db) = (&context.engine, &context.db);
    let number = |name: &str| arguments?.get(name)?.as_i64();
    let mut named = Named::default();
    match tool {
        "ssh_exec" | "terminal_open" => {
            named.add_server(server(context, number("connection_id")).await);
        }
        // Not the terminal's title: the program in it sets that.
        "terminal_send_input" | "terminal_close" | "terminal_read_screen" => {
            let id = number("terminal").and_then(|id| u64::try_from(id).ok());
            if let Some(terminal) = id.and_then(|id| engine.terminal_info(TermId(id))) {
                let panel = match terminal.panel {
                    PanelId::Left => "left",
                    PanelId::Right => "right",
                };
                named.add(TERMINAL_PANEL, Some(panel.to_owned()));
                named.add(TERMINAL_SHELL, Some(terminal.shell));
                let connection = terminal.connection_id.map(|id| id.0);
                named.add_server(server(context, connection).await);
            }
        }
        "connections_delete" => named.add_server(server(context, number("id")).await),
        "login_scripts_assign" => {
            named.add_server(server(context, number("connection_id")).await);
            named.add(SCRIPT, script(context, number("script_id")).await);
        }
        // Their `remote_host` is the new address, where there is one (`remote_ask.rs`).
        "connections_save" | "connections_update" => {
            let stored = server(context, number("id")).await;
            named.add(ITEM, stored.map(|server| server.host));
            named.add(SCRIPT, script(context, number("login_script_id")).await);
        }
        "login_scripts_delete" | "login_scripts_update" => {
            named.add(ITEM, script(context, number("id")).await);
        }
        "ops_delete" | "archives_delete" => {
            let servers = with_mcp_pins(pins.to_vec(), deleted_on(context, tool, arguments)).await;
            named.add_server(together(servers));
        }
        "connections_folder_delete" => {
            named.add(ITEM, folder(context, number("id")).await);
        }
        "credentials_delete" => {
            if let Some(id) = number("id") {
                let found = db.credential(CredentialId(id)).await.ok();
                named.add(ITEM, found.map(|credential| credential.name));
            }
        }
        "proxies_delete" => {
            if let Some(id) = number("id") {
                let found = db.proxy(ProxyId(id)).await.ok();
                named.add(ITEM, found.map(|proxy| proxy.name));
            }
        }
        "hotlist_delete" => {
            if let Some(id) = number("id")
                && let Ok(item) = db.hotlist_item(id).await
            {
                named.add(ITEM, Some(item.name));
                let at = item
                    .location
                    .and_then(|json| serde_json::from_str::<VfsPath>(&json).ok());
                if let Some(at) = at {
                    named.add(PLACE, Some(place(context, &at, false).await));
                }
            }
        }
        "column_sets_delete" => {
            if let Some(id) = number("id") {
                let found = db.column_set(id).await.ok().flatten();
                named.add(ITEM, found.map(|set| set.name));
            }
        }
        "workspaces_delete" => {
            if let Some(id) = number("id") {
                let found = db.workspace(id).await.ok().flatten();
                named.add(ITEM, found.map(|workspace| workspace.name));
            }
        }
        "queue_delete_saved" | "queue_load" => {
            if let Some(id) = number("saved") {
                let found = db.saved_queue(id).await.ok().flatten();
                named.add(ITEM, found.map(|(saved, _)| saved.name));
            }
        }
        "start_menu_run" => {
            if let Some((title, action)) = start_item(engine, number("id")).await {
                named.add(ITEM, Some(title));
                named.add(RUNS, Some(runs(engine, action).await));
            }
        }
        "button_bars_run" => {
            if let Some((title, action)) = button(engine, number("bar"), number("button")).await {
                named.add(ITEM, Some(title));
                named.add(RUNS, Some(runs(engine, action).await));
            }
        }
        _ => {}
    }
    named
}

/// The stored connection `id`.
async fn server(context: &McpContext, id: Option<i64>) -> Option<Remote> {
    let id = id?;
    context.db.connection(ConnectionId(id)).await.ok()?;
    Some(Remote::of(stored_server(&context.db, id).await))
}

async fn script(context: &McpContext, id: Option<i64>) -> Option<String> {
    let script = context.db.login_script(LoginScriptId(id?)).await.ok()?;
    Some(script.name)
}

/// A folder of the connection tree with the folders it lies in: `Work / Servers`.
async fn folder(context: &McpContext, id: Option<i64>) -> Option<String> {
    let mut folder = context.db.connection_folder(FolderId(id?)).await.ok()?;
    let mut path = folder.name;
    for _ in 0..rc_engine::MAX_DEPTH {
        let Some(parent) = folder.parent_id else {
            break;
        };
        folder = context.db.connection_folder(parent).await.ok()?;
        path = format!("{} / {path}", folder.name);
    }
    Some(path)
}

/// The servers a call of `ops_delete` or `archives_delete` deletes on.
async fn deleted_on(
    context: &McpContext,
    tool: &str,
    arguments: Option<&Map<String, Value>>,
) -> Vec<Remote> {
    let (engine, db) = (&context.engine, &context.db);
    let panel = arguments
        .and_then(|arguments| arguments.get("panel"))
        .and_then(|panel| serde_json::from_value::<PanelId>(panel.clone()).ok())
        .unwrap_or_else(|| engine.active_panel());
    // An archive's entries are names in the panel's folder inside it.
    if tool == "archives_delete" {
        let archive = engine.mcp_folder(panel);
        let server = backend_server(engine, db, &archive.backend).await;
        return server.into_iter().collect();
    }
    let sources: Vec<&str> = arguments
        .and_then(|arguments| arguments.get("sources"))
        .and_then(Value::as_array)
        .map(|sources| sources.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    servers_of(engine, db, tool, panel, &sources).await
}

/// The title of row `id` of the Start menu and its command; `None` for a submenu or a line.
async fn start_item(engine: &Engine, id: Option<i64>) -> Option<(String, CommandRef)> {
    let id = id?;
    // Boxed, as below: the gate's future would otherwise hold the whole dispatch inline.
    let listed = Box::pin(engine.dispatch_mcp(Command::ListStartMenu {})).await;
    let Ok(Outcome::UserCommands(outcome)) = listed else {
        return None;
    };
    let UserCommandsOutcome::StartMenu { items } = *outcome else {
        return None;
    };
    let item = items.into_iter().find(|item| item.id == id)?;
    Some((item.title, item.action?))
}

/// The bar and the caption of button `button` of bar `bar`, and its command; `None` for a line
/// and for a sub-bar's button, which run nothing.
async fn button(
    engine: &Engine,
    bar: Option<i64>,
    button: Option<i64>,
) -> Option<(String, CommandRef)> {
    let at = usize::try_from(button?).ok()?;
    let read = Command::GetButtonBar { id: bar? };
    let Ok(Outcome::ButtonBars(outcome)) = Box::pin(engine.dispatch_mcp(read)).await else {
        return None;
    };
    let ButtonBarsOutcome::Bar { bar } = *outcome else {
        return None;
    };
    let button = bar.spec.items.get(at)?.button()?;
    let ButtonAction::Command(action) = &button.action else {
        return None;
    };
    let title = match button.tooltip.as_str() {
        "" => bar.name,
        tooltip => format!("{}: {tooltip}", bar.name),
    };
    Some((title, action.clone()))
}

/// What `action` runs: the program with its parameters and folder, the rows, or the own command
/// and what that one runs.
async fn runs(engine: &Engine, mut action: CommandRef) -> String {
    let mut text = written_out(&action);
    for _ in 0..OWN_DEPTH {
        if action.kind != CommandKind::Own {
            break;
        }
        let Some(own) = own_command(engine, &action.command).await else {
            break;
        };
        text = format!("{text}: {}", written_out(&own));
        action = own;
    }
    text
}

async fn own_command(engine: &Engine, name: &str) -> Option<CommandRef> {
    let listed = Box::pin(engine.dispatch_mcp(Command::ListUserCommands {})).await;
    let Ok(Outcome::UserCommands(outcome)) = listed else {
        return None;
    };
    let UserCommandsOutcome::Commands { commands } = *outcome else {
        return None;
    };
    commands
        .into_iter()
        .find(|command| command.name.eq_ignore_ascii_case(name))
        .map(|command| command.action)
}

fn written_out(action: &CommandRef) -> String {
    let mut text = action.command.clone();
    if !action.params.is_empty() {
        text = format!("{text} {}", action.params);
    }
    if !action.folder.is_empty() {
        text = format!("{text} [{}]", action.folder);
    }
    text
}

/// A folder as a question shows it: behind its server where it lies on one - `/var/www` alone
/// reads like a folder of this machine -, with the address an agent is not told only for the
/// `person`.
pub(crate) async fn place(context: &McpContext, at: &VfsPath, person: bool) -> String {
    let path = at.path.display();
    match backend_server(&context.engine, &context.db, &at.backend).await {
        Some(server) if person => format!("{}: {path}", server.host),
        Some(server) => format!("{}: {path}", server.told().host),
        None => path.to_string(),
    }
}

/// Puts the servers of the panels `frozen` shows before their folders ([`place`]).
pub(crate) async fn name_panels(context: &McpContext, frozen: &mut Frozen, person: bool) {
    // The first is the panel the question is about, the others are among its arguments.
    for (at, pin) in frozen.pins.iter().enumerate() {
        let text = place(context, &pin.path, person).await;
        if at == 0 {
            frozen.context.path = readable(&text);
            continue;
        }
        let argument = crate::freeze::panel_argument(pin.panel);
        if let Some(shown) = frozen.shown.get_mut(&argument) {
            *shown = Value::from(text);
        }
    }
}

#[cfg(test)]
#[path = "named_tests.rs"]
mod tests;
