//! A session through its jump hosts (RC-110-03, OpenSSH's ProxyJump).
//!
//! The chain is read again from the database at every connect ([`rc_db::Db::jump_chain`]: no
//! cycle, at most [`crate::MAX_JUMPS`], SSH only) and set up outermost first: each hop's session
//! carries the next one's over a `direct-tcpip` channel. Every hop is a connection of its own:
//! its host key is checked under the name and port its connection gives (an unknown one is the
//! person's question, "hop 1 of 3: bastion"; a changed one stops the whole chain before any
//! secret goes to it or a later hop), it logs in with its own methods and secrets, and keeps its
//! own keepalive. The jump sessions belong to the target's session and are not in the pool: a
//! disconnect of the jump host in the window cuts no target off. A failure names its hop
//! ([`EngineError::Hop`]); a locked vault and a cancel stay what they are.
//!
//! The first connection of all goes through the proxy its entry names (RC-130-76): the jump
//! host's in front, or the target's own without one. The proxy is read before anything is
//! dialled, and there is no other try without it. The target's name goes to it as it is.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use rc_remote::{
    SshSession,
    ssh::{AuthKind, SessionOptions, SshTarget},
};
use tokio_util::sync::CancellationToken;

use crate::{
    Connection, ConnectionKind, Engine, EngineError, HopLabel, MAX_JUMPS, SecretKind,
    secret_sources::LeaseClaim,
    sessions::{EngineCredentials, EngineGate, Route, SessionPrefs, Way},
};

use super::proxies::{OutwardProxy, proxy_id_of};

/// What carries a session of a chain to its server.
enum Carrier<'a> {
    /// A TCP connection of this computer: no proxy is chosen.
    Direct,
    Proxy(&'a rc_remote::ssh::Proxy),
    /// The session of the jump host in front.
    Hop(Arc<SshSession>),
}

impl<'a> Carrier<'a> {
    /// For the first session of a chain through `proxy`, or a later one over `via`.
    fn of(via: Option<Arc<SshSession>>, proxy: Option<&'a OutwardProxy>) -> Self {
        match (via, proxy) {
            (Some(via), _) => Self::Hop(via),
            (None, Some(proxy)) => Self::Proxy(&proxy.dial),
            (None, None) => Self::Direct,
        }
    }
}

/// How a chain signs in, the same for each of its sessions but the last.
#[derive(Clone, Copy)]
pub(super) struct Login<'a> {
    /// Whether a locked vault may open the unlock dialog.
    pub announce: bool,
    pub cancel: &'a CancellationToken,
    /// What uses the secrets sources lend.
    pub leases: &'a Arc<LeaseClaim>,
    /// Whether the last session offers its connection's stored key and nothing else (RC-130-82).
    pub key_alone: bool,
}

impl Engine {
    /// A new session for the SSH connection `connection`, through its jump hosts when it names
    /// one, outside the pool; and the way it took.
    pub(super) async fn open_chain(
        &self,
        connection: Connection,
        login: Login<'_>,
    ) -> Result<(SshSession, Way), EngineError> {
        let chain = self.db()?.jump_chain(connection.id).await?;
        if chain.len() > MAX_JUMPS {
            return Err(
                rc_db::connections::ConnectionError::JumpChainTooLong { max: MAX_JUMPS }.into(),
            );
        }
        let total = chain.len() + 1;
        let hops: Vec<String> = chain.iter().map(|hop| hop.name.clone()).collect();
        // Before the first connection: without the chosen proxy there is none.
        let proxy = match self.proxy_for(&chain, &connection, login.announce).await {
            Ok(proxy) => proxy,
            Err(error) => {
                return Err(match chain.first() {
                    Some(hop) => error.at_hop(&HopLabel {
                        index: 1,
                        total,
                        name: hop.name.clone(),
                    }),
                    None => error,
                });
            }
        };
        let mut stops = Vec::with_capacity(chain.len());
        let mut via: Option<Arc<SshSession>> = None;
        for (index, hop) in chain.into_iter().enumerate() {
            let label = HopLabel {
                index: index + 1,
                total,
                name: hop.name.clone(),
            };
            if hop.kind != ConnectionKind::Ssh {
                return Err(rc_db::connections::ConnectionError::JumpNeedsSsh.into());
            }
            let hop = self.with_shared_user(hop).await?;
            let session = self
                .hop_session(
                    &hop,
                    Carrier::of(via.take(), proxy.as_ref()),
                    Some(label.clone()),
                    Login {
                        key_alone: false,
                        ..login
                    },
                )
                .await
                .map_err(|error| error.at_hop(&label))?;
            via = Some(Arc::new(session));
            stops.push(hop);
        }
        let label = (total > 1).then(|| HopLabel {
            index: total,
            total,
            name: connection.name.clone(),
        });
        let session = self
            .hop_session(&connection, Carrier::of(via, proxy.as_ref()), label, login)
            .await?;
        let entry = proxy.as_ref().map(|proxy| &proxy.entry);
        let route = Some(Route::to(&stops, &connection).behind(entry));
        Ok((session, Way { hops, route }))
    }

