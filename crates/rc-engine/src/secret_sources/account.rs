//! The account a secret source lends (RC-130-11): what it is told about the server a secret is
//! for, and the login as the account it answers.
//!
//! A source of contract 0.9.0 may lend an account of its own with the secret. The user name goes
//! to the server before any secret does, so such a source is asked before the login starts, and
//! the secret it lent logs in with it: one account, one lease. The name serves that session alone
//! and is stored nowhere; the window is told which account is used
//! ([`crate::EngineEvent::LentAccount`]).

use std::{net::IpAddr, time::Duration};

use rc_plugin_api::secrets::LeaseTarget;
use rc_plugin_host::codes;
use rc_vault::SecretString;

use super::{LeaseClaim, SecretSourceError};
use crate::{Connection, ConnectionId, Engine, EngineError, EngineEvent, SecretKind};

/// How long a server's name is looked up for a source that asks for its address.
const LOOKUP_LIMIT: Duration = Duration::from_secs(5);

/// A secret a source handed out, with the account it lent.
pub(crate) struct LentSecret {
    pub(crate) value: SecretString,
    pub(crate) user: Option<String>,
}

/// What a login takes from the sources that lend accounts; empty when none does.
#[derive(Default)]
pub(crate) struct LentLogin {
    /// The account to log in as, when it is another than the connection's.
    pub(crate) user: Option<String>,
    secrets: Vec<(SecretKind, SecretString)>,
}

impl LentLogin {
    /// The secret lent with the account; the login takes this one, never one read again.
    pub(crate) fn secret(&self, kind: SecretKind) -> Option<SecretString> {
        self.secrets
            .iter()
            .find(|(lent, _)| *lent == kind)
            .map(|(_, value)| value.clone())
    }
}

impl Engine {
    /// The secrets of `kinds` that `connection` takes from sources which may lend an account,
    /// and that account, all used by `claim`. Every other secret is left to its turn in the login.
    ///
    /// # Errors
    ///
    /// What [`Engine::secret_from_source`] fails with, and two sources that lend two accounts:
    /// one login cannot be both.
    pub(crate) async fn lent_login(
        &self,
        connection: &Connection,
        kinds: &[SecretKind],
        announce: bool,
        claim: &LeaseClaim,
    ) -> Result<LentLogin, EngineError> {
        let mut login = LentLogin::default();
        // A shared credential stands in for the connection's own secrets (RC-050-12).
        if connection.credential_id.is_some() {
            return Ok(login);
        }
        let mut account: Option<Option<String>> = None;
        for &kind in kinds {
            let Some(reference) = self.db()?.secret_source(connection.id, kind).await? else {
                continue;
            };
            let Ok(package) = self.source_package(&reference.source).await else {
                continue;
            };
            if !package.manifest.lends_for_target() {
                continue;
            }
            let lent = self
                .account_from_source(&reference, announce, claim)
                .await?;
            let user = lent.user.or_else(|| connection.username.clone());
            if account.as_ref().is_some_and(|other| *other != user) {
                return Err(SecretSourceError::Failed {
                    name: package.manifest.name,
                    code: codes::PLUGIN_BAD_OUTPUT.to_owned(),
                    words: None,
                }
                .into());
            }
            account = Some(user);
            login.secrets.push((kind, lent.value));
        }
        login.user = account.flatten().filter(|user| {
            // The connection's own name is no news.
            connection.username.as_ref() != Some(user)
        });
        Ok(login)
    }

    /// Tells the window that `connection` is logged in as an account a source lent.
    pub(crate) fn announce_lent_account(&self, connection: &Connection, login: &LentLogin) {
        if let Some(account) = &login.user {
            self.publish(EngineEvent::LentAccount {
                connection: connection.id,
                name: connection.name.clone(),
                account: account.clone(),
            });
        }
    }

    /// The server connection `id` names, as a source is told it; its address is looked up only
    /// for a source that asks ([`Engine::target_address`]).
    pub(super) async fn lease_target(&self, id: ConnectionId) -> Result<LeaseTarget, EngineError> {
        let connection = self.db()?.connection(id).await?;
        Ok(LeaseTarget {
            host: connection.host,
            address: None,
            port: connection.port,
            user: connection.username,
        })
    }

    /// The IP address of `target`, when rCommander knows it: the host is one, or its name
    /// resolves here. Behind a jump host or a proxy the name is that one's to resolve, so there is
    /// none (RC-130-76: no question for it leaves this computer).
    pub(super) async fn target_address(
        &self,
        id: ConnectionId,
        target: &LeaseTarget,
    ) -> Option<String> {
        let host = target.host.trim_start_matches('[').trim_end_matches(']');
        if let Ok(address) = host.parse::<IpAddr>() {
            return Some(address.to_string());
        }
        let db = self.db().ok()?;
        if db.connection(id).await.ok()?.proxy_id.is_some()
            || !db.jump_chain(id).await.ok()?.is_empty()
        {
            return None;
        }
        let lookup = tokio::net::lookup_host((host, target.port));
        let mut found = tokio::time::timeout(LOOKUP_LIMIT, lookup)
            .await
            .ok()?
            .ok()?;
        found.next().map(|address| address.ip().to_string())
    }
}
