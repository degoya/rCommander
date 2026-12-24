//! The connections of connection plugins in the manager (RC-130-09): rows of the tree among the
//! servers, and their form ([`PluginForm`]) in place of a server's - name, folder, the address the
//! plugin may reach, the fields its manifest names, one hidden field per secret slot, and the
//! person's approval of the address. What the form asks for is the engine's answer
//! (`plugin_connections.list`); what it says goes back as one `plugin_connections.save`. The
//! manager's side of it - messages, answers, opening - is `plugin_connection/manage.rs`.
//!
//! The engine keeps address, approval and values together: another address starts without an
//! approval and without values, so typing one here takes the tick away and says what goes. A
//! stored value is never read back; what is typed goes with the form.

mod manage;

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use rc_engine::{
    ConnectionField, ConnectionFieldKind, ConnectionPluginInfo, FolderId, PluginConnectionForm,
    PluginConnectionId, PluginConnectionInfo, PluginConnectionPlace, PluginConnectionRequest,
    SecretParam, inventory::InventorySecret,
};
use rc_vault::{ExposeSecret as _, SecretString};

pub use self::manage::{PluginKinds, list_plugin_connections};
use crate::i18n::{error_text, t};

/// The form's name field.
pub const PLUGIN_NAME_FIELD: &str = "rcommander.connections.plugin.name";
/// The choice of what a new connection is.
pub const KIND_STOP: &str = "rcommander.connections.plugin.kind";

/// A part of the form an error can stand at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Name,
    Folder,
    Address,
    /// One of the manifest's fields, by its key.
    Field(String),
    /// A secret slot, by its name.
    Slot(String),
}

/// What the form's controls say. `Debug` names the control alone: a password pasted into the wrong
/// field is in no log.
#[derive(Clone)]
pub enum PluginConnMsg {
    /// What a new connection is: a server (`None`) or one of this plugin.
    Kind(Option<String>),
    Name(String),
    Folder(Option<FolderId>),
    Address(String),
    /// A field of the manifest: its key and what it holds now.
    Field(String, String),
    /// A slot's field: its name and what is typed.
    Typed(String, SecretString),
    /// The stored value of this slot goes with the next save, or stays after all.
    Clear(String),
    Approve(bool),
    /// The connection's files in the active panel; the manager closes.
    Open(PluginConnectionId),
}

impl fmt::Debug for PluginConnMsg {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Kind(_) => "Kind",
            Self::Name(_) => "Name",
            Self::Folder(_) => "Folder",
            Self::Address(_) => "Address",
            Self::Field(..) => "Field",
            Self::Typed(..) => "Typed",
            Self::Clear(_) => "Clear",
            Self::Approve(_) => "Approve",
            Self::Open(_) => "Open",
        })
    }
}

/// The form of one connection.
pub struct PluginForm {
    /// Which form this is: a save's answer counts for the form that sent it.
    pub number: u32,
    /// The stored connection; `None` for a new one.
    pub id: Option<PluginConnectionId>,
    /// The plugin's id.
    pub plugin: String,
    /// What the plugin asks for; `None` while it is not installed or switched off.
    pub asks: Option<ConnectionPluginInfo>,
    pub folder: Option<FolderId>,
    pub name: String,
    pub address: String,
    pub fields: BTreeMap<String, String>,
    pub approved: bool,
    /// What is typed into each slot's field now.
    typed: Vec<(String, SecretString)>,
    /// The slots whose stored value goes with the next save.
    clear: BTreeSet<String>,
    stored: Stored,
    /// Edited since it was filled.
    pub dirty: bool,
    errors: Vec<(Part, String)>,
}

/// Nothing that was entered, checked or not.
impl fmt::Debug for PluginForm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PluginForm")
            .field("number", &self.number)
            .field("id", &self.id)
            .field("plugin", &self.plugin)
            .field("approved", &self.approved)
            .field("typed", &self.typed.len())
            .field("dirty", &self.dirty)
            .finish_non_exhaustive()
    }
}

