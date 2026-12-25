//! Proxies (`proxies`, migration 0039, RC-130-76): the address an SSH session's first connection
//! is made through, kept once and used by any number of connections.
//!
//! An entry is written as the manager's form saves it, in one transaction: its fields, then its
//! password, sealed by the caller for the entry's row ([`Db::save_proxy`]). No type here holds
//! the password: an entry says only whether one is stored.
//!
//! What names a proxy is checked inside every write of a connection ([`check`]): the proxy is
//! there, the connection is SSH (`proxy_needs_ssh`) and has no jump host (`proxy_with_jump`) -
//! the way to the first server of a chain belongs to that server's entry. A proxy in use is not
//! deleted (`proxy_in_use`), so no connection is left without the one it names.

use std::fmt;

use serde::{Deserialize, Serialize};
use sqlx::{Connection as _, Row as _, SqliteConnection, sqlite::SqliteRow};

use crate::{
    Db, SecretKind, SecretOwner,
    connections::{
        ConnectionError, ConnectionId, ConnectionKind, SaveError, TreeResult, text_column,
        validate, write_error,
    },
    secrets::write_secret,
};

/// `SELECT <every proxy column> FROM proxies <tail>`, as one static string.
macro_rules! select_proxies {
    ($tail:literal) => {
        concat!(
            "SELECT id, name, kind, host, port, username, created_at, updated_at, \
             password_enc IS NOT NULL AS has_password, \
             (SELECT count(*) FROM connections WHERE proxy_id = proxies.id) AS users \
             FROM proxies ",
            $tail
        )
    };
}

/// A proxy's id. Never reused once deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProxyId(pub i64);

impl fmt::Display for ProxyId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// How a proxy is spoken to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProxyKind {
    /// SOCKS version 5.
    #[default]
    #[serde(rename = "socks5")]
    Socks5,
    /// An HTTP proxy, asked with the CONNECT method.
    #[serde(rename = "http")]
    Http,
}

impl ProxyKind {
    /// Every kind, in declaration order.
    pub const ALL: &[Self] = &[Self::Socks5, Self::Http];

    /// The name stored in the database and used by serde.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Socks5 => "socks5",
            Self::Http => "http",
        }
    }

    /// The kind stored as `text`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|kind| kind.as_str() == text)
    }

    /// The port a proxy of this kind usually has.
    #[must_use]
    pub fn default_port(self) -> u16 {
        match self {
            Self::Socks5 => 1080,
            Self::Http => 8080,
        }
    }
}

/// One proxy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proxy {
    pub id: ProxyId,
    pub name: String,
    pub kind: ProxyKind,
    pub host: String,
    pub port: u16,
    /// The user it is logged in to as; `None` uses it without a login.
    pub username: Option<String>,
    /// Whether a password is stored; never its value.
    pub has_password: bool,
    /// RFC 3339 in UTC, as SQLite writes it.
    pub created_at: String,
    pub updated_at: String,
    /// How many connections name it.
    pub connections: u64,
}

impl Proxy {
    /// `host:port`, an IPv6 address in brackets.
    #[must_use]
    pub fn address(&self) -> String {
        if self.host.contains(':') && !self.host.starts_with('[') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

/// A new proxy. A user that is empty or blank is stored as none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyDraft {
    pub name: String,
    #[serde(default)]
    pub kind: ProxyKind,
    pub host: String,
    /// 1 to 65535; the kind's usual port when `None`. Wider than `u16` so that 0 or 70000 reach
    /// the validation.
    #[serde(default)]
    pub port: Option<i64>,
    #[serde(default)]
    pub username: Option<String>,
}

/// A change to a proxy: `None` keeps a field; an empty user clears it, and the password with it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ProxyKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
}

impl ProxyPatch {
    /// Whether it changes where `proxy` is or who logs in to it: anything but its name.
    #[must_use]
    pub fn moves(&self, proxy: &Proxy) -> bool {
        self.kind.is_some_and(|kind| kind != proxy.kind)
            || self
                .host
                .as_ref()
                .is_some_and(|host| host.trim() != proxy.host)
            || self.port.is_some_and(|port| port != i64::from(proxy.port))
            || self
                .username
                .as_ref()
                .is_some_and(|user| user.trim() != proxy.username.as_deref().unwrap_or_default())
    }
}

