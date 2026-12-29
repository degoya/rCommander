//! rCommander's SQLite database (`rcommander.db`): the migrations, the settings, the connection
//! tree and each connection's SSH session settings (`session_prefs.rs`), the SSH host keys a
//! person trusted (`known_hosts`) and those a `known_hosts` file revoked
//! (`revoked_host_keys.rs`), the error log, the multi-rename undo log (`rename_log`), the
//! vault's metadata and its encrypted columns (`secrets.rs`), the login scripts
//! (`login_scripts.rs`), the panels' folder tabs with their history (`tabs.rs`), the directory
//! hotlist (`hotlist.rs`), the FTPS certificates a person trusted (`tls_certificates.rs`), the
//! transfer jobs that have not ended, to resume after a restart (`transfer_jobs.rs`), the
//! transfer lists a person saved (`saved_queues.rs`), the own colour themes (`themes.rs`), the
//! workspaces (`workspaces.rs`), the column sets of the file list (`column_sets.rs`), the own
//! commands with the Start menu (`user_commands.rs`, `start_menu.rs`) and the button bars
//! (`button_bars.rs`).
//!
//! Writes are serialized: one dedicated connection behind a mutex does every write, and a small
//! pool serves reads. SQLite allows one writer at a time anyway; taking turns in the process
//! instead of in the file means a write waits on the mutex rather than failing with
//! `SQLITE_BUSY`, and a multi-statement write later holds the lock for its whole transaction.
//! `busy_timeout` still covers a second process on the same file (the GUI and a headless
//! `rcommander mcp`). In WAL mode readers never wait for the writer.
//!
//! Queries are runtime queries (`sqlx::query`), never the `query!` macros. Migrations live in
//! `migrations/` and never change once applied: `migrations.sha384` pins every file, and
//! `tests/db/migration_checksums.rs` fails when one changes or arrives without a pin
//! (`scripts/migration-pin.sh`).
//!
//! The file holds durable state only (RC-010-11). A table that grows with use is listed in
//! [`RETAINED_TABLES`] and kept within a row and an age limit by [`Db::prune`]; every other
//! table is in [`DURABLE_TABLES`] with its reason. The file is opened with
//! `auto_vacuum = INCREMENTAL`, so what the sweep deletes goes back to the file system.
//!
//! Every connection runs with `secure_delete`: what a write replaces or deletes is overwritten
//! with zeros in the file, not only unlinked - above all the ciphertexts, salt and verifier a
//! change of the master password replaces (RC-080-11), which with the old password would still
//! open.
//!
//! A backup ([`Db::backup_to`], [`backup_file`]) is one consistent SQLite file written with
//! `VACUUM INTO` while the program runs; a restore ([`Db::restore_from`]) is checked, staged
//! beside the database and swapped in before the next open ([`apply_pending_restore`]).

mod backup;
mod button_bars;
mod column_sets;
pub mod connections;
mod diagnostics;
mod dir_frequent;
mod error;
mod error_log;
mod hotlist;
pub mod inventory;
mod known_hosts;
mod location;
pub mod login_scripts;
mod mcp_audit_log;
mod plugin_connections;
mod plugins;
mod private_dir;
mod recover;
pub mod redact;
mod rename_log;
mod reorder;
mod restore;
mod retention;
mod revoked_host_keys;
mod root_files;
mod saved_queues;
mod secret_slot;
mod secret_source_access;
mod secret_sources;
mod secrets;
mod session_prefs;
mod settings;
mod start_menu;
mod system_unlock;
mod tabs;
mod themes;
mod tls_certificates;
mod transfer_jobs;
mod tree;
mod user_commands;
mod vault;
mod workspaces;

use std::{
    path::Path,
    path::PathBuf,
    str::FromStr,
    sync::{Arc, Mutex as SyncMutex},
    time::Duration,
};

