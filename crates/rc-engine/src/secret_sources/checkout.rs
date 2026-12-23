//! The checkout of a secret a vault lends (RC-100-38), and what a running session takes of it.
//!
//! When the system wants a reason (`checkout.reason_required`) and none is held for the connection,
//! the connect fails with `secret_source_reason_needed`; for the person's own call the engine
//! announces [`EngineEvent::CheckoutReasonNeeded`], the window asks for one and hands it over with
//! `secrets.checkout_reason` (`GuiOnly`), and the next connect passes it on. The reason is kept for
//! the connection until rCommander ends, or used up by one checkout while
//! `vault.checkout_keep_reason` is off. MCP never gives a reason: an agent's connect through a
//! connection the person mapped checks out as the person's does, and one that needs a reason fails
//! with the code.

use std::sync::Arc;

use rc_plugin_api::secrets::{LeaseTarget, REASON_REQUIRED};
use rc_plugin_types::Failure;
use rc_vault::SecretString;
use tokio::sync::OwnedMutexGuard;

use super::{
    LentSecret, LoadedSource, SecretSourceError, SecretSourceRef, SecretSourcesOutcome,
    commands::answer,
    leases::{LeaseClaim, Lending, LentAs, unix_now},
};
use crate::recover::LogPanic as _;
use crate::{ConnectionId, Engine, EngineError, EngineEvent, Outcome, SecretRef};

/// The setting that keeps a connection's checkout reason for its later checkouts.
pub const CHECKOUT_KEEP_REASON_KEY: &str = "vault.checkout_keep_reason";

/// The longest reason `secrets.checkout_reason` takes: what the host hands to a plugin.
pub const MAX_CHECKOUT_REASON_CHARS: usize = rc_plugin_host::MAX_REASON_CHARS;

/// `reason` as `secrets.checkout_reason` keeps it: trimmed, `None` for nothing; refused when it is
/// too long or holds a control character.
pub(crate) fn checked_reason(reason: &str) -> Result<Option<String>, EngineError> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Ok(None);
    }
    if reason.chars().count() > MAX_CHECKOUT_REASON_CHARS || reason.chars().any(char::is_control) {
        return Err(SecretSourceError::Invalid {
            reason: "the checkout reason is too long or holds a control character",
        }
        .into());
    }
    Ok(Some(reason.to_owned()))
}

/// Why a checkout lent nothing.
enum Unlent {
    /// The claim it was for ended meanwhile; what was lent went back.
    Ended,
    Failed(Arc<LoadedSource>, Failure),
}