/// What the engine keeps for the connection, which the form is measured against.
#[derive(Default)]
struct Stored {
    address: String,
    approved: bool,
    slots: Vec<String>,
    /// The whole of it as listed, sent along with a save; `None` for a new connection, and between
    /// a save and the list that follows it.
    seen: Option<PluginConnectionForm>,
}

impl Stored {
    fn of(info: &PluginConnectionInfo) -> Self {
        info.form.as_ref().map_or_else(Self::default, |form| Self {
            address: form.address.clone(),
            approved: form.approved,
            slots: form.stored.clone(),
            seen: Some(form.clone()),
        })
    }
}

impl PluginForm {
    /// An empty form for a connection of the plugin `asks` in `folder`.
    pub fn new(number: u32, asks: ConnectionPluginInfo, folder: Option<FolderId>) -> Self {
        let fields = filled(&asks, &BTreeMap::new());
        Self {
            number,
            id: None,
            plugin: asks.id.clone(),
            asks: Some(asks),
            folder,
            name: String::new(),
            address: String::new(),
            fields,
            approved: false,
            typed: Vec::new(),
            clear: BTreeSet::new(),
            stored: Stored::default(),
            dirty: false,
            errors: Vec::new(),
        }
    }

    /// The form of the stored connection `info`, of the plugin `asks` when it can be asked.
    pub fn of(
        number: u32,
        info: &PluginConnectionInfo,
        asks: Option<ConnectionPluginInfo>,
    ) -> Self {
        let stored = Stored::of(info);
        let own = info.form.as_ref().map(|form| form.fields.clone());
        let own = own.unwrap_or_default();
        let fields = match &asks {
            Some(asks) => filled(asks, &own),
            None => own,
        };
        Self {
            number,
            id: Some(info.id),
            plugin: info.plugin.clone(),
            asks,
            folder: info.folder,
            name: info.name.clone(),
            address: stored.address.clone(),
            fields,
            approved: stored.approved,
            typed: Vec::new(),
            clear: BTreeSet::new(),
            stored,
            dirty: false,
            errors: Vec::new(),
        }
    }

    /// An edited form measured against what is stored now; the edits stay, but an approval of an
    /// address whose stored one was taken back or replaced meanwhile does not.
    pub fn rebase(&mut self, info: &PluginConnectionInfo, asks: Option<ConnectionPluginInfo>) {
        let was = std::mem::replace(&mut self.stored, Stored::of(info));
        let moved = written(&was.address) != written(&self.stored.address);
        if moved || (was.approved && !self.stored.approved) {
            self.approved = false;
        }
        self.ask_anew(asks);
        let slots = &self.stored.slots;
        self.clear.retain(|slot| slots.contains(slot));
    }

    /// What the plugin asks for now. An approval was for the plugin as it was signed then.
    pub fn ask_anew(&mut self, asks: Option<ConnectionPluginInfo>) {
        let key = |asks: &Option<ConnectionPluginInfo>| asks.as_ref().map(|asks| asks.key.clone());
        if self.asks.is_some() && key(&self.asks) != key(&asks) {
            self.approved = false;
        }
        self.asks = asks;
    }

    /// Whether the form shows another address than the stored one, which drops approval and values.
    pub fn address_changed(&self) -> bool {
        self.id.is_some() && written(&self.address) != written(&self.stored.address)
    }

    /// Whether `slot` keeps its stored value as the form stands.
    pub fn keeps(&self, slot: &str) -> bool {
        self.has_stored(slot) && !self.clear.contains(slot)
    }

    /// Whether a value of `slot` is stored for the address the form shows.
    pub fn has_stored(&self, slot: &str) -> bool {
        !self.address_changed() && self.stored.slots.iter().any(|name| name == slot)
    }

    /// Whether anything of what is stored goes with a changed address.
    pub fn drops(&self) -> bool {
        self.address_changed() && (self.stored.approved || !self.stored.slots.is_empty())
    }

    /// What is typed into `slot`.
    pub fn typed(&self, slot: &str) -> &str {
        self.typed
            .iter()
            .find(|(name, _)| name == slot)
            .map_or("", |(_, value)| value.expose_secret())
    }

