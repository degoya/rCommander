//! What a connection plugin's manifest asks for, and the checks of what a person entered.

use std::collections::BTreeMap;

use rc_db::{MAX_FIELD_CHARS, PluginConnection};
use rc_plugin_host::{InstalledPlugin, PluginManifest, net_http_entered, secret_slots, sign};
use url::Url;

use super::{
    AddressAsk, ConnectionField, ConnectionFieldKind, ConnectionPluginInfo, ConnectionSlot,
    PluginConnectionsError,
};
use crate::plugins::{
    PLUGIN_DISABLED, PLUGIN_KEY_CHANGED, PLUGIN_MISSING, PLUGIN_NOT_APPROVED,
    PLUGIN_SECRET_MISSING,
    words::{MAX_NAME_CHARS, MAX_TEXT_CHARS, shown},
};

/// Why `connection` cannot be opened with `package`, the installed plugin of its id, as a stable
/// code; `None` when it can. A package signed by another key is another plugin: nothing entered for
/// the first one is given to it.
pub(crate) fn unready(
    connection: &PluginConnection,
    package: Option<&InstalledPlugin>,
) -> Option<&'static str> {
    let Some(package) = package else {
        return Some(PLUGIN_MISSING);
    };
    if !package.enabled {
        return Some(PLUGIN_DISABLED);
    }
    if package.manifest.public_key != connection.plugin_key {
        return Some(PLUGIN_KEY_CHANGED);
    }
    if !approval_stands(connection, &package.manifest) {
        return Some(PLUGIN_NOT_APPROVED);
    }
    let missing = needed_slots(&package.manifest)
        .iter()
        .any(|slot| !connection.slots.contains(slot));
    missing.then_some(PLUGIN_SECRET_MISSING)
}

/// Whether the person's approval of `connection` holds for the plugin of `manifest`: it was given to
/// the same key, and every slot that was kept for the host's signature then is so still, or is not
/// asked for any more (RC-130-30).
pub(super) fn approval_stands(connection: &PluginConnection, manifest: &PluginManifest) -> bool {
    let Some(approved) = connection
        .signed_slots
        .as_ref()
        .filter(|_| connection.approved && connection.plugin_key == manifest.public_key)
    else {
        return false;
    };
    let (signed, asked) = (
        signed_slots(manifest),
        secret_slots(manifest).unwrap_or_default(),
    );
    approved
        .iter()
        .all(|slot| signed.contains(slot) || !asked.contains(slot))
}

/// The slots `manifest` keeps for the host's signature.
pub(crate) fn signed_slots(manifest: &PluginManifest) -> Vec<String> {
    let sign = sign(manifest).ok().flatten();
    sign.iter()
        .flat_map(|sign| sign.slots())
        .map(str::to_owned)
        .collect()
}

/// The slots no request is signed without. Whether a plugin can do without one of its others is
/// its own to say, when it asks for it.
fn needed_slots(manifest: &PluginManifest) -> Vec<String> {
    sign(manifest)
        .ok()
        .flatten()
        .map(|sign| vec![sign.key_id, sign.secret])
        .unwrap_or_default()
}

/// The form of `package`, its labels from `texts`, the plugin's own by code.
pub(super) fn plugin_info(
    package: &InstalledPlugin,
    texts: &BTreeMap<String, String>,
) -> Option<ConnectionPluginInfo> {
    let manifest = &package.manifest;
    let tree = manifest.filesystem.as_ref()?;
    let text = |key: &str, max: usize| {
        texts
            .get(&format!("{}.field.{key}", manifest.id))
            .map(|text| shown(text, max))
            .filter(|text| !text.is_empty())
    };
    let fields = manifest.connection.iter().flat_map(|form| &form.fields);
    let needed = needed_slots(manifest);
    Some(ConnectionPluginInfo {
        id: manifest.id.clone(),
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        key: manifest.public_key.clone(),
        scheme: tree.scheme.clone(),
        address: AddressAsk {
            entered: net_http_entered(manifest).unwrap_or(false),
        },
        fields: fields
            .map(|field| ConnectionField {
                label: text(&field.key, MAX_NAME_CHARS).unwrap_or_else(|| field.key.clone()),
                help: text(&format!("{}.help", field.key), MAX_TEXT_CHARS),
                kind: ConnectionFieldKind::Text,
                required: field.required,
                default: field.default.clone(),
                choices: Vec::new(),
                key: field.key.clone(),
            })
            .collect(),
        slots: secret_slots(manifest)
            .unwrap_or_default()
            .into_iter()
            .map(|slot| ConnectionSlot {
                label: text(&slot, MAX_NAME_CHARS).unwrap_or_else(|| slot.clone()),
                required: needed.contains(&slot),
                name: slot,
            })
            .collect(),
    })
}

/// `address` as it is stored: HTTPS, or HTTP to this machine; no user, password, query or fragment
/// in it, and never a port in `refused`. No reason repeats what was entered.
pub(super) fn checked_address(
    address: &str,
    refused: &[u16],
) -> Result<String, PluginConnectionsError> {
    let invalid = |reason| Err(PluginConnectionsError::AddressInvalid { reason });
    let address = address.trim();
    if address
        .chars()
        .any(|letter| letter.is_control() || letter.is_whitespace())
    {
        return invalid("a space or a control character");
    }
    let Ok(url) = Url::parse(address) else {
        return invalid("not an address such as https://storage.example.net/");
    };
    if !url.username().is_empty() || url.password().is_some() {
        return invalid("a user or a password belongs into its own field");
    }
    if url.query().is_some() || url.fragment().is_some() {
        return invalid("nothing follows the path of a server's address");
    }
    let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    match (url.scheme(), url.host_str()) {
        ("https", Some(_)) => {}
        ("http", Some(_)) if loopback => {}
        _ => return invalid("https, or http to this machine, and nothing else"),
    }
    if loopback
        && url
            .port_or_known_default()
            .is_some_and(|port| refused.contains(&port))
    {
        return invalid("rCommander's own MCP server answers there");
    }
    Ok(url.to_string())
}

/// `given` as it is stored: the manifest's fields alone, trimmed, those left empty dropped.
pub(super) fn checked_fields(
    manifest: &PluginManifest,
    given: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, PluginConnectionsError> {
    let invalid = |key: &str, reason| PluginConnectionsError::FieldInvalid {
        key: key.to_owned(),
        reason,
    };
    let asked: Vec<_> = manifest
        .connection
        .iter()
        .flat_map(|form| &form.fields)
        .collect();
    let mut fields = BTreeMap::new();
    for (key, value) in given {
        if !asked.iter().any(|field| field.key == *key) {
            // The key alone is not the plugin's, so it is not repeated: it may be anything.
            return Err(invalid("", "the plugin has no such field"));
        }
        let value = value.trim();
        if value.chars().count() > MAX_FIELD_CHARS || value.chars().any(char::is_control) {
            return Err(invalid(key, "too long, or no line of text"));
        }
        if !value.is_empty() {
            fields.insert(key.clone(), value.to_owned());
        }
    }
    match asked
        .iter()
        .find(|field| field.required && !fields.contains_key(&field.key))
    {
        Some(field) => Err(invalid(&field.key, "it is needed")),
        None => Ok(fields),
    }
}

#[cfg(test)]
#[path = "form_tests.rs"]
mod tests;
