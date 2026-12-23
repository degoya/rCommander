//! The connections of connection plugins (RC-130-09, migration 0036): what a person entered in the
//! form, whether they approved the address, and the values of the plugin's secret slots, sealed by
//! the caller as an inventory source's are (`inventory.rs`). Which addresses are allowed at all is
//! the plugin host's to judge, which fields a form has the manifest's.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sqlx::{Connection as _, SqliteConnection};

use crate::{
    Db, DbError,
    connections::FolderId,
    inventory::{MAX_SOURCE_ADDRESS_CHARS, MAX_SOURCE_NAME_CHARS, valid_slot},
    secret_slot::{self, SecretTable},
};

/// The table of a connection's secrets; the first part of their associated data.
pub const PLUGIN_CONNECTION_SECRETS_TABLE: &str = "plugin_connection_secrets";
/// The column that holds one's ciphertext.
pub const PLUGIN_CONNECTION_SECRET_COLUMN: &str = "value_enc";
/// The most fields stored, and the longest value of one.
pub const MAX_CONNECTION_FIELDS: usize = 16;
pub const MAX_FIELD_CHARS: usize = 1024;
/// The longest signing key stored.
const MAX_KEY_CHARS: usize = 256;

/// A plugin connection's id. Never reused once deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PluginConnectionId(pub i64);

impl std::fmt::Display for PluginConnectionId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

/// One connection, without a secret: which slots hold a value is all it says of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginConnection {
    pub id: PluginConnectionId,
    /// The folder of the connection manager it lies in; `None` at the root.
    pub folder_id: Option<FolderId>,
    pub name: String,
    /// The plugin's id (a UUIDv7).
    pub plugin_id: String,
    /// The public key the plugin was signed with when the address was entered.
    pub plugin_key: String,
    /// The only address the plugin's `http` reaches.
    pub address: String,
    /// The form's own fields by key.
    pub fields: BTreeMap<String, String>,
    /// Whether the person approved the address; without it nothing is sent.
    pub approved: bool,
    /// The slots a value is stored for, by name.
    pub slots: Vec<String>,
}

/// The ciphertext of one slot.
#[derive(Clone, PartialEq, Eq)]
pub struct SealedSlot {
    pub slot: String,
    /// The row's id, the last part of the ciphertext's associated data.
    pub row: i64,
    pub value: Vec<u8>,
}

/// A new connection, or the new values of one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginConnectionDraft {
    pub folder_id: Option<FolderId>,
    pub name: String,
    pub plugin_id: String,
    pub plugin_key: String,
    pub address: String,
    pub fields: BTreeMap<String, String>,
    /// The person approves the address as it stands in this draft.
    pub approved: bool,
}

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

type Row = (
    i64,
    Option<i64>,
    String,
    String,
    String,
    String,
    String,
    bool,
);

/// `SELECT <every column> FROM plugin_connections <tail>`, as one static string.
macro_rules! select_connections {
    ($tail:literal) => {
        concat!(
            "SELECT id, folder_id, name, plugin_id, plugin_key, address, fields, \
             approved_at IS NOT NULL FROM plugin_connections ",
            $tail
        )
    };
}

