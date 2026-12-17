//! Whether a connection shows its server's files as root (RC-120-78): the
//! `connection_root_files` table (migration 0035). A person's decision, so it is kept apart from
//! the connection's other fields: nothing that writes those can set it.

use serde::{Deserialize, Serialize};

use crate::{
    Db,
    connections::{ConnectionError, ConnectionId, TreeResult},
};

/// A connection's choice; the default is the login's own files.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootFiles {
    /// The files are shown as root, over `sudo`.
    pub enabled: bool,
    /// The server's `sftp-server`; `None` looks at the known places.
    #[serde(default)]
    pub server_path: Option<String>,
}

impl Db {
    /// The choice of connection `id`; the default when none was made.
    ///
    /// # Errors
    ///
    /// The query fails.
    pub async fn root_files(&self, id: ConnectionId) -> TreeResult<RootFiles> {
        let row: Option<(bool, Option<String>)> = sqlx::query_as(
            "SELECT enabled, server_path FROM connection_root_files WHERE connection_id = ?",
        )
        .bind(id.0)
        .fetch_optional(self.readers())
        .await?;
        Ok(row
            .map(|(enabled, server_path)| RootFiles {
                enabled,
                server_path,
            })
            .unwrap_or_default())
    }

    /// Sets the choice of connection `id`; the default leaves no row.
    ///
    /// # Errors
    ///
    /// [`ConnectionError::ConnectionNotFound`], or the write fails.
    pub async fn set_root_files(&self, id: ConnectionId, files: &RootFiles) -> TreeResult<()> {
        let mut writer = self.writer().await;
        let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM connections WHERE id = ?")
            .bind(id.0)
            .fetch_optional(&mut *writer)
            .await?;
        if exists.is_none() {
            return Err(ConnectionError::ConnectionNotFound { id });
        }
        if *files == RootFiles::default() {
            sqlx::query("DELETE FROM connection_root_files WHERE connection_id = ?")
                .bind(id.0)
                .execute(&mut *writer)
                .await?;
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO connection_root_files (connection_id, enabled, server_path) \
             VALUES (?, ?, ?) ON CONFLICT (connection_id) DO UPDATE SET \
             enabled = excluded.enabled, server_path = excluded.server_path",
        )
        .bind(id.0)
        .bind(files.enabled)
        .bind(&files.server_path)
        .execute(&mut *writer)
        .await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "root_files_tests.rs"]
mod tests;
