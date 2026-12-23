//! The access of a secret source at an address the person entered (RC-130-11, migration 0037):
//! the address, whether they approved it, and the values of the plugin's secret slots, sealed by
//! the caller as an inventory source's are (`inventory.rs`). Which addresses are allowed at all
//! is the engine's and the plugin host's to judge.

use sqlx::{Connection as _, SqliteConnection};

use crate::{
    Db, DbError,
    inventory::{MAX_SOURCE_ADDRESS_CHARS, valid_slot},
    secret_slot::{self, SecretTable},
};

/// The table of a source's access values; the first part of their associated data.
pub const SOURCE_ACCESS_SECRETS_TABLE: &str = "secret_source_access_secrets";
/// The column that holds one's ciphertext.
pub const SOURCE_ACCESS_SECRET_COLUMN: &str = "value_enc";
/// The longest signing key stored.
const MAX_KEY_CHARS: usize = 256;

/// What a person set up for one source, without a value: which slots hold one is all it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretSourceAccess {
    /// The plugin's id (a UUIDv7).
    pub plugin_id: String,
    /// The public key it was signed with when the address was entered.
    pub plugin_key: String,
    pub address: String,
    /// Whether the person approved the address; without it the source reaches nothing.
    pub approved: bool,
    /// The slots a value is stored for, by name.
    pub slots: Vec<String>,
}

/// One stored value of an access, sealed.
#[derive(Clone, sqlx::FromRow)]
pub struct SealedAccessValue {
    /// Its row, the last part of its associated data.
    pub id: i64,
    pub slot: String,
    pub value_enc: Vec<u8>,
}

/// A refused or failed change to a source's access.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SourceAccessError {
    #[error("no address was entered for this secret source")]
    NotFound,
    #[error("a plugin id, a key, an address or a slot name is not one")]
    Invalid,
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for SourceAccessError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}

/// The result of every call here.
pub type SourceAccessResult<T> = Result<T, SourceAccessError>;

type AccessRow = (i64, String, String, String, bool);

impl Db {
    /// The access of plugin `plugin_id`; `None` when no address was entered.
    ///
    /// # Errors
    ///
    /// The read fails.
    pub async fn secret_source_access(
        &self,
        plugin_id: &str,
    ) -> SourceAccessResult<Option<SecretSourceAccess>> {
        let mut reader = self.readers().acquire().await?;
        Ok(read_access(&mut reader, plugin_id)
            .await?
            .map(|(_, access)| access))
    }

