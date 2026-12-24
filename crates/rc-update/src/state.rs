//! What an installation remembers about its updates between starts (RC-100-05, RC-100-07): the
//! replay floors, the last check and its result, the verified offer, and the versions whose
//! install failed. The engine keeps it as the one setting `update.state` (no schema row, like
//! `mcp.token`; no table, nothing that grows with use) and leaves it out of the export, since it
//! belongs to this installation.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{
    check::Floors,
    error::UpdateError,
    manifest::{Channel, UpdateManifest},
    offer::{Offer, is_newer},
};

/// The setting the state is stored under.
pub const STATE_KEY: &str = "update.state";

/// Most failed versions remembered; older ones fall out (a newer version clears them anyway).
const MAX_FAILED: usize = 8;

/// What a check read: its channel and its source (empty for the official releases).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct CheckedAt {
    pub channel: Channel,
    pub source: String,
}

/// The stored state; every field defaults, so a state from an older build still reads.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub struct UpdateState {
    /// The highest sequence accepted per channel; stored before anything acts on a check.
    #[serde(default)]
    pub floors: Floors,
    /// When the last check ended.
    #[serde(default, with = "crate::time::serde_rfc3339::option")]
    pub last_check: Option<Timestamp>,
    /// Its refusal's code, `None` when it went through.
    #[serde(default)]
    pub last_code: Option<String>,
    /// The verified offer of the last check that went through.
    #[serde(default)]
    pub offer: Option<Offer>,
    /// Where [`Self::offer`] was found; `None` for one an older build stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offered_at: Option<CheckedAt>,
    /// Versions whose install failed or was rolled back: never installed again by itself
    /// (RC-100-07) until a person asks or a newer version comes.
    #[serde(default)]
    pub failed: Vec<String>,
    /// The version whose "Updated to X" was shown, so it shows once (RC-100-06).
    #[serde(default)]
    pub announced: Option<String>,
}

impl UpdateState {
    /// The known offer, when a check at `at` that ended with `problem` says nothing against it:
    /// the check reached no answer about it - never a refusal of a manifest's integrity -, read
    /// the channel and the source the offer is from, and verified (`verified`) no manifest of the
    /// offer's own channel, which would speak for itself. Only a version newer than `running`.
    #[must_use]
    pub fn offer_kept(
        &self,
        running: &str,
        at: &CheckedAt,
        problem: Option<&UpdateError>,
        verified: &[UpdateManifest],
    ) -> Option<&Offer> {
        if problem.is_none_or(UpdateError::is_integrity) || self.offered_at.as_ref() != Some(at) {
            return None;
        }
        self.offer.as_ref().filter(|offer| {
            is_newer(&offer.version, running)
                && verified
                    .iter()
                    .all(|manifest| manifest.channel != offer.channel)
        })
    }

    /// Records a failed or rolled-back install of `version`.
    pub fn record_failure(&mut self, version: &str) {
        if !self.failed.iter().any(|failed| failed == version) {
            self.failed.push(version.to_owned());
        }
        while self.failed.len() > MAX_FAILED {
            self.failed.remove(0);
        }
    }

    /// Whether an install of `version` failed before.
    #[must_use]
    pub fn failed_before(&self, version: &str) -> bool {
        self.failed.iter().any(|failed| failed == version)
    }

    /// Reads a stored value; anything unreadable is a fresh state (a warning, never a failure:
    /// the floors start again from the manifests' expiry, which bounds a replay).
    #[must_use]
    pub fn from_value(value: Option<serde_json::Value>) -> Self {
        match value.map(serde_json::from_value::<Self>) {
            Some(Ok(state)) => state,
            Some(Err(error)) => {
                tracing::warn!(%error, "the stored update state cannot be read; it starts afresh");
                Self::default()
            }
            None => Self::default(),
        }
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