use sqlx::{
    Connection, SqliteConnection, SqlitePool,
    migrate::Migrator,
    sqlite::{
        SqliteAutoVacuum, SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions,
        SqliteSynchronous,
    },
};
use tokio::sync::{Mutex, MutexGuard};

use private_dir::Modes;

pub use backup::{
    BACKUP_DIR, BackupError, BackupReport, KEEP_RANGE as BACKUP_KEEP_RANGE, backup_file,
    backup_file_name, is_database_file_name, prune_backups, write_private_file,
};
pub use button_bars::{
    ButtonBarStoreError, MAX_BUTTON_BAR_NAME, MAX_BUTTON_BAR_SPEC, MAX_BUTTON_BARS, StoredButtonBar,
};
pub use column_sets::StoredColumnSet;
pub use diagnostics::{SWEEP_INTERVAL, install_diagnostics, install_diagnostics_with};
pub use dir_frequent::{FREQUENT_HALF_LIFE_SECS, FrequentDir, decayed as frequent_decayed};
pub use error::{DbError, Result};
pub use error_log::{ERROR_LOG_MAX_PAGE, ERROR_LOG_PAGE, ErrorLogEntry, ErrorLogQuery, LogLevel};
pub use hotlist::{
    HOTLIST_MAX_DEPTH, HOTLIST_MAX_NAME, HotlistError, HotlistItem, HotlistPatch, NewHotlistItem,
};
pub use known_hosts::{HASHED_PREFIX, KnownHost, KnownHostSource, KnownHostsImport, NewKnownHost};
pub use location::{DataLocation, LocationCell, data_dir, is_portable, location, set_location};
pub use mcp_audit_log::{
    MCP_AUDIT_ARGUMENTS_MAX_BYTES, MCP_AUDIT_MAX_PAGE, MCP_AUDIT_MAX_SESSIONS,
    MCP_AUDIT_NAME_MAX_BYTES, McpAuditEntry, NewMcpAuditEntry, cut_to_bytes,
};
pub use plugin_connections::{
    MAX_CONNECTION_FIELDS, MAX_FIELD_CHARS, PLUGIN_CONNECTION_SECRET_COLUMN,
    PLUGIN_CONNECTION_SECRETS_TABLE, PluginConnection, PluginConnectionDraft,
    PluginConnectionError, PluginConnectionId, PluginConnectionResult, SealedSlot,
};
pub use plugins::{
    NewPluginExecution, PLUGIN_EXECUTIONS_MAX_PAGE, PluginExecution, PluginExecutionSummary,
    StoredPlugin, StoredPluginKey,
};
pub use rename_log::{LoggedStep, RenameRun};
pub use restore::{
    BackupInfo, RESTORE_DIGEST_KEY, RestoreReport, apply_pending_restore, is_rcommander_database,
    looks_like_rcommander_database, rejected_restore_path, restore_interrupted, restore_pending,
    staged_restore_path,
};
pub use retention::{
    CheckedLimits, DURABLE_TABLES, PRUNE_BATCH, PruneReport, RETAINED_TABLES, RetainedTable,
    RetentionError, RetentionLimits, RetentionSettings, RetentionStatus, retained_table,
};
pub use revoked_host_keys::{NewRevokedHostKey, RevokedHostKey};
pub use root_files::RootFiles;
pub use saved_queues::SavedQueue;
pub use secret_source_access::{
    SOURCE_ACCESS_SECRET_COLUMN, SOURCE_ACCESS_SECRETS_TABLE, SealedAccessValue,
    SecretSourceAccess, SourceAccessError, SourceAccessResult,
};
pub use secret_sources::{MAX_SOURCE_ENTRY_ID_CHARS, MAX_SOURCE_LABEL_CHARS, SecretSourceRef};
pub use secrets::{
    CREDENTIALS_TABLE, CertificateValidity, KeyCertificate, PROXIES_TABLE, SECRETS_ROW_ID,
    SECRETS_TABLE, SecretFlags, SecretKind, SecretOwner, StoredKey,
};
pub use session_prefs::StoredSessionPrefs;
pub use start_menu::{
    MAX_START_MENU_ITEMS, START_MENU_MAX_DEPTH, StartMenuRecord, StoredStartMenuItem,
};
pub use system_unlock::SystemSeal;
pub use tabs::{StoredTab, StoredVisit};
pub use themes::StoredTheme;
pub use tls_certificates::{NewTrustedCertificate, TrustedCertificate};
pub use transfer_jobs::StoredTransfer;
pub use user_commands::{
    CommandFields, MAX_USER_COMMAND_FIELD, MAX_USER_COMMANDS, StoredUserCommand, UserCommandRecord,
    UserCommandStoreError,
};
pub use vault::{RekeyError, SECRET_COLUMNS, SecretColumn, VaultMeta, VaultRemoval};
pub use workspaces::{StoredWorkspace, WorkspacePatch};

