//! The rows a sync reads and writes (RC-100-39): the connections a source kept before, whether a
//! name is free in a folder, a connection written over and a new one.

use std::collections::HashMap;

use sqlx::SqliteConnection;

use super::{InventoryEntry, InventoryResult, InventorySourceId};
use crate::connections::{ConnectionDraft, ConnectionId, FolderId};

/// A connection the source kept before.
pub(super) struct Linked {
    pub id: ConnectionId,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub folder_id: Option<FolderId>,
    pub missing: bool,
    /// The address held back for the person (`held.rs`).
    pub held: Option<(String, u16)>,
}

/// Whether another connection than `own` in `folder` has `name` (ignoring ASCII case).
pub(super) async fn taken(
    connection: &mut SqliteConnection,
    folder: FolderId,
    name: &str,
    own: Option<ConnectionId>,
) -> InventoryResult<bool> {
    let other: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM connections WHERE folder_id = ? AND name = ? COLLATE NOCASE \
         AND id IS NOT ? LIMIT 1",
    )
    .bind(folder.0)
    .bind(name)
    .bind(own.map(|own| own.0))
    .fetch_optional(&mut *connection)
    .await?;
    Ok(other.is_some())
}

/// The connections the source kept before, by the inventory's id.
pub(super) async fn linked(
    connection: &mut SqliteConnection,
    id: InventorySourceId,
) -> InventoryResult<HashMap<String, Linked>> {
    type Row = (
        i64,
        String,
        String,
        String,
        i64,
        Option<i64>,
        Option<String>,
        Option<String>,
        Option<i64>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, import_key, name, host, port, folder_id, inventory_missing_since, \
         inventory_held_host, inventory_held_port \
         FROM connections WHERE import_source = ? AND import_key IS NOT NULL",
    )
    .bind(id.import_source())
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(id, key, name, host, port, folder_id, missing, held_host, held_port)| {
                let linked = Linked {
                    id: ConnectionId(id),
                    name,
                    host,
                    port: u16::try_from(port).unwrap_or(0),
                    folder_id: folder_id.map(FolderId),
                    missing: missing.is_some(),
                    held: held_host.zip(held_port.and_then(|port| u16::try_from(port).ok())),
                };
                (key, linked)
            },
        )
        .collect())
}

/// Writes the fields the inventory owns, and unmarks a connection that was missing.
pub(super) async fn update(
    connection: &mut SqliteConnection,
    id: ConnectionId,
    name: &str,
    host: &str,
    port: u16,
    folder: Option<FolderId>,
) -> InventoryResult<()> {
    sqlx::query(
        "UPDATE connections SET name = ?, host = ?, port = ?, folder_id = ?, \
         inventory_missing_since = NULL, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?",
    )
    .bind(name)
    .bind(host)
    .bind(i64::from(port))
    .bind(folder.map(|folder| folder.0))
    .bind(id.0)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

/// A new connection after `folder`'s last one, marked with its source and the host's id.
pub(super) async fn insert(
    connection: &mut SqliteConnection,
    folder: FolderId,
    draft: &ConnectionDraft,
    source: &str,
    entry: &InventoryEntry,
) -> InventoryResult<ConnectionId> {
    let text = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let done = sqlx::query(
        "INSERT INTO connections (folder_id, name, kind, host, port, username, auth_method, \
         default_view, notes, sort_order, import_source, import_key) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, \
         (SELECT ifnull(max(sort_order) + 1, 0) FROM connections WHERE folder_id = ?), ?, ?)",
    )
    .bind(folder.0)
    .bind(draft.name.trim())
    .bind(draft.kind.as_str())
    .bind(draft.host.trim())
    .bind(i64::from(entry.port))
    .bind(text(&draft.username))
    .bind(draft.auth_method.as_str())
    .bind(draft.default_view.as_str())
    .bind(text(&draft.notes))
    .bind(folder.0)
    .bind(source)
    .bind(&entry.external_id)
    .execute(&mut *connection)
    .await?;
    Ok(ConnectionId(done.last_insert_rowid()))
}
