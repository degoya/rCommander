//! The hosts an import of connections would save that no stored connection reaches yet
//! (RC-120-89): the question before such an import names them, as the one before
//! `connections_create` does.
//!
//! The same import runs as a preview first, with the call's own arguments; what it lists as new
//! or changed is what the import writes.

use std::collections::HashSet;

use rc_db::Db;
use rc_engine::{Command, ConnectionKind, Engine, ImportStatus, Outcome};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use super::{
    rdm_import::ImportRdmParams, ssh_import::ImportSshConfigParams,
    tc_import::ImportTotalCommanderParams,
};

/// The tools that import connections from a file.
pub(crate) const IMPORT_TOOLS: &[&str] = &[
    "connections_import_ssh_config",
    "import_remote_desktop_manager",
    "import_total_commander",
];

/// The hosts a call of [`IMPORT_TOOLS`] would save for the first time, as the question names
/// them: `host:port`, or how many and all of them. `None` when there are none, for a preview,
/// and for a call the command refuses itself.
pub(crate) async fn imported_hosts(
    engine: &Engine,
    db: &Db,
    tool: &str,
    arguments: Option<&Map<String, Value>>,
) -> Option<String> {
    let preview = preview_of(command_of(tool, arguments)?)?;
    // Boxed: the gate's future would otherwise hold the whole dispatch inline.
    let planned = Box::pin(engine.dispatch_mcp(preview)).await.ok()?;
    let mut seen = HashSet::new();
    let mut new = Vec::new();
    for (host, port) in written_hosts(planned) {
        let host = host.trim();
        let address = crate::remote_ask::address(host, port);
        if seen.insert(address.to_ascii_lowercase())
            && !db.has_connection_to(host, port).await.unwrap_or(false)
        {
            new.push(address);
        }
    }
    match new.as_slice() {
        [] => None,
        [one] => Some(one.clone()),
        // The number first: a long list is clipped where it is shown.
        many => Some(format!("{} new servers: {}", many.len(), many.join(", "))),
    }
}

/// The command the call of `tool` runs; `None` when its arguments do not read.
fn command_of(tool: &str, arguments: Option<&Map<String, Value>>) -> Option<Command> {
    let mut arguments = arguments.cloned().unwrap_or_default();
    arguments.remove(crate::confirm::CODE_ARGUMENT);
    let arguments = Value::Object(arguments);
    match tool {
        "connections_import_ssh_config" => {
            read::<ImportSshConfigParams>(arguments).map(ImportSshConfigParams::command)
        }
        "import_remote_desktop_manager" => {
            read::<ImportRdmParams>(arguments).map(ImportRdmParams::command)
        }
        "import_total_commander" => {
            read::<ImportTotalCommanderParams>(arguments).map(ImportTotalCommanderParams::command)
        }
        _ => None,
    }
}

fn read<T: DeserializeOwned>(arguments: Value) -> Option<T> {
    serde_json::from_value(arguments).ok()
}

/// `command` as a preview; `None` when it is one already.
fn preview_of(command: Command) -> Option<Command> {
    match command {
        Command::ImportSshConfig(mut request) if !request.dry_run => {
            request.dry_run = true;
            Some(Command::ImportSshConfig(request))
        }
        Command::ImportRemoteDesktopManager(mut request) if !request.dry_run => {
            request.dry_run = true;
            Some(Command::ImportRemoteDesktopManager(request))
        }
        Command::ImportTotalCommander(mut request) if !request.dry_run => {
            request.dry_run = true;
            Some(Command::ImportTotalCommander(request))
        }
        _ => None,
    }
}

/// Host and port of every connection the import `planned` would add or change.
fn written_hosts(planned: Outcome) -> Vec<(String, u16)> {
    let writes = |selected: bool, status: &ImportStatus| {
        selected && matches!(status, ImportStatus::New | ImportStatus::Update { .. })
    };
    let default = |kind: Option<ConnectionKind>| kind.unwrap_or_default().default_port();
    match planned {
        Outcome::SshConfigImported(report) => report
            .hosts
            .into_iter()
            .filter(|row| writes(row.selected, &row.status))
            .map(|row| {
                let port = row.port.unwrap_or_else(|| default(None));
                (row.host, port)
            })
            .collect(),
        Outcome::RdmImported(report) => report
            .entries
            .into_iter()
            .filter(|row| writes(row.selected, &row.status))
            .map(|row| {
                let given = row.port.and_then(|port| u16::try_from(port).ok());
                (row.host, given.unwrap_or_else(|| default(row.kind)))
            })
            .collect(),
        Outcome::TcImported(report) => report
            .connections
            .into_iter()
            .filter(|row| writes(row.selected, &row.status))
            .map(|row| {
                let port = row.port.unwrap_or_else(|| default(row.kind));
                (row.host, port)
            })
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
#[path = "import_hosts_tests.rs"]
mod tests;
