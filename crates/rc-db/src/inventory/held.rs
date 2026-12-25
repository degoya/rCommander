//! The addresses a sync holds back for the person (RC-130-84, migration 0040). A sync that runs
//! without the person ([`EndpointRule::KeepWhileSecretsHeld`]: the schedule's, an MCP caller's)
//! leaves the host and the port of a connection alone that holds a stored secret or is a jump host
//! on the way to one, and notes the new address with the connection. The person takes it over in
//! the window, exactly as it was shown. The table's trigger clears the note when the connection's
//! address changes, its source is deleted or the host leaves the inventory.

use serde::{Deserialize, Serialize};
use sqlx::{Connection as _, SqliteConnection};

use super::{InventoryResult, InventorySourceId, InventorySync, rows::Linked};
use crate::{
    Db,
    connections::{ConnectionId, EndpointRule, endpoint::carries_secrets},
};

/// A connection's address and the one its inventory names now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddressMove {
    pub connection: ConnectionId,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub new_host: String,
    pub new_port: u16,
}

/// A new address that waits for the person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldAddress {
    pub source: InventorySourceId,
    /// When a sync first named the new address (RFC 3339, UTC).
    pub since: String,
    #[serde(flatten)]
    pub address: AddressMove,
}

/// The new address of a connection as the person saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenAddress {
    pub connection: ConnectionId,
    pub host: String,
    pub port: u16,
}

impl From<&HeldAddress> for SeenAddress {
    fn from(held: &HeldAddress) -> Self {
        Self {
            connection: held.address.connection,
            host: held.address.new_host.clone(),
            port: held.address.new_port,
        }
    }
}

impl Db {
    /// Every address held back, by the connection's name.
    ///
    /// # Errors
    ///
    /// The read fails.
    pub async fn held_addresses(&self) -> InventoryResult<Vec<HeldAddress>> {
        type Row = (i64, String, String, String, i64, String, i64, String);
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT id, import_source, name, host, port, inventory_held_host, \
             inventory_held_port, inventory_held_since FROM connections \
             WHERE inventory_held_host IS NOT NULL AND import_source LIKE 'inventory:%' \
             ORDER BY name COLLATE NOCASE, id",
        )
        .fetch_all(self.readers())
        .await?;
        Ok(rows
            .into_iter()
            .filter_map(
                |(id, source, name, host, port, new_host, new_port, since)| {
                    Some(HeldAddress {
                        source: InventorySourceId(source.strip_prefix("inventory:")?.parse().ok()?),
                        since,
                        address: AddressMove {
                            connection: ConnectionId(id),
                            name,
                            host,
                            port: u16::try_from(port).ok()?,
                            new_host,
                            new_port: u16::try_from(new_port).ok()?,
                        },
                    })
                },
            )
            .collect())
    }

    /// The person takes over the addresses they saw, in one transaction. A connection whose held
    /// address is another one by now, or that holds none, keeps its address and is left out of
    /// the answer.
    ///
    /// # Errors
    ///
    /// The write fails; then nothing is taken over.
    pub async fn take_over_addresses(
        &self,
        seen: &[SeenAddress],
    ) -> InventoryResult<Vec<ConnectionId>> {
        let mut taken = Vec::with_capacity(seen.len());
        let mut writer = self.writer().await;
        let mut tx = writer.begin_with("BEGIN IMMEDIATE").await?;
        for SeenAddress {
            connection,
            host,
            port,
        } in seen
        {
            // The trigger clears what was held.
            let done = sqlx::query(
                "UPDATE connections SET host = inventory_held_host, port = inventory_held_port, \
                 updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
                 WHERE id = ? AND inventory_held_host = ? AND inventory_held_port = ?",
            )
            .bind(connection.0)
            .bind(host)
            .bind(i64::from(*port))
            .execute(&mut *tx)
            .await?;
            if done.rows_affected() == 1 {
                taken.push(*connection);
            }
        }
        tx.commit().await?;
        Ok(taken)
    }
}

/// The address and port the sync gives `linked`, whose host the inventory lists as `name` at
/// `new`: `new` itself, or the stored one while `rule` holds the new one back. What is held is
/// noted, or cleared when the inventory names the stored address again; `write` is off in a
/// preview.
pub(super) async fn settle_address(
    connection: &mut SqliteConnection,
    linked: &Linked,
    name: &str,
    new: (String, u16),
    (rule, write): (EndpointRule, bool),
    done: &mut InventorySync,
) -> InventoryResult<(String, u16)> {
    if (linked.host.as_str(), linked.port) == (new.0.as_str(), new.1) {
        if linked.held.is_some() {
            done.held_changed = true;
            if write {
                note(connection, linked.id, None).await?;
            }
        }
        return Ok(new);
    }
    // A look that fails counts as a secret held.
    if rule == EndpointRule::Free || !carries_secrets(connection, linked.id).await.unwrap_or(true) {
        return Ok(new);
    }
    done.held.push(name.to_owned());
    if linked.held.as_ref() != Some(&new) {
        done.newly_held += 1;
        done.held_changed = true;
        if write {
            note(connection, linked.id, Some(&new)).await?;
        }
    }
    Ok((linked.host.clone(), linked.port))
}

/// Notes `held` as the address held back for connection `id`; `None` clears it.
async fn note(
    connection: &mut SqliteConnection,
    id: ConnectionId,
    held: Option<&(String, u16)>,
) -> InventoryResult<()> {
    let (host, port) = held
        .map(|(host, port)| (host.as_str(), i64::from(*port)))
        .unzip();
    sqlx::query(
        "UPDATE connections SET inventory_held_host = ?1, inventory_held_port = ?2, \
         inventory_held_since = CASE WHEN ?1 IS NOT NULL \
         THEN strftime('%Y-%m-%dT%H:%M:%fZ', 'now') END WHERE id = ?3",
    )
    .bind(host)
    .bind(port)
    .bind(id.0)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

#[cfg(test)]
#[path = "held_tests.rs"]
mod tests;
