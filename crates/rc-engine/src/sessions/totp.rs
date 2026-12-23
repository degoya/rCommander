//! The one-time code of a connection's seed (RC-060-08), as an SSH login and a login script's
//! `send_totp` step ask for it.
//!
//! The seed is the connection's own secret of kind [`SecretKind::TotpSeed`], read from the vault
//! only - a shared credential never stands in for it. The code is made from it at the moment it
//! is asked for and remembered for the MCP mask, as every secret read is, so neither the seed nor
//! a code still on a terminal screen reaches an agent.
//!
//! The licensed path: a reference of the same kind to an entry of a password manager
//! (`secret_sources`, the plugin field `totp` of RC-100-33) comes first, as a reference does for
//! every secret. The manager makes the code ([`Engine::code_from_source`]); its seed never
//! reaches rCommander, and a source without a licence refuses (`secret_source_unlicensed`).

use rc_remote::totp::TotpSeed;
use rc_vault::{ExposeSecret as _, SecretString};

use crate::{ConnectionId, Engine, EngineError, SecretKind, SecretRef};

impl Engine {
    /// The current code of connection `connection`: from the password manager its reference
    /// names, else made from its seed; `None` when it has neither. A locked vault is announced
    /// as the seed needed when `announce` is set, as for every secret.
    ///
    /// # Errors
    ///
    /// [`EngineError::VaultLocked`] while a seed is stored and the vault is locked; a stored
    /// value that is no seed ([`EngineError::TotpSeedInvalid`]); a source that does not hand
    /// out a code ([`EngineError::SecretSource`]); what reading a secret fails with.
    pub(crate) async fn totp_code(
        &self,
        connection: ConnectionId,
        announce: bool,
    ) -> Result<Option<SecretString>, EngineError> {
        if let Some(reference) = self
            .db()?
            .secret_source(connection, SecretKind::TotpSeed)
            .await?
        {
            let code = self.code_from_source(&reference, announce).await?;
            tracing::debug!(%connection, "a one-time code was taken from a secret source");
            return Ok(Some(code));
        }
        let secret = SecretRef {
            connection,
            kind: SecretKind::TotpSeed,
        };
        let Some(stored) = self.vault_secret(secret, announce).await? else {
            return Ok(None);
        };
        let seed = TotpSeed::parse(stored.expose_secret()).map_err(|error| {
            EngineError::TotpSeedInvalid {
                reason: error.to_string(),
            }
        })?;
        let code = seed.code_now();
        self.remember_secret(&code);
        tracing::debug!(%connection, "a one-time code was made");
        Ok(Some(code))
    }
}

/// Checks a seed about to be stored: `Ok` when it is one.
pub(crate) fn check_seed(value: &SecretString) -> Result<(), EngineError> {
    TotpSeed::parse(value.expose_secret())
        .map(drop)
        .map_err(|error| EngineError::TotpSeedInvalid {
            reason: error.to_string(),
        })
}

#[cfg(test)]
#[path = "totp_tests.rs"]
mod tests;