/// The database file name inside the data directory.
pub const DB_FILE: &str = "rcommander.db";

/// How long a statement waits for another process's lock before it fails.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Connections that serve reads.
const READERS: u32 = 4;

/// `PRAGMA auto_vacuum` of a file that gives freed pages back on `incremental_vacuum`.
const AUTO_VACUUM_INCREMENTAL: i64 = 2;

/// The migrations this build carries, compiled in from `migrations/`.
static MIGRATOR: Migrator = sqlx::migrate!();

/// The database: a reader pool and the one writer connection. Cheap to clone; clones share both.
#[derive(Clone)]
pub struct Db {
    readers: SqlitePool,
    writer: Arc<Mutex<SqliteConnection>>,
    /// The file; `None` in memory.
    path: Option<Arc<Path>>,
    /// The salt of the vault key this process holds, while it holds one: every write of a
    /// secret column checks it against `vault_meta` in its transaction (`vault.rs`).
    vault_key: Arc<SyncMutex<Option<Vec<u8>>>>,
}

/// Brings the database up to this build; one a newer build migrated further is
/// [`DbError::Newer`] and stays as it is.
async fn migrate(writer: &mut SqliteConnection) -> Result<()> {
    let Err(error) = MIGRATOR.run(&mut *writer).await else {
        return Ok(());
    };
    let known = MIGRATOR.iter().map(|m| m.version).max().unwrap_or(0);
    if let sqlx::migrate::MigrateError::VersionMissing(_) = error {
        let found: Option<i64> = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations")
            .fetch_one(&mut *writer)
            .await?;
        if let Some(found) = found.filter(|found| *found > known) {
            return Err(DbError::Newer { found, known });
        }
    }
    Err(error.into())
}

