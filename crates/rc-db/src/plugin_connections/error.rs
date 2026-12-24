//! Why a change to the plugin connections was refused.

use super::PluginConnectionId;
use crate::DbError;

/// A refused or failed change to the plugin connections, each with a stable code.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PluginConnectionError {
    #[error("there is no plugin connection with id {id}")]
    NotFound { id: PluginConnectionId },
    #[error("a name must not be empty, longer than 255 characters or hold a control character")]
    NameInvalid,
    #[error("the name {name:?} is already taken in this folder")]
    NameTaken { name: String },
    #[error("the folder is gone")]
    FolderNotFound,
    #[error("the plugin id or its key is not a plugin's, or the connection is another plugin's")]
    PluginInvalid,
    #[error("the address is empty, too long or holds white space or a control character")]
    AddressInvalid,
    #[error("a field has no plain key, or a value that is too long or no line of text")]
    FieldInvalid,
    #[error("a slot is 1 to 32 of a-z, 0-9 and _")]
    SlotInvalid,
    #[error(transparent)]
    Db(#[from] DbError),
}

impl PluginConnectionError {
    /// Every code, in declaration order.
    pub const ALL_CODES: &[&str] = &[
        "plugin_connection_not_found",
        "name_invalid",
        "name_taken",
        "folder_not_found",
        "plugin_connection_plugin_invalid",
        "plugin_connection_address_invalid",
        "plugin_connection_field_invalid",
        "plugin_connection_slot_invalid",
        "database_error",
    ];

    /// The stable code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound { .. } => "plugin_connection_not_found",
            Self::NameInvalid => "name_invalid",
            Self::NameTaken { .. } => "name_taken",
            Self::FolderNotFound => "folder_not_found",
            Self::PluginInvalid => "plugin_connection_plugin_invalid",
            Self::AddressInvalid => "plugin_connection_address_invalid",
            Self::FieldInvalid => "plugin_connection_field_invalid",
            Self::SlotInvalid => "plugin_connection_slot_invalid",
            Self::Db(_) => "database_error",
        }
    }
}

impl From<sqlx::Error> for PluginConnectionError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}

/// The result of every call here.
pub type PluginConnectionResult<T> = Result<T, PluginConnectionError>;
