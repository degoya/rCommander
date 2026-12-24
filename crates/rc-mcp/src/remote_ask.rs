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
//!   the command resolves: a location (`sftp://`, `ftp://`, `ftps://`, `device://`, and
//!   `<scheme>:///` of a plugin's tree, RC-120-41, `<scheme>://<connection>/` of a plugin's
//!   connection, RC-130-09), or a path below a panel's folder while that
//!   panel shows a server or such a tree. A path with a drive is this
//!   machine's, and so is a copy or move into `file:///<path>` (RC-120-51);
//! - `queue_load`, for the servers the copies and moves of the saved list write to (RC-130-31).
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
use rc_engine::{
    BackendId, Connection, ConnectionId, Engine, EngineError, MAX_JUMPS, McpArgument, PanelId,
    PluginConnectionId, VfsPath,
};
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
    /// The same without an address, where an agent is not told it.
    pub(crate) named: Option<String>,
    /// The server the call writes to as root (RC-120-78, `root_ask.rs`).
    pub(crate) root: Option<String>,
}

impl Remote {
    pub(crate) fn of(host: String) -> Self {
        Self {
            host,
            named: None,
            root: None,
        }
    }

    /// As the answer to an agent names it, which carries a question to nobody's window.
    pub(crate) fn told(&self) -> Self {
        Self {
            host: self.named.clone().unwrap_or_else(|| self.host.clone()),
            ..self.clone()
        }
    }

    /// The target "allow for this session" is bound to.
    pub(crate) fn grant(&self) -> String {
        format!("{HOST_ARGUMENT}={}", self.host)
    }
}

/// Whether `tool` writes into a place an argument or a panel's folder names.
pub(crate) fn writes_to_a_place(tool: &str) -> bool {
    !destinations::places(tool).is_empty()
}

/// Whether `tool` is asked about for the new host it saves, not for a server it writes to.
pub(crate) fn saves_a_host(tool: &str) -> bool {
    crate::tools::HOST_TOOLS.contains(&tool) || crate::tools::IMPORT_TOOLS.contains(&tool)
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
        return Some(Remote::of(host));
    }
    let engine = &context.engine;
    if crate::tools::IMPORT_TOOLS.contains(&tool) {
        let host = crate::tools::imported_hosts(engine, &context.db, tool, arguments).await?;
        return Some(Remote::of(host));
    }
    if tool == destinations::SAVED_LIST {
        let saved = arguments?.get("saved")?.as_i64()?;
        return saved_targets(engine, &context.db, saved).await;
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
        if let Some(remote) =
            server_of(engine, &context.db, against, written, source.as_ref()).await
        {
            return Some(remote);
        }
    }
    None
}

/// The servers the jobs of the saved list `saved` write to, all of them in one question; `None`
/// for a list that writes on this machine only, or that is not there. A list that cannot be read,
/// or is not the one the call was judged on any more, is asked about as such.
async fn saved_targets(engine: &Engine, db: &Db, saved: i64) -> Option<Remote> {
    let places = match engine.saved_queue_places(saved).await {
        Ok(places) => places,
        Err(EngineError::SavedQueueNotFound { .. }) => return None,
        Err(_) => return Some(Remote::of(format!("saved transfer list {saved}"))),
    };
    let mut backends: Vec<&BackendId> = Vec::new();
    for (_, target) in &places {
        let backend = outermost(&target.backend);
        if !backends.contains(&backend) {
            backends.push(backend);
        }
    }
    let mut servers = Vec::new();
    for backend in backends {
        servers.extend(backend_server(engine, db, backend).await);
    }
    together(servers)
}

/// The server a destination `written` (none: the panel's folder) lies on, read against `panel`;
/// `None` also where its contents come from `source` on that very server.
async fn server_of(
    engine: &Engine,
    db: &Db,
    panel: PanelId,
    written: Option<&str>,
    source: Option<&VfsPath>,
) -> Option<Remote> {
    if let Some((scheme, name)) = written.and_then(scheme_of) {
        return Some(Remote::of(named_server(db, scheme, name).await));
    }
    // A plugin's tree is held to be another machine's: what the plugin does with a file is not
    // seen here. Asked also where the tool reads the text below the panel's folder.
    if let Some(written) = written
        && let Some(tree) = engine.locate_tree(written).await
        && source.is_none_or(|source| !same_server(&source.backend, &tree.backend))
    {
        return backend_server(engine, db, &tree.backend).await;
    }
    // As the command resolves it: a drive letter leaves a server's folder for this machine.
    let at = match written {
        Some(written) => engine.resolve_target(Some(panel), written),
        None => engine.mcp_folder(panel),
    };
    if source.is_some_and(|source| same_server(&source.backend, &at.backend)) {
        return None;
    }
    backend_server(engine, db, &at.backend).await
}

