//! `plugins.revoke_key` and `plugins.revoke_digest` (RC-120-25): taking trust back from the
//! Plugins page. A key a person confirmed is revoked by its fingerprint - every package it signs
//! is refused from then on, the installed ones included - and one installed version is withdrawn
//! by its content digest, whoever signed it. Both are `GuiOnly`, as the trust they take back.
//!
//! The database is the record (`plugin_keys.revoked_at`, `plugin_digest_revocations`); the state
//! file follows at once and `PluginsChanged` is announced, so a plugin that runs is unloaded: the
//! window drops its loaded viewers and loads them again for the next document, and every other
//! loader (a secret source, an inventory) lists the plugins anew for each call. A revoked key is
//! never trusted again by a later install (`trust_plugin_key` keeps the row), and a revoked
//! entry stays visible: the plugin is listed with `plugin_key_revoked` or
//! `plugin_digest_revoked` as the reason its version does not verify.

use super::{PluginAdminError, PluginsOutcome};
use crate::{Engine, EngineError, EngineEvent, Outcome};

/// The most characters of a withdrawal's reason kept; the rest is cut.
const MAX_REASON_CHARS: usize = 200;

fn answer(outcome: PluginsOutcome) -> Outcome {
    Outcome::Plugins(Box::new(outcome))
}

impl Engine {
    /// `plugins.revoke_key`: the confirmed key with `fingerprint` is revoked; a key revoked
    /// already answers `revoked: false` and changes nothing. A fingerprint no person confirmed -
    /// a compiled-in root among them - is `plugin_key_not_found`.
    pub(crate) async fn revoke_plugin_key(
        &self,
        fingerprint: &str,
    ) -> Result<Outcome, EngineError> {
        self.plugin_desk()?;
        let db = self.db()?;
        let stored = db
            .plugin_keys()
            .await?
            .into_iter()
            .find(|key| key.fingerprint == fingerprint)
            .ok_or_else(|| PluginAdminError::KeyNotFound {
                fingerprint: fingerprint.to_owned(),
            })?;
        let revoked = db.revoke_plugin_key(&stored.fingerprint).await?;
        if revoked {
            self.trust_taken_back().await?;
        }
        Ok(answer(PluginsOutcome::KeyRevoked {
            fingerprint: stored.fingerprint,
            revoked,
        }))
    }

    /// `plugins.revoke_digest`: the installed `version` of plugin `id` is withdrawn by its
    /// content digest, with `reason` (trimmed, at most `MAX_REASON_CHARS`); one withdrawn
    /// already answers `revoked: false`. A version that is not installed is `plugin_not_found`:
    /// only a digest the plugin folder holds is ever stored.
    pub(crate) async fn revoke_plugin_digest(
        &self,
        id: &str,
        version: &str,
        reason: Option<&str>,
    ) -> Result<Outcome, EngineError> {
        self.plugin_desk()?;
        let state = self.plugin_state().await?;
        let digest = self
            .plugin_inventory(&state)
            .await?
            .into_iter()
            .find(|entry| entry.id == id && entry.version == version)
            .and_then(|entry| entry.digest)
            .ok_or_else(|| PluginAdminError::NotFound { id: id.to_owned() })?;
        let reason = reason
            .map(str::trim)
            .filter(|reason| !reason.is_empty())
            .map(|reason| reason.chars().take(MAX_REASON_CHARS).collect::<String>());
        let revoked = self
            .db()?
            .revoke_plugin_digest(&digest, reason.as_deref())
            .await?;
        if revoked {
            self.trust_taken_back().await?;
        }
        Ok(answer(PluginsOutcome::DigestRevoked {
            id: id.to_owned(),
            version: version.to_owned(),
            digest,
            revoked,
        }))
    }

    /// The state file written from the database and the change announced: what the revocation
    /// refuses stops loading now.
    async fn trust_taken_back(&self) -> Result<(), EngineError> {
        self.sync_plugin_state().await?;
        self.publish(EngineEvent::PluginsChanged);
        Ok(())
    }
}

#[cfg(test)]
#[path = "revoke_tests.rs"]
mod tests;