/// What a save does to the proxy's own fields.
#[derive(Debug, Clone, Copy)]
pub enum ProxyTarget<'a> {
    Create(&'a ProxyDraft),
    /// The changes to a stored one; an empty patch changes no field.
    Update {
        id: ProxyId,
        patch: &'a ProxyPatch,
    },
}

/// What a save does to the stored password.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ProxyPassword {
    #[default]
    Keep,
    /// Removed.
    Clear,
    /// Stored as `seal` makes it for the row.
    Seal,
}

/// Everything one save of a proxy writes.
#[derive(Debug, Clone, Copy)]
pub struct ProxySave<'a> {
    pub target: ProxyTarget<'a>,
    pub password: ProxyPassword,
}

/// The columns of a proxy, validated, as they are written.
struct Fields {
    name: String,
    kind: ProxyKind,
    host: String,
    port: u16,
    username: Option<String>,
}

impl Fields {
    fn from_draft(draft: &ProxyDraft) -> TreeResult<Self> {
        Ok(Self {
            name: validate::name(&draft.name)?,
            kind: draft.kind,
            host: validate::host(&draft.host)?,
            port: match draft.port {
                Some(raw) => validate::port(raw)?,
                None => draft.kind.default_port(),
            },
            username: validate::proxy_user(draft.kind, draft.username.as_deref())?,
        })
    }

    fn patched(current: &Proxy, patch: &ProxyPatch) -> TreeResult<Self> {
        let kind = patch.kind.unwrap_or(current.kind);
        let user = patch.username.as_deref().or(current.username.as_deref());
        Ok(Self {
            name: validate::name(patch.name.as_deref().unwrap_or(&current.name))?,
            kind,
            host: validate::host(patch.host.as_deref().unwrap_or(&current.host))?,
            port: match patch.port {
                Some(raw) => validate::port(raw)?,
                None => current.port,
            },
            username: validate::proxy_user(kind, user)?,
        })
    }
}

impl Db {
    /// Every proxy, by name (ignoring case).
    ///
    /// # Errors
    ///
    /// The read fails or a stored value is not one this build knows.
    pub async fn proxies(&self) -> TreeResult<Vec<Proxy>> {
        let mut reader = self.readers().acquire().await?;
        all(&mut reader).await
    }

    /// The proxy `id`.
    ///
    /// # Errors
    ///
    /// [`ConnectionError::ProxyNotFound`], or the read fails.
    pub async fn proxy(&self, id: ProxyId) -> TreeResult<Proxy> {
        let mut reader = self.readers().acquire().await?;
        fetch(&mut reader, id).await
    }

    /// The connections that name the proxy `id`, by id.
    ///
    /// # Errors
    ///
    /// The read fails.
    pub async fn proxy_users(&self, id: ProxyId) -> TreeResult<Vec<ConnectionId>> {
        let ids: Vec<i64> =
            sqlx::query_scalar("SELECT id FROM connections WHERE proxy_id = ? ORDER BY id")
                .bind(id.0)
                .fetch_all(self.readers())
                .await?;
        Ok(ids.into_iter().map(ConnectionId).collect())
    }

    /// Whether a proxy is stored at `host` and `port`, the host compared ignoring ASCII case and
    /// the blanks around it: how MCP tells a new address from a known one, as
    /// [`Db::has_connection_to`] does for a server.
    ///
    /// # Errors
    ///
    /// The read fails.
    pub async fn has_proxy_at(&self, host: &str, port: u16) -> TreeResult<bool> {
        let row = sqlx::query("SELECT 1 FROM proxies WHERE host = ? COLLATE NOCASE AND port = ?")
            .bind(host.trim())
            .bind(i64::from(port))
            .fetch_optional(self.readers())
            .await?;
        Ok(row.is_some())
    }

