//! A new host and a copy onto a server ask a person (RC-110-59).
//!
//! The default policy lets reading and writing run unasked, so an agent could save an anonymous
//! FTP connection to any host and copy files there with `ops_copy`: data out of the machine with
//! nobody seeing it (the audit of 2026-11-25, Security #3). Where the write rule would let such
//! a call run, the gate asks instead ([`remote`]):
//! - a tool that saves a connection, for a host and port no stored connection has yet
//!   (`tools::HOST_TOOLS`, `tools::new_host`), and an import that would save such hosts
//!   (`tools::IMPORT_TOOLS`, `tools::imported_hosts`; RC-120-89);
//! - a tool that writes contents into a server's or a portable device's folder
//!   (`remote_ask/destinations.rs` has every writing tool with its places). The place is the one
//!   the command resolves: a location (`sftp://`, `ftp://`, `ftps://`, `device://`), or a path
//!   below a panel's folder while that panel shows a server. A path with a drive is this
//!   machine's, and so is a copy or move into `file:///<path>` (RC-120-51).
//!
//! A copy from a server to this machine and one between two local folders run as before, and so
//! does splitting, combining or merging a file into the server it lies on: nothing leaves this
//! machine. A copy or a synchronisation onto a server asks wherever its sources are. The
//! question names the server (`remote_host`) and, for a copy, how many entries go (`entries`,
//! counted in the call as it runs, its selection frozen, `freeze.rs`); "allow for this session"
//! is bound to that server, so a grant for one host is none for another. Nothing here connects:
//! a location is read from what the call writes and what the panels show, a server's address
//! from its stored connection.

use rc_db::Db;
use rc_engine::{BackendId, ConnectionId, Engine, McpArgument, PanelId, VfsPath};
use serde_json::{Map, Value};

use crate::server::McpContext;

mod destinations;

/// The argument the question shows the server under.
pub(crate) const HOST_ARGUMENT: &str = "remote_host";

/// The argument a question about files as root shows their server under.
pub(crate) const ROOT_ARGUMENT: &str = "root_files";

/// The argument the question shows the number of entries under.
pub(crate) const ENTRIES_ARGUMENT: &str = "entries";

/// The locations a call can name, as the engine reads them (`Engine::locate`).
const SCHEMES: [&str; 4] = ["sftp://", "ftp://", "ftps://", "device://"];

/// The server a call writes to or a new host it saves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Remote {
    /// As the question shows it: the location's connection and its address, or the device.
    pub(crate) host: String,
    /// The server the call writes to as root (RC-120-78, `root_ask.rs`).
    pub(crate) root: Option<String>,
}

impl Remote {
    /// The target "allow for this session" is bound to.
    pub(crate) fn grant(&self) -> String {
        format!("{HOST_ARGUMENT}={}", self.host)
    }
}

/// The argument whose entries a copy of `tool` sends.
fn names_argument(tool: &str) -> Option<&'static str> {
    match tool {
        "ops_copy" | "ops_move" | "archives_add" | "archives_pack" => Some("sources"),
        "archives_extract" => Some("archives"),
        _ => None,
    }
}

/// The text of the argument `name`.
fn text<'a>(arguments: Option<&'a Map<String, Value>>, name: &str) -> Option<&'a str> {
    arguments?.get(name)?.as_str()
}

/// The server a call of `tool` writes to, or the new host it saves; `None` for any other call.
pub(crate) async fn remote(
    context: &McpContext,
    tool: &str,
    arguments: Option<&Map<String, Value>>,
) -> Option<Remote> {
    if crate::tools::HOST_TOOLS.contains(&tool) {
        let host = crate::tools::new_host(&context.db, arguments).await?;
        return Some(Remote { host, root: None });
    }
    let engine = &context.engine;
    if crate::tools::IMPORT_TOOLS.contains(&tool) {
        let host = crate::tools::imported_hosts(engine, &context.db, tool, arguments).await?;
        return Some(Remote { host, root: None });
    }
    let places = destinations::places(tool);
    if places.is_empty() {
        return None;
    }
    let panel = arguments
        .and_then(|arguments| arguments.get("panel"))
        .and_then(|panel| serde_json::from_value::<PanelId>(panel.clone()).ok())
        .unwrap_or_else(|| engine.active_panel());
    for place in places {
        if place
            .when
            .is_some_and(|(name, value)| text(arguments, name) != Some(value))
        {
            continue;
        }
        let written = text(arguments, place.argument);
        // A `file://` location is this machine's whatever the panel shows - for a tool that
        // locates its target; any other reads the same text below the panel's folder
        // (`written.rs`, RC-120-51).
        if crate::written::locates(tool, place.argument)
            && written.is_some_and(|written| crate::written::url_place(written).is_some())
        {
            continue;
        }
        // The file the contents come from, as the command resolves it: a plain path.
        let source = place.from.and_then(|(name, side)| {
            text(arguments, name).map(|source| engine.resolve_target(Some(side.of(panel)), source))
        });
        // Without its own argument such a tool writes beside that file.
        if written.is_none() && source.is_some() {
            continue;
        }
        let against = place.side.of(panel);
        if let Some(host) = server_of(engine, &context.db, against, written, source.as_ref()).await
        {
            return Some(Remote { host, root: None });
        }
    }
    None
}