/// The servers the entries `sources` of a call of `tool` on `panel` lie on, each once, those
/// written out first; none for an entry on this machine.
pub(crate) async fn servers_of(
    engine: &Engine,
    db: &Db,
    tool: &str,
    panel: PanelId,
    sources: &[&str],
) -> Vec<Remote> {
    let mut written = Vec::new();
    let mut backends = Vec::new();
    for source in sources {
        if crate::written::locates(tool, "sources") && crate::written::url_place(source).is_some() {
            continue;
        }
        if let Some(named) = scheme_of(source) {
            if !written.contains(&named) {
                written.push(named);
            }
            continue;
        }
        let tree = match source.contains("://") {
            true => engine.locate_tree(source).await,
            false => None,
        };
        let at = tree.unwrap_or_else(|| engine.resolve_target(Some(panel), source));
        let backend = outermost(&at.backend).clone();
        if !backends.contains(&backend) {
            backends.push(backend);
        }
    }
    let mut servers = Vec::new();
    for (scheme, name) in written {
        servers.push(Remote::of(named_server(db, scheme, name).await));
    }
    for backend in &backends {
        servers.extend(backend_server(engine, db, backend).await);
    }
    servers
}

/// Several servers as one question names them: how many and all of them; `None` for none.
pub(crate) fn together(servers: Vec<Remote>) -> Option<Remote> {
    let list = |name: fn(&Remote) -> String| {
        let mut names: Vec<String> = Vec::new();
        for server in &servers {
            let name = name(server);
            if !names.contains(&name) {
                names.push(name);
            }
        }
        match names.as_slice() {
            [one] => one.clone(),
            // The number first: a long list is clipped where it is shown.
            many => format!("{} servers: {}", many.len(), many.join(", ")),
        }
    };
    if servers.is_empty() {
        return None;
    }
    Some(Remote {
        named: Some(list(|server| server.told().host)),
        ..Remote::of(list(|server| server.host.clone()))
    })
}

/// The backend a folder's files lie on: an archive's inside where its file lies.
fn outermost(mut backend: &BackendId) -> &BackendId {
    while let BackendId::Archive { outer, .. } = backend {
        backend = &outer.backend;
    }
    backend
}

/// Whether both lie on one server, device or plugin's tree; this machine is none.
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
        (a @ BackendId::Plugin { .. }, b @ BackendId::Plugin { .. }) => a == b,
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
        [connection] => format!("{shown} ({})", route(db, connection).await),
        _ => shown,
    }
}

/// The server a folder's backend lies on ([`outermost`]).
pub(crate) async fn backend_server(
    engine: &Engine,
    db: &Db,
    backend: &BackendId,
) -> Option<Remote> {
    let host = match outermost(backend) {
        BackendId::Local => return None,
        BackendId::Sftp { connection_id, .. } | BackendId::Ftp { connection_id } => {
            stored_server(db, *connection_id).await
        }
        BackendId::Device { device } => format!("device://{device}"),
        tree @ BackendId::Plugin { connection_id, .. } => {
            let location = engine.tree_location(&VfsPath {
                backend: tree.clone(),
                path: "/".into(),
            })?;
            match connection_id {
                Some(id) => return Some(plugin_connection(db, &location, *id).await),
                None => location,
            }
        }
        // A file system this build does not name here is held to be another machine's.
        _ => "another file system".to_owned(),
    };
    Some(Remote::of(host))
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
                route(db, &connection).await
            )
        }
        Err(_) => format!("connection {id}"),
    }
}

/// Where a stored connection leads: user, host and port, and the same of each jump host on the
/// way (RC-130-31).
async fn route(db: &Db, connection: &Connection) -> String {
    let mut route = login(db, connection).await;
    let mut next = connection.jump_id;
    for _ in 0..MAX_JUMPS {
        let Some(id) = next else { break };
        let Ok(jump) = db.connection(id).await else {
            route.push_str(&format!(", via connection {}", id.0));
            break;
        };
        route.push_str(", via ");
        route.push_str(&login(db, &jump).await);
        next = jump.jump_id;
    }
    route
}

/// `user@host:port`; the user of its shared credential where the connection names none, no user
/// where neither does.
async fn login(db: &Db, connection: &Connection) -> String {
    let at = address(&connection.host, connection.port);
    let user = match &connection.username {
        Some(user) => Some(user.clone()),
        None => match db.credential_of(connection.id).await {
            Ok(credential) => credential.and_then(|credential| credential.username),
            Err(_) => None,
        },
    };
    match user {
        Some(user) => format!("{user}@{at}"),
        None => at,
    }
}

/// A plugin's connection at `location` as the question names it (RC-130-09): its name and, to the
/// person, the host of its address with the port, nothing else of the address. An agent sees no
/// address of such a connection, here as little as in `plugin_connections_list`.
async fn plugin_connection(db: &Db, location: &str, id: i64) -> Remote {
    let Ok(connection) = db.plugin_connection(PluginConnectionId(id)).await else {
        return Remote::of(location.to_owned());
    };
    let named = format!("{location} ({})", connection.name);
    let url = url::Url::parse(&connection.address).ok();
    let server =
        url.and_then(|url| Some((url.host_str()?.to_owned(), url.port_or_known_default()?)));
    match server {
        Some((host, port)) => Remote {
            named: Some(named),
            ..Remote::of(format!("{location} ({}, {host}:{port})", connection.name))
        },
        None => Remote::of(named),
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

#[cfg(test)]
#[path = "remote_ask/saved_list_tests.rs"]
mod saved_list_tests;
