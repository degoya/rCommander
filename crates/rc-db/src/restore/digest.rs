//! The digest that says which file the window's restore prepared: a row of the database it replaces.

use std::path::Path;

use sqlx::{Connection as _, SqliteConnection, sqlite::SqliteConnectOptions};

use super::RESTORE_DIGEST_KEY;

/// The digest the window's restore stored in the database at `database`, read through a
/// connection of its own (its WAL included); `None` when there is none or it cannot be read.
pub(super) async fn stored_digest(database: &Path) -> Option<blake3::Hash> {
    let options = SqliteConnectOptions::new().filename(database);
    let mut connection = SqliteConnection::connect_with(&options).await.ok()?;
    let stored: Result<Option<String>, sqlx::Error> =
        sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
            .bind(RESTORE_DIGEST_KEY)
            .fetch_optional(&mut connection)
            .await;
    // The connection only read; what the close leaves of the WAL is the exchange's to judge.
    let _ = connection.close().await;
    let text: String = serde_json::from_str(&stored.ok()??).ok()?;
    blake3::Hash::from_hex(text).ok()
}

/// Removes the digest once its file was swapped in or set aside, so no later file can match it.
pub(super) async fn clear_digest(database: &Path) {
    let options = SqliteConnectOptions::new().filename(database);
    let Ok(mut connection) = SqliteConnection::connect_with(&options).await else {
        return;
    };
    // A digest left behind matches only the backup the person chose: nothing to report.
    let _ = sqlx::query("DELETE FROM settings WHERE key = ?")
        .bind(RESTORE_DIGEST_KEY)
        .execute(&mut connection)
        .await;
    let _ = connection.close().await;
}
