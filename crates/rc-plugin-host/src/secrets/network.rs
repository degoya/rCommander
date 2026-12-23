//! What a secret source reaches over `http`, and what of its answers is masked.
//!
//! A source on this machine names its loopback port in the manifest (RC-100-33). A vault that
//! lends secrets answers on an address only the person knows (`net_http = { entered = true }`,
//! contract 0.9.0; RC-130-11): its requests go to that address alone, its access is named as
//! `{{secret:<slot>}}` markers the host fills in on the way out, as for an inventory
//! (`inventory/mod.rs`), and a value of that access in anything the source answers is masked, or
//! the answer refused.

use std::time::Duration;

use rc_plugin_types::{Failure, FailureKind};
use url::Url;

use super::SecretsOptions;
use crate::{
    bindings::rcommander::plugin::types,
    failure::{self, codes},
    http::{HttpGrant, loopback_port},
    manifest::{PluginManifest, net_http, net_http_entered, secret_slots},
    viewer::Ended,
};

/// A source's `http`; `None` denies every request: nothing granted, no address entered, or one
/// on a port no plugin reaches (rCommander's MCP port, RC-080-52).
pub(super) struct Network(Option<HttpGrant>);

impl Network {
    /// What `manifest` grants, with the address and the access of `options` for a source that
    /// needs them.
    ///
    /// # Errors
    ///
    /// `plugin_invalid` for a grant that does not read, `plugin_http_denied` for an address that
    /// is neither HTTPS nor this machine.
    pub(super) fn new(
        manifest: &PluginManifest,
        options: &SecretsOptions,
        timeout: Duration,
    ) -> Result<Self, Failure> {
        let invalid = || failure::coded(FailureKind::BadData, codes::PLUGIN_INVALID);
        let refused = |port: u16| options.refused_ports.contains(&port);
        let most = manifest.limits.max_response_bytes;
        if !net_http_entered(manifest).unwrap_or(false) {
            return net_http(manifest)
                .map_err(|_| invalid())?
                .filter(|grant| !refused(grant.loopback))
                .map(|grant| HttpGrant::new(grant.loopback, most, timeout))
                .transpose()
                .map(Self);
        }
        let Some(address) = options.address.as_deref() else {
            return Ok(Self(None));
        };
        let address = Url::parse(address)
            .map_err(|_| failure::coded(FailureKind::AccessDenied, codes::PLUGIN_HTTP_DENIED))?;
        if loopback_port(&address).is_some_and(refused) {
            return Ok(Self(None));
        }
        let slots = secret_slots(manifest).map_err(|_| invalid())?;
        let secrets = options
            .secrets
            .iter()
            .filter(|(slot, _)| slots.contains(slot))
            .cloned()
            .collect();
        // Not `entered`: this grant also masks the access in what the vault's server answers, before
        // the plugin reads it.
        HttpGrant::connection(&address, secrets, None, options.tls.clone(), most, timeout)
            .map(|grant| Self(Some(grant)))
    }

    pub(super) fn grant(&self) -> Option<HttpGrant> {
        self.0.clone()
    }

    /// `text` with every value of the source's access masked.
    fn mask(&self, text: &str) -> String {
        match &self.0 {
            Some(grant) => grant.mask(text).into_owned(),
            None => text.to_owned(),
        }
    }

    /// `text` as the window may show it.
    pub(super) fn mask_in_place(&self, text: &mut String) {
        *text = self.mask(text);
    }

    /// Whether `text` holds a value of the source's access or the mask that took its place in an
    /// answer (`[redacted]` is nobody's password): what goes back to the source, on to
    /// a server or into the book of the leases is refused then rather than masked.
    pub(super) fn holds_access(&self, text: &str) -> bool {
        self.0
            .as_ref()
            .is_some_and(|grant| grant.holds_masked(text))
    }

    /// The source's own failure masked before the host reads and cuts it, so a cut never leaves
    /// half a value behind.
    pub(super) fn masked<T>(
        &self,
        ended: Ended<Result<T, types::Failure>>,
    ) -> Ended<Result<T, types::Failure>> {
        match ended {
            Ended::Returned(Err(mut failure)) => {
                failure.code = failure.code.map(|code| self.mask(&code));
                for (_, value) in &mut failure.params {
                    self.mask_in_place(value);
                }
                Ended::Returned(Err(failure))
            }
            other => other,
        }
    }
}

#[cfg(test)]
#[path = "network_tests.rs"]
mod tests;