/// The server a destination `written` (none: the panel's folder) lies on, read against `panel`;
/// `None` also where its contents come from `source` on that very server.
async fn server_of(
    engine: &Engine,
    db: &Db,
    panel: PanelId,
    written: Option<&str>,
    source: Option<&VfsPath>,
) -> Option<String> {
    if let Some((scheme, name)) = written.and_then(scheme_of) {
        return Some(named_server(db, scheme, name).await);
    }
    // As the command resolves it: a drive letter leaves a server's folder for this machine.
    let at = match written {
        Some(written) => engine.resolve_target(Some(panel), written),
        None => engine.mcp_folder(panel),
    };
    if source.is_some_and(|source| same_server(&source.backend, &at.backend)) {
        return None;
    }
    backend_server(db, &at.backend).await
}

/// The backend a folder's files lie on: an archive's inside where its file lies.
fn outermost(mut backend: &BackendId) -> &BackendId {
    while let BackendId::Archive { outer, .. } = backend {
        backend = &outer.backend;
    }
    backend
}

/// Whether both lie on one server or device; this machine is none.
fn same_server(a: &BackendId, b: &BackendId) -> bool {
    match (outermost(a), outermost(b)) {
        (
            BackendId::Sftp {
                connection_id: a, ..
            },
            BackendId::Sftp {
                connection_id: b, ..
            },
        )
        | (BackendId::Ftp { connection_id: a }, BackendId::Ftp { connection_id: b }) => a == b,
        (BackendId::Device { device: a }, BackendId::Device { device: b }) => a == b,
        _ => false,
    }
}

/// The scheme of a written location and the name after it; `None` for a path.
fn scheme_of(written: &str) -> Option<(&'static str, &str)> {
    SCHEMES.into_iter().find_map(|scheme| {
        let head = written.get(..scheme.len())?;
        let rest = written.get(scheme.len()..)?;
        head.eq_ignore_ascii_case(scheme)
            .then(|| (scheme, rest.split_once('/').map_or(rest, |(name, _)| name)))
    })
}

/// The server a written location names: its scheme and name, with the address of the one
/// connection of that name and protocol where there is exactly one.
async fn named_server(db: &Db, scheme: &str, name: &str) -> String {
    let shown = format!("{scheme}{name}");
    if scheme == "device://" {
        return shown;
    }
    let sftp = scheme == "sftp://";
    let found: Vec<_> = db
        .connections_named(name)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|connection| connection.kind.is_ftp() != sftp)
        .collect();
    match found.as_slice() {
        [connection] => format!("{shown} ({})", address(&connection.host, connection.port)),
        _ => shown,
    }
}

/// The server a folder's backend lies on ([`outermost`]).
async fn backend_server(db: &Db, backend: &BackendId) -> Option<String> {
    match outermost(backend) {
        BackendId::Local => None,
        BackendId::Sftp { connection_id, .. } | BackendId::Ftp { connection_id } => {
            Some(stored_server(db, *connection_id).await)
        }
        BackendId::Device { device } => Some(format!("device://{device}")),
        // A file system this build does not name here is held to be another machine's.
        _ => Some("another file system".to_owned()),
    }
}

/// A stored connection as the question names it.
pub(crate) async fn stored_server(db: &Db, id: i64) -> String {
    match db.connection(ConnectionId(id)).await {
        Ok(connection) => {
            let scheme = if connection.kind.is_ftp() {
                "ftp://"
            } else {
                "sftp://"
            };
            format!(
                "{scheme}{} ({})",
                connection.name,
                address(&connection.host, connection.port)
            )
        }
        Err(_) => format!("connection {id}"),
    }
}

/// `host:port`, an IPv6 address in brackets.
pub(crate) fn address(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// What the question shows besides the call's arguments: the server and, for a copy, how many
/// entries go - counted in `run`, the arguments the call runs with. Masked and made readable as
/// every shown argument is (`ask::shown`).
pub(crate) fn shown(
    remote: Option<&Remote>,
    tool: &str,
    run: Option<&Map<String, Value>>,
    engine: &Engine,
) -> Vec<McpArgument> {
    let Some(remote) = remote else {
        return Vec::new();
    };
    let mut shown = Map::new();
    if let Some(root) = &remote.root {
        shown.insert(ROOT_ARGUMENT.to_owned(), Value::from(root.clone()));
    }
    if remote.root.as_ref() != Some(&remote.host) {
        shown.insert(HOST_ARGUMENT.to_owned(), Value::from(remote.host.clone()));
    }
    if let Some(count) = names_argument(tool)
        .and_then(|names| run?.get(names))
        .and_then(Value::as_array)
        .map(Vec::len)
    {
        shown.insert(ENTRIES_ARGUMENT.to_owned(), Value::from(count));
    }
    crate::ask::shown(tool, Some(&shown), engine)
}

#[cfg(test)]
#[path = "remote_ask_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "remote_ask/destinations_tests.rs"]
mod destinations_tests;