    /// Stores the address of a source and whether the person approves it. A changed address or
    /// signing key drops the stored values in the same transaction - they were given for the old
    /// one - and with them the approval, unless the person approves the new one here.
    ///
    /// # Errors
    ///
    /// [`SourceAccessError::Invalid`], or the write fails.
    pub async fn save_secret_source_access(
        &self,
        plugin_id: &str,
        plugin_key: &str,
        address: &str,
        approved: bool,
    ) -> SourceAccessResult<()> {
        let address = address.trim();
        if !plugin_id_like(plugin_id)
            || plugin_key.is_empty()
            || plugin_key.chars().count() > MAX_KEY_CHARS
            || address.is_empty()
            || address.chars().count() > MAX_SOURCE_ADDRESS_CHARS
            || address
                .chars()
                .any(|letter| letter.is_control() || letter.is_whitespace())
        {
            return Err(SourceAccessError::Invalid);
        }
        let mut writer = self.writer().await;
        let mut tx = writer.begin_with("BEGIN IMMEDIATE").await?;
        if let Some((id, current)) = read_access(&mut tx, plugin_id).await?
            && (current.address != address || current.plugin_key != plugin_key)
        {
            sqlx::query("DELETE FROM secret_source_access_secrets WHERE access_id = ?")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("UPDATE secret_source_access SET approved_at = NULL WHERE id = ?")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query(
            "INSERT INTO secret_source_access (plugin_id, plugin_key, address, approved_at) \
             VALUES (?1, ?2, ?3, CASE WHEN ?4 THEN strftime('%Y-%m-%dT%H:%M:%fZ', 'now') END) \
             ON CONFLICT (plugin_id) DO UPDATE SET plugin_key = ?2, address = ?3, \
             approved_at = CASE WHEN ?4 THEN \
             coalesce(approved_at, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) END, \
             updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
        )
        .bind(plugin_id)
        .bind(plugin_key)
        .bind(address)
        .bind(approved)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Removes the access of `plugin_id` with its values; whether there was one.
    ///
    /// # Errors
    ///
    /// The write fails.
    pub async fn delete_secret_source_access(&self, plugin_id: &str) -> SourceAccessResult<bool> {
        let mut writer = self.writer().await;
        let done = sqlx::query("DELETE FROM secret_source_access WHERE plugin_id = ?")
            .bind(plugin_id)
            .execute(&mut *writer)
            .await?;
        Ok(done.rows_affected() > 0)
    }

    /// The access of `plugin_id` with its values, sealed, all of one moment: a change beside it
    /// never pairs one address with the values of another. `None` when no address was entered.
    ///
    /// # Errors
    ///
    /// The read fails.
    pub async fn sealed_secret_source_access(
        &self,
        plugin_id: &str,
    ) -> SourceAccessResult<Option<(SecretSourceAccess, Vec<SealedAccessValue>)>> {
        let mut reader = self.readers().begin().await?;
        let Some((id, access)) = read_access(&mut reader, plugin_id).await? else {
            return Ok(None);
        };
        let values = sqlx::query_as(
            "SELECT id, slot, value_enc FROM secret_source_access_secrets \
             WHERE access_id = ? ORDER BY slot",
        )
        .bind(id)
        .fetch_all(&mut *reader)
        .await?;
        reader.commit().await?;
        Ok(Some((access, values)))
    }

    /// Stores the value of `slot` for `address` of `plugin_id`, replacing one stored before.
    /// `seal` gets the row id for the associated data and answers the ciphertext; when it fails
    /// nothing is written and its error comes back inside `Ok`.
    ///
    /// # Errors
    ///
    /// [`SourceAccessError::NotFound`] when the source has no address or another one meanwhile,
    /// `Invalid` when the slot is not a slot name, [`DbError::VaultChanged`] when the vault key
    /// this process holds is no longer the vault's, or the write fails.
    pub async fn store_secret_source_access_secret<E>(
        &self,
        plugin_id: &str,
        address: &str,
        slot: &str,
        seal: impl FnOnce(&str) -> Result<Vec<u8>, E>,
    ) -> SourceAccessResult<Result<(), E>> {
        if !valid_slot(slot) {
            return Err(SourceAccessError::Invalid);
        }
        let mut writer = self.writer().await;
        let mut tx = writer.begin_with("BEGIN IMMEDIATE").await?;
        let id = match read_access(&mut tx, plugin_id).await? {
            Some((id, access)) if access.address == address.trim() => id,
            _ => return Err(SourceAccessError::NotFound),
        };
        self.check_vault_key(&mut tx).await?;
        let sealed =
            secret_slot::seal_into_row(&mut tx, SecretTable::SourceAccess, id, slot, seal).await?;
        if let Err(error) = sealed {
            return Ok(Err(error));
        }
        tx.commit().await?;
        Ok(Ok(()))
    }
}

/// A plugin's id as `plugins.id` holds it: 36 characters of a UUID.
fn plugin_id_like(id: &str) -> bool {
    id.len() == 36
        && id
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
}

async fn read_access(
    connection: &mut SqliteConnection,
    plugin_id: &str,
) -> SourceAccessResult<Option<(i64, SecretSourceAccess)>> {
    let row: Option<AccessRow> = sqlx::query_as(
        "SELECT id, plugin_id, plugin_key, address, approved_at IS NOT NULL \
         FROM secret_source_access WHERE plugin_id = ?",
    )
    .bind(plugin_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some((id, plugin_id, plugin_key, address, approved)) = row else {
        return Ok(None);
    };
    let slots: Vec<String> = sqlx::query_scalar(
        "SELECT slot FROM secret_source_access_secrets WHERE access_id = ? ORDER BY slot",
    )
    .bind(id)
    .fetch_all(&mut *connection)
    .await?;
    Ok(Some((
        id,
        SecretSourceAccess {
            plugin_id,
            plugin_key,
            address,
            approved,
            slots,
        },
    )))
}

#[cfg(test)]
#[path = "secret_source_access_tests.rs"]
mod tests;
