//! A content plugin's field as a column set and a panel's order name it (RC-120-42): the
//! plugin's id, the field's key and the unit's - never an index, so a new version of the plugin
//! that reorders its fields changes nothing.
//!
//! The three keep in the value itself: a [`PluginField`] is `Copy` like every other
//! [`super::Field`] and [`crate::SortKey`]. There is one way to make one, [`PluginField::new`],
//! which JSON takes too: an id as a manifest has it, keys as the contract allows them
//! ([`MAX_KEY_CHARS`] of `a-z0-9_`). Anything else is refused before it is stored.

use std::fmt;

use rc_plugin_api::content::MAX_KEY_CHARS;
use serde::{Deserialize, Serialize};

/// The length of a plugin's id, a lower-case UUID.
const ID_CHARS: usize = 36;

/// A short ASCII text kept in place.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Short<const N: usize> {
    bytes: [u8; N],
    len: u8,
}

impl<const N: usize> Short<N> {
    /// `text` when it is 1 to `N` bytes, each of which `allowed` takes (ASCII only).
    fn new(text: &str, allowed: impl Fn(u8) -> bool) -> Option<Self> {
        let given = text.as_bytes();
        let len = u8::try_from(given.len()).ok()?;
        let taken = given.iter().all(|byte| byte.is_ascii() && allowed(*byte));
        if given.is_empty() || given.len() > N || !taken {
            return None;
        }
        let mut bytes = [0; N];
        bytes[..given.len()].copy_from_slice(given);
        Some(Self { bytes, len })
    }

    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or_default()
    }
}

impl<const N: usize> fmt::Debug for Short<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

/// One field of one content plugin, in one of its units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "Written", into = "Written")]
pub struct PluginField {
    plugin: Short<ID_CHARS>,
    field: Short<MAX_KEY_CHARS>,
    unit: Option<Short<MAX_KEY_CHARS>>,
}

/// A [`PluginField`] as JSON has it.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    plugin: String,
    field: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unit: Option<String>,
}

/// Why a [`PluginField`] is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PluginFieldError {
    #[error("a plugin field names its plugin by the id of its manifest, a lower-case UUID")]
    Plugin,
    #[error("a plugin field and its unit are keys of 1 to 32 characters a-z, 0-9 and _")]
    Key,
}

impl PluginField {
    /// The field `field` of the plugin `plugin`, in `unit` when it has units.
    ///
    /// # Errors
    ///
    /// The id or a key is not one a plugin can have.
    pub fn new(plugin: &str, field: &str, unit: Option<&str>) -> Result<Self, PluginFieldError> {
        let hex = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f' | b'-');
        let key = |text: &str| {
            Short::new(
                text,
                |byte| matches!(byte, b'0'..=b'9' | b'a'..=b'z' | b'_'),
            )
            .ok_or(PluginFieldError::Key)
        };
        let dashes = [8, 13, 18, 23];
        let shaped = plugin.len() == ID_CHARS
            && plugin
                .bytes()
                .enumerate()
                .all(|(at, byte)| (byte == b'-') == dashes.contains(&at));
        Ok(Self {
            plugin: Short::new(plugin, hex)
                .filter(|_| shaped)
                .ok_or(PluginFieldError::Plugin)?,
            field: key(field)?,
            unit: unit.map(key).transpose()?,
        })
    }

    /// The plugin's id.
    #[must_use]
    pub fn plugin(&self) -> &str {
        self.plugin.as_str()
    }

    /// The field's key.
    #[must_use]
    pub fn field(&self) -> &str {
        self.field.as_str()
    }

    /// The unit's key; `None` for a field without units, or for its first unit.
    #[must_use]
    pub fn unit(&self) -> Option<&str> {
        self.unit.as_ref().map(Short::as_str)
    }
}

impl TryFrom<Written> for PluginField {
    type Error = PluginFieldError;

    fn try_from(written: Written) -> Result<Self, Self::Error> {
        Self::new(&written.plugin, &written.field, written.unit.as_deref())
    }
}

impl From<PluginField> for Written {
    fn from(field: PluginField) -> Self {
        Self {
            plugin: field.plugin().to_owned(),
            field: field.field().to_owned(),
            unit: field.unit().map(str::to_owned),
        }
    }
}

#[cfg(test)]
#[path = "plugin_field_tests.rs"]
mod tests;