    /// The proxy of a chain, ready to be dialled; `None` when its first entry names none.
    async fn proxy_for(
        &self,
        chain: &[Connection],
        target: &Connection,
        announce: bool,
    ) -> Result<Option<OutwardProxy>, EngineError> {
        let Some(proxy) = proxy_id_of(chain, target)? else {
            return Ok(None);
        };
        let first = chain.first().unwrap_or(target);
        self.outward_proxy(proxy, first, announce).await.map(Some)
    }

    /// The jump host `connection` with the user of its shared credential when it names none, as
    /// a login takes it ([`Engine::login_connection`] without marking it used).
    pub(super) async fn with_shared_user(
        &self,
        mut connection: Connection,
    ) -> Result<Connection, EngineError> {
        if connection.username.is_none()
            && let Some(credential) = self.shared_credential(connection.id).await?
        {
            connection.username = credential.username;
        }
        Ok(connection)
    }

    /// One session of a chain: `connection`'s, carried by `carrier`, with its own settings,
    /// its own secrets and the trust store's verdict labelled with `hop`.
    async fn hop_session(
        &self,
        connection: &Connection,
        carrier: Carrier<'_>,
        hop: Option<HopLabel>,
        login: Login<'_>,
    ) -> Result<SshSession, EngineError> {
        let Login {
            announce,
            cancel,
            leases,
            key_alone,
        } = login;
        let mut prefs: SessionPrefs = self.session_prefs(connection.id).await?;
        if key_alone {
            prefs.auth_order = vec![AuthKind::Key];
        }
        // The user name goes first: a source that may lend an account is asked before.
        let mut kinds = Vec::new();
        if Self::password_logs_in(connection) && prefs.auth_order.contains(&AuthKind::Password) {
            kinds.push(SecretKind::Password);
        }
        if prefs.auth_order.contains(&AuthKind::Key) {
            kinds.push(SecretKind::Key);
        }
        let lent = Box::pin(self.lent_login(connection, &kinds, announce, leases)).await?;
        let target = SshTarget {
            host: connection.host.clone(),
            port: connection.port,
            user: lent
                .user
                .clone()
                .or_else(|| connection.username.clone())
                .unwrap_or_default(),
        };
        let totp_prompt = prefs.totp_pattern();
        let options = SessionOptions {
            keepalive: Duration::from_secs(u64::from(prefs.keepalive_secs)),
            auth_order: prefs.auth_order,
            agents: self.agent_sources().await?,
            agent_fingerprint: prefs.agent_fingerprint,
            own_key: connection.key.as_ref().map(|key| key.fingerprint.clone()),
            max_agent_keys: self.agent_max_keys().await,
            totp_prompt,
            use_certificates: self.setting_on(crate::settings::SSH_CERTIFICATES_KEY).await,
            ..SessionOptions::default()
        };
        let gate = Arc::new(EngineGate {
            engine: self.clone(),
            hop,
        });
        let credentials = EngineCredentials {
            engine: self.clone(),
            connection: connection.id,
            key_path: connection.key_path.clone(),
            password_login: Self::password_logs_in(connection),
            announce,
            lent,
            leases: Arc::clone(leases),
            source_failure: Mutex::default(),
        };
        let session = match carrier {
            Carrier::Direct => {
                SshSession::connect(&target, &options, gate, &credentials, cancel).await
            }
            Carrier::Proxy(proxy) => {
                SshSession::connect_through(proxy, &target, &options, gate, &credentials, cancel)
                    .await
            }
            Carrier::Hop(via) => {
                SshSession::connect_via(via, &target, &options, gate, &credentials, cancel).await
            }
        };
        let session = session.map_err(|error| credentials.reason(error))?;
        self.announce_lent_account(connection, &credentials.lent);
        Ok(session)
    }
}

impl EngineError {
    /// This failure of the jump host `hop`, named by it; a locked vault and a cancel stay as they
    /// are - the GUI answers them the same whichever hop met them.
    pub(crate) fn at_hop(self, hop: &HopLabel) -> Self {
        match self {
            Self::VaultLocked | Self::Cancelled | Self::Hop { .. } => self,
            other => Self::Hop {
                hop: hop.name.clone(),
                index: hop.index,
                total: hop.total,
                source: Box::new(other),
            },
        }
    }
}

#[cfg(test)]
#[path = "sessions_chain_tests.rs"]
mod tests;
