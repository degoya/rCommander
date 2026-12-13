//! Network shares named by an agent (RC-080-10): a call whose path argument reaches a share on
//! another machine is refused with `network_path` before its tool runs. Opening such a path makes
//! Windows sign in to the server with the person's NTLM hash, and the server may be anyone's.
//!
//! Every tool is judged by its argument names ([`PATH_ARGUMENTS`], [`NAME_ARGUMENTS`]), so a new
//! tool with a `path` is covered without a line of its own, and a contract test holds every text
//! argument of every tool to one of them or to a reasoned exception (RC-120-24); `settings_set`
//! also by its value when the key is a path setting (the start folders), and `workspaces_create`
//! and `workspaces_update` by the folders their `spec` names, which lie below the top level: each
//! tab on this machine and each terminal's start folder (RC-110-21) - applying the workspace, by
//! the person's click or at the start, would open them. A WSL distribution's share is no network
//! share
//! ([`rc_engine::network_path`]), and the share of a mapped network drive is one the person
//! connected already (RC-010-16): both pass. A `file://` location is judged by the path it names
//! as well (`written.rs`, RC-120-51). What the person types or picks in the window never comes
//! here.

use rc_engine::{
    Command, Drive, DriveKind, Engine, NetworkPath, Outcome, WorkspaceSpec, network_path,
    settings::{SettingKind, setting},
};
use rmcp::model::{CallToolResult, JsonObject};
use serde_json::Value;

use crate::answer::error_result;

/// The arguments of every tool that name a file or folder on this machine.
pub(crate) const PATH_ARGUMENTS: &[&str] = &[
    "archives",
    "cwd",
    "dir",
    "ftp_ini",
    "key_path",
    "left",
    "link",
    "path",
    "paths",
    "right",
    "root",
    "sources",
    "target",
    "target_dir",
    "wincmd_ini",
];

/// The arguments that name entries of a folder another argument names (RC-120-24): judged here
/// like a path, not by the panel gate (`roots.rs`), which judges their folder. A name that is a
/// share replaces its folder where a tool's guard joins it on, and the guard would open it
/// before the command refuses a name that is no plain one.
pub(crate) const NAME_ARGUMENTS: &[&str] =
    &["entries", "file_name", "names", "new_names", "target_name"];

/// The refusal for a call of `tool` with `arguments` when one of its paths reaches a share on
/// another machine that no mapped network drive reaches.
pub(crate) async fn refuse_network(
    engine: &Engine,
    tool: &str,
    arguments: Option<&JsonObject>,
) -> Option<CallToolResult> {
    let named = network_arguments(tool, arguments?);
    if named.is_empty() {
        return None;
    }
    let text = match refused_whatever_is_mapped(&named) {
        Some(text) => text.to_owned(),
        None => {
            // Asked only now: almost no call names a share.
            // Boxed: the gate's future would otherwise hold the whole dispatch inline.
            let drives =
                match Box::pin(engine.dispatch_mcp(Command::ListDrives { refresh: false })).await {
                    Ok(Outcome::Drives { drives }) => drives,
                    _ => Vec::new(),
                };
            let (text, _) = named.into_iter().find(|(_, network)| match network {
                NetworkPath::Share(share) => !mapped(share, &drives),
                NetworkPath::Other => true,
            })?;
            text
        }
    };
    Some(refusal(&text))
}

/// The `network_path` refusal of `text`, a path on a share no mapped drive reaches.
pub(crate) fn refusal(text: &str) -> CallToolResult {
    error_result(
        "network_path",
        &format!(
            "{text} is on another machine: rCommander opens a network share for an agent only \
             through a network drive the person mapped (use its letter, as drives_list names \
             it), because Windows would sign in to that server with the person's credentials. \
             WSL distributions (\\\\wsl.localhost\\<name>) are no network shares. The person \
             can open the share in rCommander."
        ),
    )
}

/// Whether `network` is a share a mapped network drive reaches: one the person connected.
pub(crate) async fn reached(engine: &Engine, network: &NetworkPath) -> bool {
    let NetworkPath::Share(share) = network else {
        return false;
    };
    // Boxed: the guard's future would otherwise hold the whole dispatch inline.
    match Box::pin(engine.dispatch_mcp(Command::ListDrives { refresh: false })).await {
        Ok(Outcome::Drives { drives }) => mapped(share, &drives),
        _ => false,
    }
}

/// The first named path that no mapped drive lets through - a device or NT path, a UNC path
/// without a share ([`NetworkPath::Other`]) - so the gate answers without listing the drives
/// (RC-080-54); `None` when only shares are named and the drives decide.
fn refused_whatever_is_mapped(named: &[(String, NetworkPath)]) -> Option<&str> {
    named
        .iter()
        .find(|(_, network)| matches!(network, NetworkPath::Other))
        .map(|(text, _)| text.as_str())
}

/// Every path argument of the call that names something on another machine, with what it
/// reaches.
fn network_arguments(tool: &str, arguments: &JsonObject) -> Vec<(String, NetworkPath)> {
    let path_setting = tool == "settings_set"
        && arguments
            .get("key")
            .and_then(Value::as_str)
            .and_then(setting)
            .is_some_and(|spec| matches!(spec.kind, SettingKind::Path { .. }));
    let mut found = Vec::new();
    for (name, value) in arguments {
        let named =
            PATH_ARGUMENTS.contains(&name.as_str()) || NAME_ARGUMENTS.contains(&name.as_str());
        if named || (path_setting && name == "value") {
            judge(value, &mut found);
        }
    }
    if WORKSPACE_TOOLS.contains(&tool)
        && let Some(spec) = arguments.get("spec")
    {
        judge_workspace(spec, &mut found);
    }
    found
}

/// The tools that save a workspace's `spec`.
const WORKSPACE_TOOLS: &[&str] = &["workspaces_create", "workspaces_update"];

/// The folders of this machine a workspace's `spec` names into `found` when they are on another
/// machine. Read as the tool reads it ([`WorkspaceSpec::from_value`]), so what is judged is what
/// would be saved; a spec that does not read is the tool's to refuse.
fn judge_workspace(spec: &Value, found: &mut Vec<(String, NetworkPath)>) {
    let Ok(spec) = WorkspaceSpec::from_value(spec.clone()) else {
        return;
    };
    for place in spec.local_places() {
        if let Some(network) = network_path(&place) {
            found.push((place, network));
        }
    }
}

/// `value` - a text, or a list of them - into `found` when it names something on another
/// machine.
fn judge(value: &Value, found: &mut Vec<(String, NetworkPath)>) {
    match value {
        Value::String(text) => {
            // As written, and as the path a `file://` location names once its escapes are
            // undone (`file:////nas/share`, `file:///%5C%5Cnas%5Cshare`; RC-120-51).
            let network = network_path(text).or_else(|| {
                crate::written::url_path(text)
                    .as_deref()
                    .and_then(network_path)
            });
            if let Some(network) = network {
                found.push((text.clone(), network));
            }
        }
        Value::Array(items) => {
            for item in items {
                judge(item, found);
            }
        }
        _ => {}
    }
}

/// Whether a network drive is mapped to `share` (`\\server\share`, ignoring case and a trailing
/// separator).
fn mapped(share: &str, drives: &[Drive]) -> bool {
    drives.iter().any(|drive| {
        drive.kind == DriveKind::Network
            && drive.remote.as_deref().is_some_and(|remote| {
                remote
                    .replace('/', "\\")
                    .trim_end_matches('\\')
                    .eq_ignore_ascii_case(share)
            })
    })
}

#[cfg(test)]
#[path = "unc_tests.rs"]
mod tests;