impl Db {
    /// Opens (or creates) the database file at `path`, creating its directory - owner-only on
    /// Unix, and the platform's data folder made so when it is there already (RC-080-42) - and
    /// applies every pending migration. On Unix the file and SQLite's files beside it are
    /// owner-only too (`0600`, RC-080-68). In a portable copy's folder the modes are only tried:
    /// a file system without them is a warning in the error log, not a failure (RC-100-95).
    ///
    /// # Errors
    ///
    /// The directory cannot be created, the file cannot be made owner-only or opened, or a
    /// migration fails.
    pub async fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let location = location().ok();
        let data_dir = location.as_ref().map(DataLocation::dir);
        // A portable copy's folder may be on a stick whose file system keeps no Unix modes
        // (RC-100-95): there they are tried, and a failure is a warning in the error log.
        let modes = match &location {
            Some(DataLocation::Portable(dir)) if path.parent() == Some(dir.as_path()) => {
                Modes::BestEffort
            }
            _ => Modes::Enforced,
        };
        let mut kept = true;
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            kept = private_dir::create_private_dir(parent, data_dir, modes)
                .await
                .map_err(|source| DbError::CreateDir {
                    path: parent.to_path_buf(),
                    source,
                })?;
        }
        kept &= private_dir::secure_database_files(path, modes)
            .await
            .map_err(|source| DbError::Permissions {
                path: path.to_path_buf(),
                source,
            })?;
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal);
        let db = Self::connect(options, Some(path.into())).await?;
        if !kept {
            db.warn_modes_not_kept().await;
        }
        Ok(db)
    }

    /// A private database in memory, migrated like a file: for tests and a headless run that
    /// must not touch the user's data.
    ///
    /// # Errors
    ///
    /// A migration fails.
    pub async fn open_in_memory() -> Result<Self> {
        // Every `:memory:` parse names a new shared-cache database, so the writer and the
        // readers see the same one; it lives as long as the writer connection.
        Self::connect(SqliteConnectOptions::from_str("sqlite::memory:")?, None).await
    }

    /// `rcommander.db` in the process's data folder ([`location`]): the platform's (on Windows
    /// `%APPDATA%\degoya\rCommander\data`), or a portable copy's `data/` (RC-100-95).
    ///
    /// # Errors
    ///
    /// [`DbError::NoDataDir`] when the platform reports no home directory.
    pub fn default_path() -> Result<PathBuf> {
        location().map(|location| location.database())
    }

    /// The database file; `None` for a database in memory.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    async fn connect(options: SqliteConnectOptions, path: Option<Arc<Path>>) -> Result<Self> {
        // `auto_vacuum` decides the layout of a new file; on an existing one it only names the
        // mode the next `VACUUM` switches to.
        let options = options
            .foreign_keys(true)
            .busy_timeout(BUSY_TIMEOUT)
            .auto_vacuum(SqliteAutoVacuum::Incremental)
            .pragma("secure_delete", "ON");
        let mut writer = SqliteConnection::connect_with(&options).await?;
        switch_to_incremental_vacuum(&mut writer).await;
        migrate(&mut writer).await?;
        let readers = SqlitePoolOptions::new()
            .max_connections(READERS)
            .min_connections(1)
            .connect_with(options)
            .await?;
        Ok(Self {
            readers,
            writer: Arc::new(Mutex::new(writer)),
            path,
            vault_key: Arc::new(SyncMutex::new(None)),
        })
    }

    /// The pool for reads. Never write through it: writes go through [`Db::writer`].
    pub(crate) fn readers(&self) -> &SqlitePool {
        &self.readers
    }

    /// The writer connection, held exclusively until the guard drops. A multi-statement write
    /// begins its transaction on it (`BEGIN IMMEDIATE`) and commits before letting go.
    pub(crate) async fn writer(&self) -> MutexGuard<'_, SqliteConnection> {
        self.writer.lock().await
    }

    /// Closes the readers and, when this is the last clone, the writer; WAL is checkpointed
    /// on that last close.
    pub async fn close(self) {
        self.readers.close().await;
        if let Ok(writer) = Arc::try_unwrap(self.writer) {
            let _ = writer.into_inner().close().await;
        }
    }
}

/// Switches a file created without `auto_vacuum` to the incremental mode, once: `VACUUM` rewrites
/// it in the mode the connection asked for. Whether it did. A failure is reported and the file
/// opens as it is - it only keeps its freed pages, as before.
async fn switch_to_incremental_vacuum(writer: &mut SqliteConnection) -> bool {
    let mode: i64 = match sqlx::query_scalar("PRAGMA auto_vacuum")
        .fetch_one(&mut *writer)
        .await
    {
        Ok(mode) => mode,
        Err(error) => {
            tracing::warn!(%error, "the database's auto_vacuum mode cannot be read");
            return false;
        }
    };
    if mode == AUTO_VACUUM_INCREMENTAL {
        return false;
    }
    match sqlx::query("VACUUM").execute(&mut *writer).await {
        Ok(_) => true,
        Err(error) => {
            tracing::warn!(%error, "the database cannot be switched to incremental vacuum");
            false
        }
    }
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
