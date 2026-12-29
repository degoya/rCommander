//! The database's part of opening the vault through the system's keychain (RC-130-104): the sealed
//! half, the keychain entries still to be deleted, and how often a vault locked.
//!
//! The half goes with whatever makes it worthless, in the same transaction: a new master password,
//! the vault's removal ([`forget`] in `vault.rs`), switching it off. Its entry's name moves to the
//! leftovers there, so no crash and no failure of the keychain forgets it.

use sqlx::{Connection as _, SqliteConnection};

use crate::{Db, DbError, Result, vault::checkpoint};

/// Entries a restore carried over from the database it replaced, as JSON: a setting, because the
/// restored database may be older than the leftovers' table. Taken in at the next start
/// ([`Db::adopt_system_leftovers`]).
const CARRIED_KEY: &str = "vault.system_leftovers";

/// The half in the database: the vault's key encrypted under the key in the keychain's `entry`.
#[derive(Clone, PartialEq, Eq)]
pub struct SystemSeal {
    /// The random id that names the keychain's entry.
    pub entry: String,
    /// `vault_meta.salt` as it was sealed.
    pub salt: Vec<u8>,
    pub sealed: Vec<u8>,
}

impl std::fmt::Debug for SystemSeal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SystemSeal([redacted])")
    }
}

impl Db {
    /// The sealed half; `None` while opening through the system is off.
    ///
    /// # Errors
    ///
    /// The query fails.
    pub async fn system_seal(&self) -> Result<Option<SystemSeal>> {
        let row: Option<(String, Vec<u8>, Vec<u8>)> =
            sqlx::query_as("SELECT entry, salt, sealed FROM vault_system_unlock WHERE id = 1")
                .fetch_optional(self.readers())
                .await?;
        Ok(row.map(|(entry, salt, sealed)| SystemSeal {
            entry,
            salt,
            sealed,
        }))
    }

    /// Notes the keychain's `entry` before it is written, as one to delete in two minutes: it stays
    /// noted unless [`Db::store_system_seal`] takes it into use. No other window deletes it while
    /// this one still writes.
    ///
    /// # Errors
    ///
    /// The write fails.
    pub async fn note_system_entry(&self, entry: &str) -> Result<()> {
        let mut writer = self.writer().await;
        sqlx::query(
            "INSERT INTO vault_system_leftovers (entry, due_at) \
             VALUES (?, strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+2 minutes')) ON CONFLICT DO NOTHING",
        )
        .bind(entry)
        .execute(&mut *writer)
        .await?;
        Ok(())
    }

    /// The noted `entry` came to nothing: it is due now.
    ///
    /// # Errors
    ///
    /// The write fails.
    pub async fn system_entry_due(&self, entry: &str) -> Result<()> {
        let mut writer = self.writer().await;
        sqlx::query(
            "UPDATE vault_system_leftovers SET due_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
             WHERE entry = ?",
        )
        .bind(entry)
        .execute(&mut *writer)
        .await?;
        Ok(())
    }

