//! The parameters of `proxies.save` (RC-130-76); the group's rows and variants stand with the
//! connection tree's (`connections.rs`).

use serde::{Deserialize, Serialize};

use crate::{ProxyDraft, ProxyId, ProxyPatch, SecretParam};

/// What `proxies.save` does to the proxy's own fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProxyFields {
    /// A new proxy.
    Create { proxy: ProxyDraft },
    /// The changes to a stored one; an empty patch changes no field.
    Update {
        id: ProxyId,
        #[serde(default)]
        patch: ProxyPatch,
    },
}

/// The change of a proxy's stored password. A value is never echoed back: `Debug` and serde
/// write `[redacted]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum ProxySecret {
    Set { value: SecretParam },
    Clear,
}

/// The parameters of `proxies.save`: a proxy's fields and its password, both or neither; the
/// password only from the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveProxyRequest {
    pub fields: ProxyFields,
    /// Left out, the stored password stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<ProxySecret>,
}

impl SaveProxyRequest {
    /// Whether it stores a password, so the vault must be open.
    #[must_use]
    pub fn stores_secrets(&self) -> bool {
        matches!(self.password, Some(ProxySecret::Set { .. }))
    }
}
