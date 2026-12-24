//! What is stored of a plugin connection, checked and written out.

use std::collections::BTreeMap;

use super::{
    MAX_CONNECTION_FIELDS, MAX_FIELD_CHARS, PluginConnectionDraft, PluginConnectionError,
    PluginConnectionResult,
};
use crate::inventory::{MAX_SOURCE_ADDRESS_CHARS, MAX_SOURCE_NAME_CHARS, valid_slot};

/// The longest signing key stored.
const MAX_KEY_CHARS: usize = 256;

pub(super) fn fields_json(fields: &BTreeMap<String, String>) -> PluginConnectionResult<String> {
    serde_json::to_string(fields).map_err(|_| PluginConnectionError::FieldInvalid)
}

pub(super) fn slots_json(slots: &[String]) -> PluginConnectionResult<String> {
    if !slots.iter().all(|slot| valid_slot(slot)) {
        return Err(PluginConnectionError::SlotInvalid);
    }
    serde_json::to_string(slots).map_err(|_| PluginConnectionError::SlotInvalid)
}

/// What `draft` stores as `signed_slots`: nothing without an approval.
pub(super) fn signed_json(draft: &PluginConnectionDraft) -> PluginConnectionResult<Option<String>> {
    let slots = draft.signed_slots.as_deref().filter(|_| draft.approved);
    slots.map(slots_json).transpose()
}

/// Whether `text` is one line of at most `most` characters.
fn line(text: &str, most: usize) -> bool {
    text.chars().count() <= most && !text.chars().any(char::is_control)
}

pub(super) fn checked_name(name: &str) -> PluginConnectionResult<&str> {
    let name = name.trim();
    if name.is_empty() || !line(name, MAX_SOURCE_NAME_CHARS) {
        return Err(PluginConnectionError::NameInvalid);
    }
    Ok(name)
}

/// The draft's values, trimmed and checked.
pub(super) fn checked(
    draft: &PluginConnectionDraft,
) -> PluginConnectionResult<PluginConnectionDraft> {
    let name = checked_name(&draft.name)?;
    let id_like = draft.plugin_id.len() == 36
        && draft
            .plugin_id
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-');
    if !id_like || draft.plugin_key.is_empty() || !line(&draft.plugin_key, MAX_KEY_CHARS) {
        return Err(PluginConnectionError::PluginInvalid);
    }
    let address = draft.address.trim();
    if address.is_empty()
        || !line(address, MAX_SOURCE_ADDRESS_CHARS)
        || address.chars().any(char::is_whitespace)
    {
        return Err(PluginConnectionError::AddressInvalid);
    }
    if draft.fields.len() > MAX_CONNECTION_FIELDS
        || draft
            .fields
            .iter()
            .any(|(key, value)| !valid_slot(key) || !line(value, MAX_FIELD_CHARS))
    {
        return Err(PluginConnectionError::FieldInvalid);
    }
    Ok(PluginConnectionDraft {
        name: name.to_owned(),
        address: address.to_owned(),
        ..draft.clone()
    })
}

/// A write the schema refused: the name taken, or the folder gone.
pub(super) fn refused(error: sqlx::Error, name: &str) -> PluginConnectionError {
    match &error {
        sqlx::Error::Database(database) if database.is_unique_violation() => {
            PluginConnectionError::NameTaken {
                name: name.to_owned(),
            }
        }
        sqlx::Error::Database(database) if database.is_foreign_key_violation() => {
            PluginConnectionError::FolderNotFound
        }
        _ => error.into(),
    }
}
