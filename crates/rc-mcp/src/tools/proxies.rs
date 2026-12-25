//! The proxies SSH connections go through (RC-130-76): thin wrappers over the `proxies.*`
//! commands. `connections_list` lists them with the tree, and a connection takes one by its
//! `proxy_id`.
//!
//! No tool here takes or answers a password (`secret_not_accepted`, `secret_args.rs`), and the
//! engine refuses over MCP what would lead stored connections another way (`gui_only`): the kind,
//! address or user of a stored proxy, and its password. A proxy at an address no entry has yet
//! asks a person first, as a connection's new host does ([`new_proxy`]): what goes to a server
//! passes through it.

use rc_db::Db;
use rc_engine::{
    Command, Outcome, Proxy, ProxyDraft, ProxyFields, ProxyId, ProxyKind, ProxyPatch,
    SaveProxyRequest,
};
use rmcp::{handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{RcMcpServer, answer::ToolResult};

/// The protocol a proxy speaks, as tools name it.
#[derive(Debug, Clone, Copy, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProxyKindArg {
    Socks5,
    Http,
}

impl From<ProxyKindArg> for ProxyKind {
    fn from(kind: ProxyKindArg) -> Self {
        match kind {
            ProxyKindArg::Socks5 => Self::Socks5,
            ProxyKindArg::Http => Self::Http,
        }
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = crate::confirm::argument)]
pub(crate) struct ProxySaveParams {
    /// The proxy to rename, from connections_list; omitted, a new one is added.
    #[serde(default)]
    pub id: Option<i64>,
    /// Needed for a new proxy; unique, ignoring case.
    #[serde(default)]
    pub name: Option<String>,
    /// socks5 (a new proxy's default) or http (CONNECT). A stored proxy's kind, host, port and
    /// username are changed only in rCommander's window (gui_only).
    #[serde(default)]
    pub kind: Option<ProxyKindArg>,
    /// Host name or IP address of a new proxy.
    #[serde(default)]
    pub host: Option<String>,
    /// 1 to 65535; a new proxy's default is 1080 for socks5 and 8080 for http.
    #[serde(default)]
    pub port: Option<i64>,
    /// A new proxy's user; the person enters its password. Omitted, it logs in to none.
    #[serde(default)]
    pub username: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = crate::confirm::argument)]
pub(crate) struct ProxyDeleteParams {
    /// The proxy's id.
    pub id: i64,
}

/// The answer: the proxy itself, or what a delete removed.
#[derive(Serialize)]
#[serde(untagged)]
enum Shown {
    Proxy(Proxy),
    Other(Box<Outcome>),
}

fn shown(outcome: Outcome) -> Shown {
    match outcome {
        Outcome::Proxy { proxy } => Shown::Proxy(proxy),
        other => Shown::Other(Box::new(other)),
    }
}

impl ProxySaveParams {
    fn request(self) -> SaveProxyRequest {
        let kind = self.kind.map(Into::into);
        let fields = match self.id {
            Some(id) => ProxyFields::Update {
                id: ProxyId(id),
                patch: ProxyPatch {
                    name: self.name,
                    kind,
                    host: self.host,
                    port: self.port,
                    username: self.username,
                },
            },
            None => ProxyFields::Create {
                proxy: ProxyDraft {
                    name: self.name.unwrap_or_default(),
                    kind: kind.unwrap_or_default(),
                    host: self.host.unwrap_or_default(),
                    port: self.port,
                    username: self.username,
                },
            },
        };
        SaveProxyRequest {
            fields,
            password: None,
        }
    }
}

/// The address a call of `proxies_save` would add, as the question names it, when no stored
/// proxy has it yet; `None` for a known one, for a change of a stored proxy and for a call the
/// tool refuses itself. A database that cannot be read counts as a new address.
pub(super) async fn new_proxy(db: &Db, arguments: Option<&Map<String, Value>>) -> Option<String> {
    let arguments = arguments?;
    if arguments.get("id").is_some_and(|id| !id.is_null()) {
        return None;
    }
    let host = arguments.get("host")?.as_str()?.trim();
    if host.is_empty() {
        return None;
    }
    let kind: Option<ProxyKindArg> =
        serde_json::from_value(arguments.get("kind").cloned().unwrap_or_default()).ok()?;
    let kind = kind.map_or_else(ProxyKind::default, Into::into);
    let port = match arguments.get("port").filter(|port| !port.is_null()) {
        Some(port) => u16::try_from(port.as_i64()?)
            .ok()
            .filter(|port| *port != 0)?,
        None => kind.default_port(),
    };
    let known = db.has_proxy_at(host, port).await.unwrap_or(false);
    let at = crate::remote_ask::address(host, port);
    (!known).then(|| format!("proxy {at}"))
}

#[tool_router(router = proxies_router, vis = "pub(crate)")]
impl RcMcpServer {
    #[tool(
        description = "Add or rename a proxy that SSH connections go through (proxy_id of a connection): SOCKS5 or HTTP CONNECT. Without id it adds one (name and host needed); an address no stored proxy has yet asks the person first. With id it renames that one: the kind, host, port and username of a stored proxy are changed only in the window (gui_only), as every connection on it would go another way. Takes no password (secret_not_accepted): the person enters it in rCommander; it travels to the proxy unencrypted. Answers the proxy: id, name, kind, host, port, username, has_password and connections (how many use it). Errors: proxy_not_found, name_empty, name_taken, host_empty, host_invalid, port_invalid, control_character, text_too_long, proxy_login_invalid (a user name this kind cannot send), gui_only."
    )]
    pub(crate) async fn proxies_save(
        &self,
        Parameters(params): Parameters<ProxySaveParams>,
    ) -> ToolResult {
        self.dispatch_as(Command::SaveProxy(params.request()), shown)
            .await
    }

    #[tool(
        description = "Delete a proxy with its stored password. One that a connection uses stays (proxy_in_use, which names the connections): no connection goes out directly because its proxy is gone. Destructive: the first call answers with a question and a confirmation code; ask the person, and only if they agree call again with confirmation set to the code. Errors: proxy_not_found, proxy_in_use."
    )]
    pub(crate) async fn proxies_delete(
        &self,
        Parameters(params): Parameters<ProxyDeleteParams>,
    ) -> ToolResult {
        self.dispatch_mcp(Command::DeleteProxy {
            id: ProxyId(params.id),
        })
        .await
    }
}

#[cfg(test)]
#[path = "proxies_tests.rs"]
mod tests;