    /// Checks a save as [`Db::save_proxy`] will, without writing, so that a field's refusal comes
    /// before the vault is asked (the save checks again).
    ///
    /// # Errors
    ///
    /// The refusal of a field, the proxy missing, or the read fails.
    pub async fn check_proxy_save(&self, save: &ProxySave<'_>) -> TreeResult<()> {
        let mut reader = self.readers().acquire().await?;
        checked(&mut reader, save).await.map(drop)
    }

    /// Saves a proxy in one `BEGIN IMMEDIATE` transaction: its fields, then its password, sealed
    /// by `seal` for the proxy's row id. A proxy left without a user loses its password too.
    /// Answers the proxy as saved.
    ///
    /// # Errors
    ///
    /// [`SaveError::Connection`] for a refused field, a name taken, a missing proxy,
    /// [`crate::DbError::VaultChanged`] (inside it) when a password is stored and the vault key
    /// this process holds is no longer the vault's, or a failed write; [`SaveError::Seal`] when
    /// `seal` fails. In every case nothing is written.
    pub async fn save_proxy<E>(
        &self,
        save: &ProxySave<'_>,
        seal: impl FnOnce(&str) -> Result<Vec<u8>, E>,
    ) -> Result<Proxy, SaveError<E>> {
        let mut writer = self.writer().await;
        let mut tx = writer.begin_with("BEGIN IMMEDIATE").await?;
        let fields = checked(&mut tx, save).await?;
        let id = match save.target {
            ProxyTarget::Create(_) => insert(&mut tx, &fields).await?,
            ProxyTarget::Update { id, patch } => {
                if *patch != ProxyPatch::default() {
                    update(&mut tx, id, &fields).await?;
                }
                id
            }
        };
        let owner = SecretOwner::Proxy(id);
        let kind = SecretKind::Password;
        match save.password {
            ProxyPassword::Seal => {
                self.check_vault_key(&mut tx).await?;
                let cipher = seal(&id.0.to_string()).map_err(SaveError::Seal)?;
                write_secret(&mut tx, owner, kind, Some(&cipher)).await?;
            }
            ProxyPassword::Clear => write_secret(&mut tx, owner, kind, None).await?,
            ProxyPassword::Keep if fields.username.is_none() => {
                write_secret(&mut tx, owner, kind, None).await?;
            }
            ProxyPassword::Keep => {}
        }
        let proxy = fetch(&mut tx, id).await?;
        tx.commit().await?;
        Ok(proxy)
    }

    /// Deletes a proxy with its password.
    ///
    /// # Errors
    ///
    /// [`ConnectionError::ProxyNotFound`], [`ConnectionError::ProxyInUse`] while a connection
    /// names it, or the write fails.
    pub async fn delete_proxy(&self, id: ProxyId) -> TreeResult<()> {
        let mut writer = self.writer().await;
        let mut tx = writer.begin_with("BEGIN IMMEDIATE").await?;
        fetch(&mut tx, id).await?;
        let users: Vec<String> =
            sqlx::query_scalar("SELECT name FROM connections WHERE proxy_id = ? ORDER BY name, id")
                .bind(id.0)
                .fetch_all(&mut *tx)
                .await?;
        if !users.is_empty() {
            return Err(ConnectionError::ProxyInUse { id, users });
        }
        sqlx::query("DELETE FROM proxies WHERE id = ?")
            .bind(id.0)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }
}

/// Refuses the proxy `proxy` for a connection of `kind` with the jump host `jump`: the proxy is
/// missing, the connection is not SSH, or it names both.
pub(crate) async fn check(
    connection: &mut SqliteConnection,
    kind: ConnectionKind,
    jump: Option<ConnectionId>,
    proxy: Option<ProxyId>,
) -> TreeResult<()> {
    let Some(proxy) = proxy else {
        return Ok(());
    };
    if kind != ConnectionKind::Ssh {
        return Err(ConnectionError::ProxyNeedsSsh);
    }
    if jump.is_some() {
        return Err(ConnectionError::ProxyWithJump);
    }
    fetch(connection, proxy).await.map(drop)
}

