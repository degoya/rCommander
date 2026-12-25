//! The `proxies.*` commands (RC-130-76): the proxies SSH connections go through, each an entry
//! of its own that any number of connections name, and the proxy a session is set up with.
//!
//! An entry is saved as a shared credential is (`credentials.rs`): its fields and its password in
//! one transaction, the password sealed for the entry's row (`"proxies/password_enc/<id>"`).
//!
//! A proxy decides where the connections on it go out, and receives its own password. So an agent
//! may list, add, rename and delete proxies, but never store or remove a password, nor change the
//! address, the kind or the user of a stored one ([`proxy_needs_gui`]): that would move every
//! connection on it at once, the ones it may not point elsewhere included.
//!
//! A chosen proxy is never left out. [`Engine::outward_proxy`] reads it before anything is
//! dialled; one that is gone, does not read, or whose password is missing, locked or does not
//! decrypt ends the connect with that error.

use rc_db::{
    PROXIES_TABLE,
    connections::{
        ConnectionError, Proxy, ProxyId, ProxyPassword, ProxySave, ProxyTarget, SaveError,
    },
};
use rc_remote::ssh;
use rc_vault::ExposeSecret as _;

use crate::{
    Connection, Engine, EngineError, Outcome, ProxyFields, ProxyKind, ProxySecret,
    SaveProxyRequest, SecretKind, TreeChange, TreeItem, error::SessionError, secrets::field_in,
};

/// The proxy a session goes out through: the entry as it was read, for the route, and what the
/// connect takes, its password among it.
pub(super) struct OutwardProxy {
    pub entry: Proxy,
    pub dial: ssh::Proxy,
}

impl Engine {
    /// `proxies.save`: everything or nothing; answers the proxy as saved.
    pub(crate) async fn save_proxy(
        &self,
        request: &SaveProxyRequest,
    ) -> Result<Outcome, EngineError> {
        let db = self.db()?;
        let save = ProxySave {
            target: match &request.fields {
                ProxyFields::Create { proxy } => ProxyTarget::Create(proxy),
                ProxyFields::Update { id, patch } => ProxyTarget::Update { id: *id, patch },
            },
            password: match &request.password {
                None => ProxyPassword::Keep,
                Some(ProxySecret::Clear) => ProxyPassword::Clear,
                Some(ProxySecret::Set { .. }) => ProxyPassword::Seal,
            },
        };
        db.check_proxy_save(&save).await?;
        let typed = match &request.password {
            Some(ProxySecret::Set { value })
                if value.secret().expose_secret().trim().is_empty() =>
            {
                return Err(EngineError::SecretEmpty);
            }
            Some(ProxySecret::Set { value }) => {
                let vault = self.vault_handle().await?;
                // Absent or locked is answered before anything is written.
                vault.touch()?;
                self.check_proxy_password(&request.fields, value.secret().expose_secret())
                    .await?;
                Some((vault, value.secret().clone()))
            }
            _ => None,
        };
        let seal = |row: &str| -> Result<Vec<u8>, EngineError> {
            let (vault, value) = typed.as_ref().ok_or(EngineError::VaultLocked)?;
            let at = field_in(PROXIES_TABLE, SecretKind::Password, row);
            Ok(vault.encrypt_str(&at, value)?)
        };
        let routes = self.open_routes().await;
        let proxy = {
            let _writes = if request.password.is_some() {
                Some(self.inner.secret_writes.lock().await)
            } else {
                None
            };
            db.save_proxy(&save, seal)
                .await
                .map_err(|error| match error {
                    SaveError::Connection(error) => self.secret_write_failed(error.into()),
                    SaveError::LoginScript(error) => error.into(),
                    SaveError::Seal(error) => error,
                })?
        };
        if let Some((_, value)) = &typed {
            self.remember_secret(value);
        }
        let change = match request.fields {
            ProxyFields::Create { .. } => TreeChange::Created,
            ProxyFields::Update { .. } => {
                // What is open through it goes another way now: it is let go of as after a
                // changed jump host. A new name or password alone is no other way.
                self.connections_changed(&[], routes).await;
                TreeChange::Updated
            }
        };
        tracing::debug!(proxy = %proxy.id, "proxy saved");
        self.announce(TreeItem::Proxy(proxy.id), change);
        if !proxy.has_password {
            self.announce_if_vault_unused().await;
        }
        Ok(Outcome::Proxy { proxy })
    }

