//! Why a `plugin_connections.*` command failed; each with a stable code.

use rc_db::PluginConnectionError;

use crate::plugins::{PLUGIN_DISABLED, PLUGIN_MISSING};

/// A plugin connection's failure.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PluginConnectionsError {
    /// The database refused or failed; keeps the code of its [`PluginConnectionError`].
    #[error(transparent)]
    Store(#[from] PluginConnectionError),
    /// No installed connection plugin has the id.
    #[error("the connection plugin {plugin} is not installed")]
    PluginMissing { plugin: String },
    /// It is switched off, or all plugins are.
    #[error("the connection plugin {plugin} is switched off")]
    PluginDisabled { plugin: String },
    /// Not an address a plugin may be given.
    #[error("the address is not taken: {reason}")]
    AddressInvalid { reason: &'static str },
    /// The form's field `key` is not the manifest's, empty where it is needed, or no line of text.
    #[error("the field {key:?} is not taken: {reason}")]
    FieldInvalid { key: String, reason: &'static str },
    /// It is stored otherwise than its tree was made from: another window saved it.
    #[error("the connection was changed meanwhile")]
    Changed,
    /// The plugin is signed by another key than the person saw.
    #[error("the connection plugin {plugin} is signed by another key than the one shown")]
    OtherKey { plugin: String },
}

impl PluginConnectionsError {
    /// Every code of this enum's own variants; [`Self::Store`] carries one of
    /// [`PluginConnectionError::ALL_CODES`], which has the two on what was entered as well.
    pub const ALL_CODES: &[&str] = &[
        PLUGIN_MISSING,
        PLUGIN_DISABLED,
        "plugin_connection_address_invalid",
        "plugin_connection_field_invalid",
        "plugin_connection_changed",
        "plugin_connection_other_key",
    ];

    /// The stable code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Store(error) => error.code(),
            Self::PluginMissing { .. } => PLUGIN_MISSING,
            Self::PluginDisabled { .. } => PLUGIN_DISABLED,
            Self::AddressInvalid { .. } => "plugin_connection_address_invalid",
            Self::FieldInvalid { .. } => "plugin_connection_field_invalid",
            Self::Changed => "plugin_connection_changed",
            Self::OtherKey { .. } => "plugin_connection_other_key",
        }
    }
}

impl From<PluginConnectionsError> for crate::EngineError {
    fn from(error: PluginConnectionsError) -> Self {
        Self::PluginConnection(error)
    }
}

impl From<PluginConnectionError> for crate::EngineError {
    fn from(error: PluginConnectionError) -> Self {
        Self::PluginConnection(PluginConnectionsError::Store(error))
    }
}