    pub fn error(&self, part: &Part) -> Option<&str> {
        self.errors
            .iter()
            .find(|(at, _)| at == part)
            .map(|(_, text)| text.as_str())
    }

    /// Whether it can be saved at all: its plugin answers.
    pub fn can_save(&self) -> bool {
        self.asks.is_some()
    }

    /// Takes an edit; one of [`PluginConnMsg::Kind`] and [`PluginConnMsg::Open`] is the manager's.
    fn edit(&mut self, message: PluginConnMsg) {
        self.dirty = true;
        match message {
            PluginConnMsg::Name(name) => {
                self.name = name;
                self.cleared(&Part::Name);
            }
            PluginConnMsg::Folder(folder) => {
                self.folder = folder;
                self.cleared(&Part::Folder);
            }
            PluginConnMsg::Address(address) => {
                self.address = address;
                // An approval is for the address it was given to.
                self.approved = self.stored.approved && !self.address_changed();
                self.cleared(&Part::Address);
            }
            PluginConnMsg::Field(key, value) => {
                self.cleared(&Part::Field(key.clone()));
                self.fields.insert(key, value);
            }
            PluginConnMsg::Typed(slot, value) => {
                self.typed.retain(|(name, _)| *name != slot);
                self.clear.remove(&slot);
                self.cleared(&Part::Slot(slot.clone()));
                if !value.expose_secret().is_empty() {
                    self.typed.push((slot, value));
                }
            }
            PluginConnMsg::Clear(slot) => {
                self.typed.retain(|(name, _)| *name != slot);
                if !self.clear.remove(&slot) {
                    self.clear.insert(slot);
                }
            }
            PluginConnMsg::Approve(on) => self.approved = on && !self.address.trim().is_empty(),
            PluginConnMsg::Kind(_) | PluginConnMsg::Open(_) => {}
        }
    }

    fn cleared(&mut self, part: &Part) {
        self.errors.retain(|(at, _)| at != part);
    }

    /// The whole form as one save, or `None` with the parts that stop it marked.
    fn request(&mut self) -> Option<PluginConnectionRequest> {
        let asks = self.asks.as_ref()?;
        let mut errors = Vec::new();
        if self.name.trim().is_empty() {
            errors.push((Part::Name, error_text("name_empty")));
        }
        if asks.address.entered && self.address.trim().is_empty() {
            errors.push((Part::Address, t!("plugin_connection.needed").to_owned()));
        }
        let mut fields = BTreeMap::new();
        for field in &asks.fields {
            let value = self.fields.get(&field.key).map(|value| value.trim());
            let value = value.unwrap_or_default();
            match wrong(field, value) {
                Some(text) => errors.push((Part::Field(field.key.clone()), text.to_owned())),
                None if value.is_empty() => {}
                None => {
                    fields.insert(field.key.clone(), value.to_owned());
                }
            }
        }
        self.errors = errors;
        if !self.errors.is_empty() {
            return None;
        }
        let kept: Vec<String> = self
            .clear
            .iter()
            .filter(|slot| self.has_stored(slot))
            .cloned()
            .collect();
        Some(PluginConnectionRequest {
            id: self.id,
            folder: self.folder,
            plugin: self.plugin.clone(),
            plugin_key: asks.key.clone(),
            name: self.name.trim().to_owned(),
            address: self.address.trim().to_owned(),
            fields,
            seen: self.stored.seen.clone(),
            approve: self.approved,
            secrets: self
                .typed
                .iter()
                .map(|(slot, value)| InventorySecret {
                    slot: slot.clone(),
                    value: SecretParam::new(value.expose_secret().to_owned()),
                })
                .collect(),
            clear: kept,
        })
    }