impl Engine {
    /// The lent secret `reference` points to, from `source`, which lends: checked out now for
    /// `target`, the person's reason passed on; held for `claim`. `turn` is the connection's place
    /// in the line of its checkouts.
    ///
    /// The call to the source runs to its end even when the login that wants it is given up: what
    /// the vault lends then goes back at once, for nobody else knows of it.
    pub(super) async fn checkout_secret(
        &self,
        reference: &SecretSourceRef,
        source: LoadedSource,
        mut target: LeaseTarget,
        announce: bool,
        claim: &LeaseClaim,
        turn: OwnedMutexGuard<()>,
    ) -> Result<LentSecret, EngineError> {
        let leases = &self.inner.remotes.leases;
        let connection = reference.connection_id;
        let reason = leases.reason(connection);
        let told = source.lends_for_target();
        if told {
            target.address = self.target_address(connection, &target).await;
        }
        let name = source.name.clone();
        let under_way = leases.returns.begin();
        let (engine, order) = (self.clone(), reference.clone());
        let (claimant, given) = (claim.claimant(), reason.clone());
        let checkout = tokio::spawn(async move {
            let _turn = turn;
            let _under_way = under_way;
            let source = Arc::new(source);
            let lease = source
                .checkout(&order.entry_id, order.kind, given.as_deref(), &target)
                .await
                .map_err(|failure| Unlent::Failed(Arc::clone(&source), failure))?;
            engine.remember_secret(&lease.value);
            let lent = LentSecret {
                value: lease.value.clone(),
                user: lease.user.clone(),
            };
            let lending = Lending {
                lease,
                name: source.name.clone(),
                target: told.then_some(target),
                lender: source.network.is_some().then_some(source),
            };
            let leases = &engine.inner.remotes.leases;
            if let Some(unused) = leases.hold(&order, lending, claimant) {
                engine.give_back(vec![unused]).await;
                return Err(Unlent::Ended);
            }
            Ok(lent)
        });
        let lent = match checkout.await.log_panic("engine.secret_checkout") {
            Ok(lent) => lent,
            Err(_) => {
                return Err(SecretSourceError::Failed {
                    name,
                    code: "plugin_failed".to_owned(),
                    words: None,
                }
                .into());
            }
        };
        match lent {
            Ok(lent) => {
                if reason.is_some() && !self.setting_on(CHECKOUT_KEEP_REASON_KEY).await {
                    leases.set_reason(connection, None);
                }
                let secret = SecretRef {
                    connection,
                    kind: reference.kind,
                };
                let user = lent.user.clone();
                claim.note(secret, LentAs { source: name, user });
                Ok(lent)
            }
            Err(Unlent::Ended) => Err(EngineError::Cancelled),
            Err(Unlent::Failed(_, failure)) if failure.code() == Some(REASON_REQUIRED) => {
                tracing::debug!(%connection, "a PAM system wants a reason for the checkout");
                // Never for an agent's call: no prompt opens for MCP (`read_guard::from_mcp`).
                if announce && !crate::read_guard::from_mcp() {
                    self.publish(EngineEvent::CheckoutReasonNeeded { connection });
                }
                Err(SecretSourceError::ReasonNeeded { name }.into())
            }
            Err(Unlent::Failed(source, failure)) => {
                tracing::debug!(%connection, "a PAM system did not lend the secret");
                Err(self.source_failed(&source, &failure, announce).await)
            }
        }
    }

    /// The secret `secret` for the running session of `claim`: `sudo`'s password, a login script's.
    /// What the session logged in with, while it stands. A lease that has ended is not replaced by
    /// another account's: the session stays who it is.
    ///
    /// # Errors
    ///
    /// As [`Engine::resolve_secret`]; the lent account has ended, or the source lends another one
    /// now ([`SecretSourceError::LeaseEnded`]).
    pub(crate) async fn session_secret(
        &self,
        secret: SecretRef,
        claim: &LeaseClaim,
    ) -> Result<Option<SecretString>, EngineError> {
        let leases = &self.inner.remotes.leases;
        let ended = |lent: LentAs| SecretSourceError::LeaseEnded { name: lent.source };
        if let Some(lent) = claim.lent(secret) {
            if let Some(value) = leases.own(secret, unix_now(), claim.claimant()) {
                return Ok(Some(value));
            }
            if lent.user.is_some() {
                return Err(ended(lent).into());
            }
        }
        let account = claim.account(secret.connection);
        let value = self.secret_for(secret, true, claim).await?;
        if let Some(lent) = claim.lent(secret)
            && lent.user.is_some()
        {
            let logged_in = match account {
                Some(account) => Some(account),
                None => self.db()?.connection(secret.connection).await?.username,
            };
            if lent.user != logged_in {
                let other = leases.leave(secret, claim.claimant());
                self.give_back(other).await;
                return Err(ended(lent).into());
            }
        }
        Ok(value)
    }

    /// `secrets.checkout_reason`: the reason the next checkout of connection `id` hands over;
    /// an empty one forgets it.
    pub(crate) async fn set_checkout_reason(
        &self,
        id: ConnectionId,
        reason: &str,
    ) -> Result<Outcome, EngineError> {
        let reason = checked_reason(reason)?;
        // Only a stored connection maps a source; a quick one has nothing to lend for.
        self.db()?.connection(id).await?;
        let held = reason.is_some();
        self.inner.remotes.leases.set_reason(id, reason);
        Ok(answer(SecretSourcesOutcome::Reason {
            connection_id: id,
            held,
        }))
    }
}

#[cfg(test)]
#[path = "checkout_tests.rs"]
mod tests;
