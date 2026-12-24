//! The connections of connection plugins (RC-130-09): an installed plugin such as the one for
//! S3-compatible storage asks in its manifest for the fields of a form, and each connection the
//! person fills in is a tree of its own, `<scheme>://<connection>/<path>`, in panels, jobs and MCP
//! as a server's files are (`plugins/filesystem/`).
//!
//! A connection (`rc_db::PluginConnection`, migration 0036) names the plugin, the key it was signed
//! with, the address the person entered and approved, and the form's own fields. The values of the
//! plugin's `secrets` slots are sealed in the vault; the plugin never reads one, the host signs with
//! them or fills them into a request to that address. A changed address or signing key drops the
//! values and needs the approval again; so does a version of the plugin that would fill in itself
//! what was approved for the host's signature alone (RC-130-30, migration 0038).
//!
//! - `commands.rs` - `plugin_connections.list` reaches MCP, without the form; saving, placing and
//!   deleting are the person's (`GuiOnly`).
//! - `form.rs` - what the manifest asks for, the checks of what was entered, and why a connection is
//!   not ready.
//! - `access.rs` - what a connection's tree is built with.

mod access;
mod commands;
mod error;
mod form;

use std::{collections::BTreeMap, fmt};

use serde::{Deserialize, Serialize};

pub(crate) use access::{Connected, same_reach};
pub use error::PluginConnectionsError;
pub(crate) use form::{signed_slots, unready};
pub use rc_db::PluginConnectionId;

use crate::{FolderId, inventory::InventorySecret};

/// One stored connection, as the manager, the drive bar and MCP show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginConnectionInfo {
    pub id: PluginConnectionId,
    /// The folder of the connection manager it lies in; `None` at the root.
    pub folder: Option<FolderId>,
    pub name: String,
    /// The plugin's id.
    pub plugin: String,
    /// The plugin's name; its id when it is not installed.
    pub plugin_name: String,
    /// The top of its tree: `<scheme>://<id>/`; of a plugin that is not installed its id stands for
    /// the scheme.
    pub location: String,
    /// It can be opened.
    pub ready: bool,
    /// Why it cannot: `plugin_missing`, `plugin_disabled`, `plugin_key_changed`,
    /// `plugin_not_approved` or `plugin_secret_missing`.
    pub reason: Option<String>,
    /// What was entered; `None` for MCP.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<PluginConnectionForm>,
}

/// What was entered for a connection, for the window's form: never a value of a slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginConnectionForm {
    /// The key the plugin was signed with when this was stored.
    pub plugin_key: String,
    pub address: String,
    /// The form's own fields by key.
    pub fields: BTreeMap<String, String>,
    /// The person approved the address, for the plugin as it is signed now.
    pub approved: bool,
    /// The slots a value is stored for.
    pub stored: Vec<String>,
}

/// An installed, enabled connection plugin, for the form of a new connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionPluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    /// The key it is signed with, which goes along with what is saved for it; empty for MCP.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// What its connections' locations start with, without `://`.
    pub scheme: String,
    pub address: AddressAsk,
    /// Empty for MCP, and so are `slots`.
    pub fields: Vec<ConnectionField>,
    pub slots: Vec<ConnectionSlot>,
}

/// What the manifest says of the address (`net_http`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddressAsk {
    /// The person enters it: HTTPS, or HTTP to this machine. The one shape there is.
    pub entered: bool,
}

/// One field of a plugin's form, its texts in the person's language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionField {
    pub key: String,
    /// The plugin's text `field.<key>`; the key where it has none.
    pub label: String,
    /// The plugin's text `field.<key>.help`.
    pub help: Option<String>,
    pub kind: ConnectionFieldKind,
    pub required: bool,
    /// What the form starts with.
    pub default: Option<String>,
    /// The values offered; empty: any line of text.
    pub choices: Vec<String>,
}

/// What a field takes. The contract has lines of text alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionFieldKind {
    Text,
}

/// One slot of a plugin's `secrets`: its value goes into the vault and is never shown again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionSlot {
    pub name: String,
    /// The plugin's text `field.<name>`; the name where it has none.
    pub label: String,
    /// No request can be signed without it.
    pub required: bool,
}

/// The parameters of `plugin_connections.save`: a new connection when `id` is `None`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginConnectionRequest {
    #[serde(default)]
    pub id: Option<PluginConnectionId>,
    #[serde(default)]
    pub folder: Option<FolderId>,
    /// The plugin's id; a stored connection keeps its own.
    pub plugin: String,
    /// The key the plugin was signed with as the person saw it: another one by now is refused.
    pub plugin_key: String,
    pub name: String,
    pub address: String,
    #[serde(default)]
    pub fields: BTreeMap<String, String>,
    /// The stored form this one was filled from: another one by now is refused. `None` for a new
    /// connection, or to compare nothing.
    #[serde(default)]
    pub seen: Option<PluginConnectionForm>,
    /// The person allows the plugin to reach `address`; without it nothing is sent.
    pub approve: bool,
    /// The values given now; a slot left out or empty keeps its own.
    #[serde(default)]
    pub secrets: Vec<InventorySecret>,
    /// The slots whose value is removed.
    #[serde(default)]
    pub clear: Vec<String>,
}

/// Without the address and the fields: they are not checked yet, and whoever pasted a password
/// into one of them does not find it in a log.
impl fmt::Debug for PluginConnectionRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PluginConnectionRequest")
            .field("id", &self.id)
            .field("folder", &self.folder)
            .field("plugin", &self.plugin)
            .field("name", &self.name)
            .field("approve", &self.approve)
            .field("secrets", &self.secrets.len())
            .field("clear", &self.clear)
            .finish_non_exhaustive()
    }
}

/// The parameters of `plugin_connections.place`: where a stored connection stands in the manager.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginConnectionPlace {
    pub connection: PluginConnectionId,
    pub name: String,
    /// `None`: the root.
    #[serde(default)]
    pub folder: Option<FolderId>,
}

/// The answer of a `plugin_connections.*` command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum PluginConnectionsOutcome {
    /// `plugin_connections.list`: the connections by name, and the plugins one can be made with.
    Listed {
        connections: Vec<PluginConnectionInfo>,
        plugins: Vec<ConnectionPluginInfo>,
    },
    /// `plugin_connections.save` and `plugin_connections.place`.
    Saved { connection: PluginConnectionId },
    /// `plugin_connections.delete`.
    Deleted { connection: PluginConnectionId },
}

#[cfg(test)]
#[path = "plugin_connections_tests.rs"]
mod tests;