    /// The engine stored it as `id`: what was typed is forgotten.
    fn saved(&mut self, id: PluginConnectionId) {
        let typed = std::mem::take(&mut self.typed);
        if self.address_changed() || self.id.is_none() {
            self.stored.slots.clear();
        }
        self.stored.slots.retain(|slot| !self.clear.contains(slot));
        for (slot, _) in typed {
            if !self.stored.slots.contains(&slot) {
                self.stored.slots.push(slot);
            }
        }
        self.clear.clear();
        self.stored.address = self.address.trim().to_owned();
        self.stored.approved = self.approved;
        self.stored.seen = None;
        self.id = Some(id);
        self.dirty = false;
        self.errors.clear();
    }

    /// A save refused with `code`: the message stands at the part it belongs to where that is
    /// known, else in the manager's note.
    pub(super) fn refused(&mut self, code: &str, text: String) -> (String, bool) {
        let part = match code {
            "name_empty" | "name_invalid" | "name_taken" => Part::Name,
            "folder_not_found" => Part::Folder,
            "plugin_connection_address_invalid" => Part::Address,
            // The code does not say which field; the form asked for the needed ones itself.
            "plugin_connection_field_invalid" => {
                let mut fields = self.asks.iter().flat_map(|asks| &asks.fields);
                match fields.find(|field| self.fields.get(&field.key).is_some_and(|v| untaken(v))) {
                    Some(field) => Part::Field(field.key.clone()),
                    None => return (text, true),
                }
            }
            _ => return (text, true),
        };
        self.cleared(&part);
        self.errors.push((part, text));
        (t!("connections.invalid").to_owned(), true)
    }
}

/// The values of the fields `asks` names: the stored one, else the manifest's default.
fn filled(
    asks: &ConnectionPluginInfo,
    stored: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    asks.fields
        .iter()
        .map(|field| {
            let value = stored.get(&field.key).or(field.default.as_ref());
            (field.key.clone(), value.cloned().unwrap_or_default())
        })
        .collect()
}

/// Whether the engine takes no such value in any field.
fn untaken(value: &str) -> bool {
    value.trim().chars().count() > rc_db::MAX_FIELD_CHARS || value.chars().any(char::is_control)
}

/// Why `value` does not fit `field`; the engine checks it again.
fn wrong(field: &ConnectionField, value: &str) -> Option<&'static str> {
    match field.kind {
        ConnectionFieldKind::Text => {
            (field.required && value.is_empty()).then(|| t!("plugin_connection.needed"))
        }
    }
}

/// The state of a connection in words, for its row: ready, or why it cannot be opened.
pub fn state_text(info: &PluginConnectionInfo) -> &'static str {
    if info.ready {
        return t!("plugin_connection.state.ready");
    }
    match info.reason.as_deref() {
        Some("plugin_missing") => t!("plugin_connection.state.missing"),
        Some("plugin_disabled") => t!("plugin_connection.state.disabled"),
        Some("plugin_key_changed") => t!("plugin_connection.state.key_changed"),
        Some("plugin_not_approved") => t!("plugin_connection.state.not_approved"),
        Some("plugin_secret_missing") => t!("plugin_connection.state.secret_missing"),
        _ => t!("plugin_connection.state.not_ready"),
    }
}

/// `address` as the engine keeps it: scheme and server in small letters, a slash behind the server.
/// Only for comparing - whether something is an address is the engine's to say.
fn written(address: &str) -> String {
    let address = address.trim();
    let Some((scheme, rest)) = address.split_once("://") else {
        return address.to_owned();
    };
    let (server, path) = rest.split_once('/').unwrap_or((rest, ""));
    format!(
        "{}://{}/{path}",
        scheme.to_ascii_lowercase(),
        server.to_ascii_lowercase()
    )
}

/// Where `info` stands, for another name or folder; `None` while its plugin cannot be asked, or is
/// signed by another key than when the address was entered: only the form is of use then.
pub fn kept(info: &PluginConnectionInfo) -> Option<PluginConnectionPlace> {
    if matches!(
        info.reason.as_deref(),
        Some("plugin_missing" | "plugin_disabled" | "plugin_key_changed")
    ) {
        return None;
    }
    Some(PluginConnectionPlace {
        connection: info.id,
        name: info.name.clone(),
        folder: info.folder,
    })
}

#[cfg(test)]
#[path = "plugin_connection_tests.rs"]
mod tests;