impl Db {
    /// Every plugin connection, by name.
    ///
    /// # Errors
    ///
    /// The read fails.
    pub async fn plugin_connections(&self) -> PluginConnectionResult<Vec<PluginConnection>> {
        let mut reader = self.readers().acquire().await?;
        let mut tx = reader.begin().await?;
        let rows: Vec<Row> =
            sqlx::query_as(select_connections!("ORDER BY name COLLATE NOCASE, id"))
                .fetch_all(&mut *tx)
                .await?;
        let slots: Vec<(i64, String)> = sqlx::query_as(
            "SELECT connection_id, slot FROM plugin_connection_secrets ORDER BY slot",
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut own: BTreeMap<i64, Vec<String>> = BTreeMap::new();
        for (connection, slot) in slots {
            own.entry(connection).or_default().push(slot);
        }
        Ok(rows
            .into_iter()
            .map(|row| {
                let slots = own.remove(&row.0).unwrap_or_default();
                from_row(row, slots)
            })
            .collect())
    }

    /// Connection `id`.
    ///
    /// # Errors
    ///
    /// [`PluginConnectionError::NotFound`], or the read fails.
    pub async fn plugin_connection(
        &self,
        id: PluginConnectionId,
    ) -> PluginConnectionResult<PluginConnection> {
        let mut reader = self.readers().acquire().await?;
        let mut tx = reader.begin().await?;
        read(&mut tx, id).await
    }

    /// Adds a connection.
    ///
    /// # Errors
    ///
    /// A field of the draft refused, the folder gone, the name taken, or the write fails.
    pub async fn create_plugin_connection(
        &self,
        draft: &PluginConnectionDraft,
    ) -> PluginConnectionResult<PluginConnectionId> {
        let draft = checked(draft)?;
        let mut writer = self.writer().await;
        let done = sqlx::query(
            "INSERT INTO plugin_connections \
             (folder_id, name, plugin_id, plugin_key, address, fields, approved_at) \
             VALUES (?, ?, ?, ?, ?, ?, CASE WHEN ? THEN strftime('%Y-%m-%dT%H:%M:%fZ', 'now') END)",
        )
        .bind(draft.folder_id.map(|folder| folder.0))
        .bind(&draft.name)
        .bind(&draft.plugin_id)
        .bind(&draft.plugin_key)
        .bind(&draft.address)
        .bind(fields_json(&draft.fields)?)
        .bind(draft.approved)
        .execute(&mut *writer)
        .await
        .map_err(|error| refused(error, &draft.name))?;
        Ok(PluginConnectionId(done.last_insert_rowid()))
    }

    /// Changes a connection. A changed address or signing key drops the stored secrets in the same
    /// transaction - they were given for the old one. The connection keeps its plugin: another one
    /// is refused.
    ///
    /// # Errors
    ///
    /// As [`Db::create_plugin_connection`], and [`PluginConnectionError::NotFound`].
    pub async fn update_plugin_connection(
        &self,
        id: PluginConnectionId,
        draft: &PluginConnectionDraft,
    ) -> PluginConnectionResult<()> {
        let draft = checked(draft)?;
        let mut writer = self.writer().await;
        let mut tx = writer.begin_with("BEGIN IMMEDIATE").await?;
        let current = read(&mut tx, id).await?;
        if current.plugin_id != draft.plugin_id {
            return Err(PluginConnectionError::PluginInvalid);
        }
        sqlx::query(
            "UPDATE plugin_connections SET folder_id = ?, name = ?, plugin_key = ?, address = ?, \
             fields = ?, \
             approved_at = CASE WHEN ? THEN strftime('%Y-%m-%dT%H:%M:%fZ', 'now') END, \
             updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?",
        )
        .bind(draft.folder_id.map(|folder| folder.0))
        .bind(&draft.name)
        .bind(&draft.plugin_key)
        .bind(&draft.address)
        .bind(fields_json(&draft.fields)?)
        .bind(draft.approved)
        .bind(id.0)
        .execute(&mut *tx)
        .await
        .map_err(|error| refused(error, &draft.name))?;
        if current.address != draft.address || current.plugin_key != draft.plugin_key {
            sqlx::query("DELETE FROM plugin_connection_secrets WHERE connection_id = ?")
                .bind(id.0)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Removes a connection with its secrets.
    ///
    /// # Errors
    ///
    /// [`PluginConnectionError::NotFound`], or the write fails.
    pub async fn delete_plugin_connection(
        &self,
        id: PluginConnectionId,
    ) -> PluginConnectionResult<()> {
        let mut writer = self.writer().await;
        let done = sqlx::query("DELETE FROM plugin_connections WHERE id = ?")
            .bind(id.0)
            .execute(&mut *writer)
            .await?;
        if done.rows_affected() == 0 {
            return Err(PluginConnectionError::NotFound { id });
        }
        Ok(())
    }

    /// Connection `id` with every value stored for it, read as one: each was entered for the address
    /// and the signing key beside it.
    ///
    /// # Errors
    ///
    /// [`PluginConnectionError::NotFound`], or the read fails.
    pub async fn plugin_connection_sealed(
        &self,
        id: PluginConnectionId,
    ) -> PluginConnectionResult<(PluginConnection, Vec<SealedSlot>)> {
        let mut reader = self.readers().acquire().await?;
        let mut tx = reader.begin().await?;
        let connection = read(&mut tx, id).await?;
        let values: Vec<(String, i64, Vec<u8>)> = sqlx::query_as(
            "SELECT slot, id, value_enc FROM plugin_connection_secrets \
             WHERE connection_id = ? ORDER BY slot",
        )
        .bind(id.0)
        .fetch_all(&mut *tx)
        .await?;
        let sealed = |(slot, row, value)| SealedSlot { slot, row, value };
        Ok((connection, values.into_iter().map(sealed).collect()))
    }

    /// Removes the value of `slot` of connection `id`; whether there was one.
    ///
    /// # Errors
    ///
    /// The write fails.
    pub async fn delete_plugin_connection_secret(
        &self,
        id: PluginConnectionId,
        slot: &str,
    ) -> PluginConnectionResult<bool> {
        let mut writer = self.writer().await;
        let done = sqlx::query(
            "DELETE FROM plugin_connection_secrets WHERE connection_id = ? AND slot = ?",
        )
        .bind(id.0)
        .bind(slot)
        .execute(&mut *writer)
        .await?;
        Ok(done.rows_affected() > 0)
    }

    /// Stores the value of `slot` that was entered for `address` of connection `id`, replacing one
    /// stored before. `seal` gets the row id for the associated data and answers the ciphertext;
    /// when it fails nothing is written and its error comes back inside `Ok`.
    ///
    /// # Errors
    ///
    /// The connection missing, [`PluginConnectionError::AddressInvalid`] when it has another
    /// address meanwhile, the slot not a slot name, [`DbError::VaultChanged`] when the vault key
    /// this process holds is no longer the vault's, or the write fails.
    pub async fn store_plugin_connection_secret<E>(
        &self,
        id: PluginConnectionId,
        address: &str,
        slot: &str,
        seal: impl FnOnce(&str) -> Result<Vec<u8>, E>,
    ) -> PluginConnectionResult<Result<(), E>> {
        if !valid_slot(slot) {
            return Err(PluginConnectionError::SlotInvalid);
        }
        let mut writer = self.writer().await;
        let mut tx = writer.begin_with("BEGIN IMMEDIATE").await?;
        if read(&mut tx, id).await?.address != address.trim() {
            return Err(PluginConnectionError::AddressInvalid);
        }
        self.check_vault_key(&mut tx).await?;
        let sealed =
            secret_slot::seal_into_row(&mut tx, SecretTable::PluginConnection, id.0, slot, seal)
                .await?;
        if let Err(error) = sealed {
            return Ok(Err(error));
        }
        tx.commit().await?;
        Ok(Ok(()))
    }
}

fn from_row(row: Row, slots: Vec<String>) -> PluginConnection {
    let (id, folder_id, name, plugin_id, plugin_key, address, fields, approved) = row;
    PluginConnection {
        id: PluginConnectionId(id),
        folder_id: folder_id.map(FolderId),
        name,
        plugin_id,
        plugin_key,
        address,
        // Written by `fields_json` alone; a file changed by hand shows an empty form.
        fields: serde_json::from_str(&fields).unwrap_or_default(),
        approved,
        slots,
    }
}

/// Connection `id`, read inside `connection`.
async fn read(
    connection: &mut SqliteConnection,
    id: PluginConnectionId,
) -> PluginConnectionResult<PluginConnection> {
    let row: Option<Row> = sqlx::query_as(select_connections!("WHERE id = ?"))
        .bind(id.0)
        .fetch_optional(&mut *connection)
        .await?;
    let row = row.ok_or(PluginConnectionError::NotFound { id })?;
    let slots: Vec<String> = sqlx::query_scalar(
        "SELECT slot FROM plugin_connection_secrets WHERE connection_id = ? ORDER BY slot",
    )
    .bind(id.0)
    .fetch_all(&mut *connection)
    .await?;
    Ok(from_row(row, slots))
}

fn fields_json(fields: &BTreeMap<String, String>) -> PluginConnectionResult<String> {
    serde_json::to_string(fields).map_err(|_| PluginConnectionError::FieldInvalid)
}

/// The draft's values, trimmed and checked.
fn checked(draft: &PluginConnectionDraft) -> PluginConnectionResult<PluginConnectionDraft> {
    let line = |text: &str, most: usize| {
        text.chars().count() <= most && !text.chars().any(char::is_control)
    };
    let name = draft.name.trim();
    if name.is_empty() || !line(name, MAX_SOURCE_NAME_CHARS) {
        return Err(PluginConnectionError::NameInvalid);
    }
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
fn refused(error: sqlx::Error, name: &str) -> PluginConnectionError {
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

#[cfg(test)]
#[path = "plugin_connections_tests.rs"]
mod tests;
