//! A named secret of an owner row, sealed for its own row (RC-120-32): a login script's secrets
//! (`login_script_secrets`), an inventory source's slots (`inventory_source_secrets`) and the access
//! of a secret source (`secret_source_access_secrets`, RC-130-11).
//!
//! The ciphertext's associated data ends in the row id (`<table>/value_enc/<id>`, built by the
//! caller's `seal` from the id it is handed here), so a new row is written first with an empty
//! value, sealed for its id and written again - all inside the caller's transaction, which the
//! caller commits only when the seal succeeded.

use sqlx::SqliteConnection;

/// Which table the secret lives in; every query is a literal per table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SecretTable {
    /// `login_script_secrets`: a label per script, unique ignoring ASCII case.
    LoginScript,
    /// `inventory_source_secrets`: a slot name per source.
    Inventory,
    /// `secret_source_access_secrets`: a slot name per source.
    SourceAccess,
    /// `plugin_connection_secrets`: a slot name per connection.
    PluginConnection,
}

impl SecretTable {
    /// The row of the owner `?` and the name `?`, with the name as stored.
    const fn find(self) -> &'static str {
        match self {
            Self::LoginScript => {
                "SELECT id, label FROM login_script_secrets \
                 WHERE script_id = ? AND label = ? COLLATE NOCASE"
            }
            Self::Inventory => {
                "SELECT id, slot FROM inventory_source_secrets WHERE source_id = ? AND slot = ?"
            }
            Self::SourceAccess => {
                "SELECT id, slot FROM secret_source_access_secrets \
                 WHERE access_id = ? AND slot = ?"
            }
            Self::PluginConnection => {
                "SELECT id, slot FROM plugin_connection_secrets \
                 WHERE connection_id = ? AND slot = ?"
            }
        }
    }

    /// A new row with an empty value until it is sealed, in the same transaction.
    const fn placeholder(self) -> &'static str {
        match self {
            Self::LoginScript => {
                "INSERT INTO login_script_secrets (script_id, label, value_enc) \
                 VALUES (?, ?, zeroblob(0))"
            }
            Self::Inventory => {
                "INSERT INTO inventory_source_secrets (source_id, slot, value_enc) \
                 VALUES (?, ?, zeroblob(0))"
            }
            Self::SourceAccess => {
                "INSERT INTO secret_source_access_secrets (access_id, slot, value_enc) \
                 VALUES (?, ?, zeroblob(0))"
            }
            Self::PluginConnection => {
                "INSERT INTO plugin_connection_secrets (connection_id, slot, value_enc) \
                 VALUES (?, ?, zeroblob(0))"
            }
        }
    }

    /// The sealed value of the row `?`.
    const fn seal(self) -> &'static str {
        match self {
            Self::LoginScript => {
                "UPDATE login_script_secrets SET value_enc = ?, \
                 updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?"
            }
            Self::Inventory => {
                "UPDATE inventory_source_secrets SET value_enc = ?, \
                 updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?"
            }
            Self::SourceAccess => {
                "UPDATE secret_source_access_secrets SET value_enc = ?, \
                 updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?"
            }
            Self::PluginConnection => {
                "UPDATE plugin_connection_secrets SET value_enc = ?, \
                 updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?"
            }
        }
    }
}

/// Stores the secret `name` of `owner` in `table`, replacing the value of the row it has, or
/// adding one. `seal` gets the row id (the last part of the associated data) and answers the
/// ciphertext; when it fails its error comes back inside `Ok` and the caller drops the
/// transaction, so nothing is written. The row id and the name as stored on success.
///
/// # Errors
///
/// A read or write fails.
pub(crate) async fn seal_into_row<E>(
    connection: &mut SqliteConnection,
    table: SecretTable,
    owner: i64,
    name: &str,
    seal: impl FnOnce(&str) -> Result<Vec<u8>, E>,
) -> sqlx::Result<Result<(i64, String), E>> {
    let existing: Option<(i64, String)> = sqlx::query_as(table.find())
        .bind(owner)
        .bind(name)
        .fetch_optional(&mut *connection)
        .await?;
    let (id, name) = match existing {
        Some(kept) => kept,
        None => {
            let done = sqlx::query(table.placeholder())
                .bind(owner)
                .bind(name)
                .execute(&mut *connection)
                .await?;
            (done.last_insert_rowid(), name.to_owned())
        }
    };
    let cipher = match seal(&id.to_string()) {
        Ok(cipher) => cipher,
        Err(error) => return Ok(Err(error)),
    };
    sqlx::query(table.seal())
        .bind(cipher)
        .bind(id)
        .execute(&mut *connection)
        .await?;
    Ok(Ok((id, name)))
}