    /// Refuses a password that the proxy's kind cannot carry: SOCKS5 counts it in one byte, and
    /// neither takes a control character. The user is checked with the fields.
    async fn check_proxy_password(
        &self,
        fields: &ProxyFields,
        password: &str,
    ) -> Result<(), EngineError> {
        let kind = match fields {
            ProxyFields::Create { proxy } => proxy.kind,
            ProxyFields::Update { id, patch } => match patch.kind {
                Some(kind) => kind,
                None => self.db()?.proxy(*id).await?.kind,
            },
        };
        let reason = if password.chars().any(char::is_control) {
            "the password has a control character"
        } else if kind == ProxyKind::Socks5 && password.len() > 255 {
            "a SOCKS5 password has at most 255 bytes"
        } else {
            return Ok(());
        };
        Err(ConnectionError::ProxyLoginInvalid { reason }.into())
    }

    /// `proxies.delete`: refused while a connection names it (`proxy_in_use`); its password goes
    /// with it.
    pub(crate) async fn delete_proxy(&self, id: ProxyId) -> Result<Outcome, EngineError> {
        self.db()?.delete_proxy(id).await?;
        let item = TreeItem::Proxy(id);
        self.announce(item, TreeChange::Deleted);
        self.announce_if_vault_unused().await;
        Ok(Outcome::Deleted {
            item,
            folders: 0,
            connections: 0,
        })
    }

    /// The proxy the first connection to `target` through the jump hosts `chain` is made
    /// through: the one the entry connected to first names. `None` when it names none.
    ///
    /// # Errors
    ///
    /// An entry further in names one too, which would be passed over (`proxy_with_jump`); the
    /// proxy is gone or does not read.
    pub(super) async fn proxy_of(
        &self,
        chain: &[Connection],
        target: &Connection,
    ) -> Result<Option<Proxy>, EngineError> {
        match proxy_id_of(chain, target)? {
            Some(id) => Ok(Some(self.db()?.proxy(id).await?)),
            None => Ok(None),
        }
    }

    /// The proxy `id` with what a connect needs, for the session of `connection`: the address and
    /// the password are of one read, and the password is decrypted now and handed over once. A
    /// locked vault is announced as for the connection's own password.
    ///
    /// # Errors
    ///
    /// The proxy is gone; the vault is locked or the password does not decrypt; it has a user and no
    /// password is stored (`proxy_password_missing`). Without a login the proxy would answer
    /// for somebody else, and an empty password would only be a wrong one.
    pub(super) async fn outward_proxy(
        &self,
        id: ProxyId,
        connection: &Connection,
        announce: bool,
    ) -> Result<OutwardProxy, EngineError> {
        let (entry, cipher) = self.db()?.proxy_with_password(id).await?;
        let login = match &entry.username {
            None => None,
            Some(user) => {
                let cipher = cipher.ok_or_else(|| SessionError::ProxyPasswordMissing {
                    proxy: entry.name.clone(),
                })?;
                let password = self
                    .proxy_password(id, &cipher, connection.id, announce)
                    .await?;
                Some(ssh::ProxyLogin {
                    user: user.clone(),
                    password,
                })
            }
        };
        let dial = ssh::Proxy {
            kind: match entry.kind {
                ProxyKind::Socks5 => ssh::ProxyKind::Socks5,
                ProxyKind::Http => ssh::ProxyKind::HttpConnect,
            },
            host: entry.host.clone(),
            port: entry.port,
            login,
        };
        Ok(OutwardProxy { entry, dial })
    }
}

/// The proxy that the entry connected to first names, as [`Engine::proxy_of`] has it.
pub(super) fn proxy_id_of(
    chain: &[Connection],
    target: &Connection,
) -> Result<Option<ProxyId>, EngineError> {
    let mut entries = chain.iter().chain([target]);
    let first = entries.next().unwrap_or(target);
    if entries.any(|inner| inner.proxy_id.is_some()) {
        return Err(ConnectionError::ProxyWithJump.into());
    }
    Ok(first.proxy_id)
}

/// Whether an agent's save of a proxy is refused: it stores or removes the password, or changes
/// anything of a stored one but its name.
pub(crate) fn proxy_needs_gui(request: &SaveProxyRequest) -> bool {
    let moves = match &request.fields {
        ProxyFields::Create { .. } => false,
        ProxyFields::Update { patch, .. } => {
            patch.kind.is_some()
                || patch.host.is_some()
                || patch.port.is_some()
                || patch.username.is_some()
        }
    };
    moves || request.password.is_some()
}

/// Whether `error` says that the way to a server refuses, so that a waiting transfer does not
/// try again by itself: a proxy that wants another login, refuses the server or answers nonsense.
/// One that is only not there may come back (`proxy_unreachable`).
pub(crate) fn way_refuses(error: &EngineError) -> bool {
    matches!(
        error.code(),
        "proxy_login_required"
            | "proxy_login_refused"
            | "proxy_refused"
            | "proxy_protocol"
            | "proxy_password_missing"
    )
}

#[cfg(test)]
#[path = "proxies_tests.rs"]
mod tests;