    /// Takes in the entries a restore carried over.
    ///
    /// # Errors
    ///
    /// The write fails.
    pub async fn adopt_system_leftovers(&self) -> Result<()> {
        let mut writer = self.writer().await;
        let mut tx = writer.begin_with("BEGIN IMMEDIATE").await?;
        let carried: Option<String> =
            sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
                .bind(CARRIED_KEY)
                .fetch_optional(&mut *tx)
                .await?;
        let Some(carried) = carried else {
            return Ok(());
        };
        let entries: Vec<String> = serde_json::from_str(&carried).unwrap_or_default();
        for entry in entries.iter().filter(|entry| entry.len() == 32) {
            sqlx::query(
                "INSERT INTO vault_system_leftovers (entry) VALUES (?) ON CONFLICT DO NOTHING",
            )
            .bind(entry)
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query("DELETE FROM settings WHERE key = ?")
            .bind(CARRIED_KEY)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Stores `seal` in place of any before it, whose entry becomes a leftover; its own entry is
    /// none any more.
    ///
    /// # Errors
    ///
    /// [`DbError::VaultChanged`] when the master password changed since it was sealed, or the
    /// write fails; nothing changed then.
    pub async fn store_system_seal(&self, seal: &SystemSeal) -> Result<()> {
        let mut writer = self.writer().await;
        let mut tx = writer.begin_with("BEGIN IMMEDIATE").await?;
        let salt: Option<Vec<u8>> = sqlx::query_scalar("SELECT salt FROM vault_meta WHERE id = 1")
            .fetch_optional(&mut *tx)
            .await?;
        if salt.as_ref() != Some(&seal.salt) {
            return Err(DbError::VaultChanged);
        }
        forget(&mut tx).await?;
        sqlx::query(
            "INSERT INTO vault_system_unlock (id, entry, salt, sealed) VALUES (1, ?, ?, ?)",
        )
        .bind(seal.entry.clone())
        .bind(seal.salt.clone())
        .bind(seal.sealed.clone())
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM vault_system_leftovers WHERE entry = ?")
            .bind(seal.entry.clone())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Deletes the sealed half, out of the file and its WAL; its entry becomes a leftover.
    ///
    /// # Errors
    ///
    /// The write fails.
    pub async fn forget_system_seal(&self) -> Result<()> {
        let mut writer = self.writer().await;
        let mut tx = writer.begin_with("BEGIN IMMEDIATE").await?;
        forget(&mut tx).await?;
        tx.commit().await?;
        checkpoint(&mut writer).await;
        Ok(())
    }

    /// [`Db::forget_system_seal`], but only the half of `entry`: another window may have switched it
    /// on anew. Says whether it was there.
    ///
    /// # Errors
    ///
    /// The write fails.
    pub async fn forget_system_seal_of(&self, entry: &str) -> Result<bool> {
        let mut writer = self.writer().await;
        let mut tx = writer.begin_with("BEGIN IMMEDIATE").await?;
        let current: Option<String> =
            sqlx::query_scalar("SELECT entry FROM vault_system_unlock WHERE id = 1")
                .fetch_optional(&mut *tx)
                .await?;
        if current.as_deref() != Some(entry) {
            return Ok(false);
        }
        forget(&mut tx).await?;
        tx.commit().await?;
        checkpoint(&mut writer).await;
        Ok(true)
    }

    /// The keychain entries that are due to be deleted.
    ///
    /// # Errors
    ///
    /// The query fails.
    pub async fn system_leftovers(&self) -> Result<Vec<String>> {
        Ok(sqlx::query_scalar(
            "SELECT entry FROM vault_system_leftovers \
                 WHERE due_at <= strftime('%Y-%m-%dT%H:%M:%fZ', 'now') ORDER BY entry",
        )
        .fetch_all(self.readers())
        .await?)
    }

    /// The keychain has no `entry` any more.
    ///
    /// # Errors
    ///
    /// The write fails.
    pub async fn system_entry_gone(&self, entry: &str) -> Result<()> {
        let mut writer = self.writer().await;
        sqlx::query("DELETE FROM vault_system_leftovers WHERE entry = ?")
            .bind(entry)
            .execute(&mut *writer)
            .await?;
        Ok(())
    }

    /// Counts one lock of a vault of this database.
    ///
    /// # Errors
    ///
    /// The write fails.
    pub async fn count_vault_lock(&self) -> Result<()> {
        let mut writer = self.writer().await;
        sqlx::query("UPDATE vault_locks SET locks = locks + 1 WHERE id = 1")
            .execute(&mut *writer)
            .await?;
        Ok(())
    }

    /// How often a vault of this database locked, in any process.
    ///
    /// # Errors
    ///
    /// The query fails.
    pub async fn vault_locks(&self) -> Result<i64> {
        Ok(
            sqlx::query_scalar("SELECT locks FROM vault_locks WHERE id = 1")
                .fetch_one(self.readers())
                .await?,
        )
    }
}

/// Deletes the sealed half within the caller's transaction; its entry becomes a leftover.
pub(crate) async fn forget(connection: &mut SqliteConnection) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO vault_system_leftovers (entry) SELECT entry FROM vault_system_unlock \
         WHERE true ON CONFLICT (entry) DO UPDATE SET due_at = excluded.due_at",
    )
    .execute(&mut *connection)
    .await?;
    sqlx::query("DELETE FROM vault_system_unlock")
        .execute(&mut *connection)
        .await?;
    Ok(())
}

/// The keychain entries the database at `database` knows, in use or left over; none for one from
/// before the migration.
pub(crate) async fn known_entries(database: &std::path::Path) -> Result<Vec<String>, sqlx::Error> {
    let mut connection = apart(database).await?;
    let entries = if has_table(&mut connection).await? {
        sqlx::query_scalar(
            "SELECT entry FROM vault_system_unlock UNION SELECT entry FROM vault_system_leftovers",
        )
        .fetch_all(&mut connection)
        .await?
    } else {
        Vec::new()
    };
    connection.close().await?;
    Ok(entries)
}

/// Takes the sealed half and the entries' names out of the copy at `database`: they are the original's,
/// which goes on using them. A copy with nothing to take out is not written to.
pub(crate) async fn forget_copied(database: &std::path::Path) -> Result<(), sqlx::Error> {
    forget_restored(database, &[]).await
}

/// Takes the sealed half out of the database at `database`, a backup about to be restored or just
/// restored, before anything opens it. Its entries are not noted: they may be another profile's, still
/// in use. `carried` are the entries of the database it replaces, to be deleted at the next start. A
/// file with nothing to take out is not written to.
pub(crate) async fn forget_restored(
    database: &std::path::Path,
    carried: &[String],
) -> Result<(), sqlx::Error> {
    let mut connection = apart(database).await?;
    let known = has_table(&mut connection).await?
        && sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM vault_system_unlock) \
             OR EXISTS (SELECT 1 FROM vault_system_leftovers)",
        )
        .fetch_one(&mut connection)
        .await?;
    if known || !carried.is_empty() {
        let mut tx = connection.begin().await?;
        if known {
            for forget in [
                "DELETE FROM vault_system_unlock",
                "DELETE FROM vault_system_leftovers",
            ] {
                sqlx::query(forget).execute(&mut *tx).await?;
            }
        }
        if !carried.is_empty() {
            sqlx::query(
                "INSERT INTO settings (key, value) VALUES (?, ?) \
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            )
            .bind(CARRIED_KEY)
            .bind(serde_json::Value::from(carried).to_string())
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
    }
    connection.close().await
}

/// A connection of its own that overwrites what it deletes.
async fn apart(database: &std::path::Path) -> Result<SqliteConnection, sqlx::Error> {
    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(database)
        .pragma("secure_delete", "ON");
    SqliteConnection::connect_with(&options).await
}

async fn has_table(connection: &mut SqliteConnection) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE type = 'table' \
         AND name = 'vault_system_unlock')",
    )
    .fetch_one(connection)
    .await
}

#[cfg(test)]
#[path = "system_unlock_tests.rs"]
mod tests;