/// Every proxy by name, read on `connection` (the tree's snapshot).
pub(crate) async fn all(connection: &mut SqliteConnection) -> TreeResult<Vec<Proxy>> {
    let rows = sqlx::query(select_proxies!("ORDER BY name COLLATE NOCASE, id"))
        .fetch_all(&mut *connection)
        .await?;
    Ok(rows
        .iter()
        .map(proxy_from_row)
        .collect::<sqlx::Result<Vec<_>>>()?)
}

/// The fields `save` leaves the proxy with, validated: its name free, and a password only for a
/// proxy with a user.
async fn checked(connection: &mut SqliteConnection, save: &ProxySave<'_>) -> TreeResult<Fields> {
    let (fields, itself) = match save.target {
        ProxyTarget::Create(draft) => (Fields::from_draft(draft)?, None),
        ProxyTarget::Update { id, patch } => {
            let current = fetch(connection, id).await?;
            (Fields::patched(&current, patch)?, Some(id.0))
        }
    };
    if save.password == ProxyPassword::Seal && fields.username.is_none() {
        return Err(ConnectionError::ProxyUserEmpty);
    }
    let taken: Option<i64> =
        sqlx::query_scalar("SELECT id FROM proxies WHERE name = ? COLLATE NOCASE AND id IS NOT ?")
            .bind(&fields.name)
            .bind(itself)
            .fetch_optional(&mut *connection)
            .await?;
    if taken.is_some() {
        return Err(ConnectionError::NameTaken { name: fields.name });
    }
    Ok(fields)
}

async fn insert(connection: &mut SqliteConnection, fields: &Fields) -> TreeResult<ProxyId> {
    let done = sqlx::query(
        "INSERT INTO proxies (name, kind, host, port, username) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&fields.name)
    .bind(fields.kind.as_str())
    .bind(&fields.host)
    .bind(i64::from(fields.port))
    .bind(&fields.username)
    .execute(&mut *connection)
    .await
    .map_err(|error| write_error(error, &fields.name))?;
    Ok(ProxyId(done.last_insert_rowid()))
}

async fn update(connection: &mut SqliteConnection, id: ProxyId, fields: &Fields) -> TreeResult<()> {
    sqlx::query(
        "UPDATE proxies SET name = ?, kind = ?, host = ?, port = ?, username = ?, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?",
    )
    .bind(&fields.name)
    .bind(fields.kind.as_str())
    .bind(&fields.host)
    .bind(i64::from(fields.port))
    .bind(&fields.username)
    .bind(id.0)
    .execute(&mut *connection)
    .await
    .map_err(|error| write_error(error, &fields.name))?;
    Ok(())
}

/// The proxy `id`, read on `connection`.
pub(crate) async fn fetch(connection: &mut SqliteConnection, id: ProxyId) -> TreeResult<Proxy> {
    let row = sqlx::query(select_proxies!("WHERE id = ?"))
        .bind(id.0)
        .fetch_optional(&mut *connection)
        .await?
        .ok_or(ConnectionError::ProxyNotFound { id })?;
    Ok(proxy_from_row(&row)?)
}

fn proxy_from_row(row: &SqliteRow) -> sqlx::Result<Proxy> {
    let port: i64 = row.try_get("port")?;
    Ok(Proxy {
        id: ProxyId(row.try_get("id")?),
        name: row.try_get("name")?,
        kind: text_column(row, "kind", ProxyKind::parse)?,
        host: row.try_get("host")?,
        port: u16::try_from(port).map_err(|error| sqlx::Error::ColumnDecode {
            index: "port".to_owned(),
            source: Box::new(error),
        })?,
        username: row.try_get("username")?,
        has_password: row.try_get::<i64, _>("has_password")? != 0,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        connections: u64::try_from(row.try_get::<i64, _>("users")?).unwrap_or(0),
    })
}

#[cfg(test)]
#[path = "proxies_tests.rs"]
mod tests;
