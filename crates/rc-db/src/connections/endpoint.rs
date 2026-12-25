//! Where a stored connection connects, kept while it holds a secret (RC-080-12, RC-080-50): an
//! MCP caller may not point a connection with a password, key, shared credential, secret
//! source or a login script that sends a secret at another host, port, kind or user - the next
//! connect would hand the secret to that endpoint. A connection that goes out through a proxy, its
//! own or its first jump host's, keeps its proxy and jump host whatever it holds (RC-130-76): the
//! way was a person's choice. A jump host keeps its endpoint while a connection behind it holds a
//! secret, over any number of hops (RC-130-78). The check runs inside the change's own
//! `BEGIN IMMEDIATE`, so no secret stored between the look and the write slips past it.

use sqlx::SqliteConnection;

use crate::{
    Db,
    connections::{
        Connection, ConnectionError, ConnectionId, ConnectionPatch, MAX_JUMPS, TreeResult,
    },
};

/// What a change of a stored connection may do to its endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EndpointRule {
    /// Any change (the person in the window).
    #[default]
    Free,
    /// Not its host, port, kind, user or way while it or a connection behind it holds a secret, and not its jump host or
    /// proxy while it goes out through a proxy
    /// ([`ConnectionError::EndpointChangeNeedsGui`]): what an MCP caller may do.
    KeepWhileSecretsHeld,
}

/// Whether `patch` changes where `connection` connects: its host, port, kind or user, or the
/// jump host (RC-110-03) or proxy (RC-130-76) it goes through - the route decides which server answers under the
/// name.
#[must_use]
pub fn moves_endpoint(connection: &Connection, patch: &ConnectionPatch) -> bool {
    patch
        .host
        .as_ref()
        .is_some_and(|host| *host != connection.host)
        || patch
            .port
            .is_some_and(|port| port != i64::from(connection.port))
        || patch.kind.is_some_and(|kind| kind != connection.kind)
        || patch
            .username
            .as_ref()
            .is_some_and(|user| Some(user) != connection.username.as_ref())
        || moves_way(connection, patch)
}

/// Whether `patch` changes the jump host or the proxy of `connection`.
fn moves_way(connection: &Connection, patch: &ConnectionPatch) -> bool {
    patch.jump().is_some_and(|jump| jump != connection.jump_id)
        || patch
            .proxy()
            .is_some_and(|proxy| proxy != connection.proxy_id)
}

/// Whether connection `id` goes out through a proxy as it is stored: one it names itself, or one
/// a jump host in front of it names.
async fn behind_proxy(connection: &mut SqliteConnection, id: ConnectionId) -> TreeResult<bool> {
    // One hop more than a chain may have, so a damaged table ends.
    let hops = i64::try_from(MAX_JUMPS).unwrap_or(i64::MAX);
    Ok(sqlx::query_scalar(
        "WITH RECURSIVE way (proxy_id, jump_id, hops) AS ( \
             SELECT proxy_id, jump_id, 0 FROM connections WHERE id = ? \
             UNION ALL \
             SELECT host.proxy_id, host.jump_id, way.hops + 1 \
             FROM connections AS host JOIN way ON host.id = way.jump_id \
             WHERE way.hops <= ? \
         ) SELECT EXISTS (SELECT 1 FROM way WHERE proxy_id IS NOT NULL)",
    )
    .bind(id.0)
    .bind(hops)
    .fetch_one(&mut *connection)
    .await?)
}

/// Refuses `patch` of `current` under `rule`, read on the writer inside the change's
/// transaction.
///
/// # Errors
///
/// [`ConnectionError::EndpointChangeNeedsGui`], or the read fails.
pub(crate) async fn guard_endpoint(
    connection: &mut SqliteConnection,
    current: &Connection,
    patch: &ConnectionPatch,
    rule: EndpointRule,
) -> TreeResult<()> {
    if rule == EndpointRule::KeepWhileSecretsHeld
        && moves_endpoint(current, patch)
        && (carries_secrets(connection, current.id).await?
            || (moves_way(current, patch) && behind_proxy(connection, current.id).await?))
    {
        return Err(ConnectionError::EndpointChangeNeedsGui { id: current.id });
    }
    Ok(())
}

/// Whether a secret travels by way of connection `id`: one it holds itself, or one that a
/// connection holds which reaches its server through `id` as a jump host, over any number of hops
/// (RC-130-78). Held is what is stored with a connection, a shared credential, a secret source,
/// root's files (RC-120-78: their password, and a person's yes to this server alone), or a
/// login script that sends one: a step this does not know as harmless counts, and so do steps that
/// are no JSON array.
pub(crate) async fn carries_secrets(
    connection: &mut SqliteConnection,
    id: ConnectionId,
) -> TreeResult<bool> {
    // One hop more than a chain may have, so a damaged table ends.
    let hops = i64::try_from(MAX_JUMPS).unwrap_or(i64::MAX);
    let carries: Option<bool> = sqlx::query_scalar(
        "WITH RECURSIVE behind (id, hops) AS ( \
             SELECT id, 0 FROM connections WHERE id = ? \
             UNION \
             SELECT user.id, behind.hops + 1 \
             FROM connections AS user JOIN behind ON user.jump_id = behind.id \
             WHERE behind.hops <= ? \
         ) SELECT max(password_enc IS NOT NULL OR key_enc IS NOT NULL OR passphrase_enc IS NOT NULL \
         OR totp_seed_enc IS NOT NULL OR credential_id IS NOT NULL \
         OR EXISTS (SELECT 1 FROM secret_sources WHERE connection_id = c.id) \
         OR EXISTS (SELECT 1 FROM connection_root_files \
             WHERE connection_id = c.id AND enabled = 1) \
         OR EXISTS (SELECT 1 FROM login_scripts AS s WHERE s.id = c.login_script_id \
             AND (json_type(s.steps) IS NOT 'array' \
                  OR EXISTS (SELECT 1 FROM json_each(s.steps) AS step \
                      WHERE ifnull(json_extract(step.value, '$.step'), '') NOT IN \
                          ('wait_for', 'send_text', 'send_line', 'sleep'))))) \
         FROM connections AS c WHERE c.id IN (SELECT id FROM behind)",
    )
    .bind(id.0)
    .bind(hops)
    .fetch_one(&mut *connection)
    .await?;
    carries.ok_or(ConnectionError::ConnectionNotFound { id })
}

impl Db {
    /// Whether an MCP caller leaves the endpoint of connection `id` alone: it holds a secret, or
    /// is on the way to a connection that does. For a look before a change; the change judges it
    /// again in its own transaction. Also what a warning before the person's own change asks.
    ///
    /// # Errors
    ///
    /// The connection is missing, or the read fails.
    pub async fn carries_secrets(&self, id: ConnectionId) -> TreeResult<bool> {
        let mut reader = self.readers().acquire().await?;
        carries_secrets(&mut reader, id).await
    }
}

#[cfg(test)]
#[path = "endpoint_tests.rs"]
mod tests;
