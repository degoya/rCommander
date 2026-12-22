//! The errors of the database.

use std::{io, path::PathBuf};

/// The result of every database call.
pub type Result<T, E = DbError> = std::result::Result<T, E>;

/// What went wrong with the database.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum DbError {
    /// The platform reports no data directory (no home directory).
    #[error("no data directory for rCommander on this system")]
    NoDataDir,
    /// The database's directory could not be created.
    #[error("create database directory {}: {source}", path.display())]
    CreateDir {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// The database file or one of SQLite's files beside it could not be created or made
    /// owner-only (RC-080-68).
    #[error("make {} owner-only: {source}", path.display())]
    Permissions {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// SQLite or the driver failed.
    #[error("database: {0}")]
    Sqlx(#[from] sqlx::Error),
    /// The database was written by a newer rCommander: it holds the migration `found`, this
    /// build knows none past `known` (RC-120-95). Nothing in it was changed.
    #[error(
        "the database was written by a newer rCommander (schema {found}, this version knows {known})"
    )]
    Newer { found: i64, known: i64 },
    /// A migration failed or the applied ones do not match this build.
    #[error("database migration: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    /// A setting's value could not be encoded, or the stored JSON does not fit the type asked.
    #[error("setting {key}: {source}")]
    Json {
        key: String,
        #[source]
        source: serde_json::Error,
    },
    /// A table or column name that is not a plain SQL identifier.
    #[error("not a plain SQL identifier: {name:?}")]
    BadIdentifier { name: String },
    /// The vault's row is missing where a vault was expected.
    #[error("no vault exists in this database")]
    NoVault,
    /// A secret write under a key whose salt is no longer the vault's: another process changed
    /// the master password (or removed and re-created the vault) since this one unlocked.
    #[error("the vault's master password was changed since this key was derived")]
    VaultChanged,
}

impl DbError {
    /// Whether a write failed on a unique constraint: a name another row has.
    #[must_use]
    pub fn is_unique_violation(&self) -> bool {
        matches!(self, Self::Sqlx(sqlx::Error::Database(error)) if error.is_unique_violation())
    }
}
