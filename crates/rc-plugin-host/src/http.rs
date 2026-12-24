//! `http` (capability `net_http`, contract 0.3.0, RC-100-33): one request from a secret source to
//! the loopback port its manifest grants, or (contract 0.4.0, RC-100-39) from an inventory to the
//! address the person entered for its source, with `{{secret:<slot>}}` markers filled in
//! (`markers.rs`).
//!
//! Adapted from rDownloader's `crates/rd-plugin-host/src/component/host_impls.rs`
//! (`controlled_http_request`) at commit 26c8592a6: the target checked against the grant before
//! anything leaves, no redirect followed (a redirect is the answer), the answer capped, the time
//! the service took credited back to the plugin. Not taken: domains, value templates, cookies -
//! a loopback bridge such as `bw serve` and an inventory's REST API need none of them, and the
//! first plugin that does brings them with its own checks (`docs/plugins.md`, "Capabilities and
//! rights"). The credit is bounded (RC-080-69): one request at most its time limit, one call at
//! most `runtime::HTTP_TIME_BUDGET` in all.
//!
//! A connection (contract 0.9.0, RC-130-09) reaches its entered address like an inventory, and two
//! things more: the host signs its requests when the manifest says `sign` (`signer.rs`,
//! `sigv4.rs`, `canonical.rs`), and bodies past a window go from a source and into a sink
//! (`streams.rs`). What its server answers is masked before the plugin sees it (`mask.rs`).
//! `request.rs` is the one way out for all of them.

use std::{
    borrow::Cow,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::Arc,
    time::{Duration, Instant},
};

use rc_plugin_types::{Failure, FailureKind};
use secrecy::{ExposeSecret as _, SecretString};
use tokio::sync::Semaphore;
use url::{Host, Origin, Url};

use crate::{
    bindings::{rcommander::plugin::types, secrets_world::rcommander::plugin::http},
    failure,
    host_impls::to_wit_failure,
    manifest::Sign,
    runtime::PluginStoreState,
};

mod canonical;
mod clock;
mod markers;
mod mask;
mod request;
mod signer;
mod sigv4;
mod streams;

#[cfg(test)]
pub(crate) mod fake_s3;

use markers::Slots;
use signer::Signer;
pub use streams::MAX_PART_BYTES;
use streams::{OWN_PART_BUFFERS, PART_BUFFERS};

/// Where one store's requests may go.
#[derive(Clone)]
enum Target {
    /// A secret source's loopback port (RC-100-33): plain HTTP to this machine.
    Loopback(u16),
    /// The address the person entered for an inventory source (RC-100-39): a relative address
    /// is resolved against it, and every request has to keep its scheme, host and port.
    Entered { base: Url, origin: Origin },
}

/// What one store may reach: a secret source's loopback port, or an inventory's entered address
/// with the values its markers are filled with.
#[derive(Clone)]
pub(crate) struct HttpGrant {
    target: Target,
    max_response_bytes: u64,
    /// One request's time limit: the most of its time credited back.
    timeout: Duration,
    client: reqwest::Client,
    /// The values of `{{secret:<slot>}}`; none for a secret source.
    secrets: Slots,
    /// The host's signature on every request; only ever a connection's.
    signer: Option<Arc<Signer>>,
    /// Answers are masked before the plugin sees them: a connection's.
    masks_answers: bool,
    /// The part buffers of the whole program ([`PART_BUFFERS`]).
    part_buffers: &'static Semaphore,
    /// Those of this grant, for all its stores ([`OWN_PART_BUFFERS`]).
    own_parts: Arc<Semaphore>,
}

impl HttpGrant {
    /// The grant for `port`; `timeout` bounds one request. A port no plugin may reach
    /// (rCommander's own MCP port) gets no grant at all: the secret source is built without one
    /// (`SecretsPlugin::new`), so its every request is denied.
    ///
    /// # Errors
    ///
    /// `plugin_host_failed` when the client cannot be built.
    pub(crate) fn new(
        port: u16,
        max_response_bytes: u64,
        timeout: Duration,
    ) -> Result<Self, Failure> {
        // `localhost` is this machine's loopback, never what a hosts file or DNS make of it.
        let loopback = [
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port),
            SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), port),
        ];
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .timeout(timeout)
            .resolve_to_addrs("localhost", &loopback)
            .build()
            .map_err(failure::host_failed)?;
        Ok(Self {
            target: Target::Loopback(port),
            max_response_bytes,
            timeout,
            client,
            secrets: Arc::from(Vec::new()),
            signer: None,
            masks_answers: false,
            part_buffers: &PART_BUFFERS,
            own_parts: Arc::new(Semaphore::new(OWN_PART_BUFFERS)),
        })
    }

    /// The grant of an inventory source (RC-100-39): requests to the scheme, host and port of
    /// `address`, the address the person entered and confirmed, its markers filled from
    /// `secrets`. HTTPS, or plain HTTP to this machine's loopback (an inventory in a local
    /// container) - never a token in clear over the network. `localhost` is this machine's
    /// loopback, as for a secret source.
    ///
    /// `tls` is the engine's TLS for the address (RC-100-40): the system roots, then the
    /// certificate the person trusted for its host and port (RC-070-02), so a self-signed one
    /// (a Proxmox node) passes only once a person trusted it. Without it the system roots alone
    /// decide; verification is never turned off.
    ///
    /// # Errors
    ///
    /// `plugin_http_denied` for any other address, `plugin_host_failed` when the client cannot
    /// be built.
    pub(crate) fn entered(
        address: &Url,
        secrets: Vec<(String, SecretString)>,
        tls: Option<rustls::ClientConfig>,
        max_response_bytes: u64,
        timeout: Duration,
    ) -> Result<Self, Failure> {
        if !entered_address_allowed(address) {
            return Err(failure::coded(
                FailureKind::AccessDenied,
                failure::codes::PLUGIN_HTTP_DENIED,
            ));
        }
        let mut builder = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(timeout);
        if is_loopback(address) {
            let port = address.port_or_known_default().unwrap_or(80);
            let loopback = [
                SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port),
                SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), port),
            ];
            builder = builder.no_proxy().resolve_to_addrs("localhost", &loopback);
        }
        if let Some(tls) = tls.filter(|_| address.scheme() == "https") {
            builder = builder.tls_backend_preconfigured(tls);
        }
        let client = builder.build().map_err(failure::host_failed)?;
        Ok(Self {
            target: Target::Entered {
                base: address.clone(),
                origin: address.origin(),
            },
            max_response_bytes,
            timeout,
            client,
            secrets: Arc::from(secrets),
            signer: None,
            masks_answers: false,
            part_buffers: &PART_BUFFERS,
            own_parts: Arc::new(Semaphore::new(OWN_PART_BUFFERS)),
        })
    }

    /// The grant of a connection (RC-130-09): [`Self::entered`], and every request signed when the
    /// manifest says `sign` - given here with what the person entered in the field `region` names.
    /// `secrets` are the connection's stored slots; those the signature is made from are filled
    /// into no marker. A connection to a refused loopback port ([`loopback_port`]) gets no grant.
    ///
    /// # Errors
    ///
    /// As [`Self::entered`]; `plugin_secret_missing` when a key the signature needs is not stored,
    /// `plugin_sign_region` when the region is no plain name.
    pub(crate) fn connection(
        address: &Url,
        mut secrets: Vec<(String, SecretString)>,
        sign: Option<(&Sign, &str)>,
        tls: Option<rustls::ClientConfig>,
        max_response_bytes: u64,
        timeout: Duration,
    ) -> Result<Self, Failure> {
        let signer = sign
            .map(|(grant, region)| Signer::new(grant, region, &mut secrets))
            .transpose()?
            .map(Arc::new);
        Ok(Self {
            signer,
            masks_answers: true,
            ..Self::entered(address, secrets, tls, max_response_bytes, timeout)?
        })
    }

    /// Whether the plugin gets every answer masked.
    #[cfg(test)]
    pub(crate) fn masks_answers(&self) -> bool {
        self.masks_answers
    }

    /// Whether `text` holds a value [`Self::mask`] masks, or what a masked answer left in its place:
    /// neither is a secret anybody can use.
    pub(crate) fn holds_masked(&self, text: &str) -> bool {
        text.contains(markers::MASK) || self.mask(text) != text
    }

    /// `text` with every value a marker may be filled with masked: for the plugin's log lines,
    /// its failures and its answers. For a connection also what its requests are signed with and
    /// their signatures, and all of it in the escaped forms a server's error text has.
    pub(crate) fn mask<'a>(&self, text: &'a str) -> Cow<'a, str> {
        if !self.masks_answers {
            return markers::mask(text, &self.secrets);
        }
        match self.masked(text.as_bytes(), None, true) {
            Some(masked) => Cow::Owned(String::from_utf8_lossy(&masked).into_owned()),
            None => Cow::Borrowed(text),
        }
    }

    /// The bytes of a connection's answer masked, the key id its requests are signed with only when
    /// `key_id` says so; `None` when nothing in them is masked.
    fn masked(&self, text: &[u8], signature: Option<&str>, key_id: bool) -> Option<Vec<u8>> {
        if let Some(signer) = &self.signer {
            return signer.masked(text, &self.secrets, signature, key_id);
        }
        let values: Vec<&[u8]> = self
            .secrets
            .iter()
            .map(|(_, value)| value.expose_secret().as_bytes())
            .collect();
        mask::masked(text, &values)
    }

    /// `url` when it is the granted target, without a user: for a secret source `http`, a
    /// loopback host and the granted port; for an inventory the entered address's scheme, host
    /// and port. An inventory may name a relative address (`/api/dcim/devices/`), resolved
    /// against the entered one: it never needs to know where its server is.
    fn target(&self, url: &str) -> Result<Url, Failure> {
        let denied = || {
            failure::coded(
                FailureKind::AccessDenied,
                failure::codes::PLUGIN_HTTP_DENIED,
            )
        };
        let url = match (Url::parse(url), &self.target) {
            (Ok(url), _) => url,
            (Err(url::ParseError::RelativeUrlWithoutBase), Target::Entered { base, .. }) => {
                base.join(url).map_err(|_| denied())?
            }
            (Err(_), _) => return Err(denied()),
        };
        if !url.username().is_empty() || url.password().is_some() {
            return Err(denied());
        }
        let granted = match &self.target {
            Target::Loopback(port) => {
                url.scheme() == "http"
                    && is_loopback(&url)
                    && url.port_or_known_default() == Some(*port)
            }
            Target::Entered { origin, .. } => url.origin() == *origin,
        };
        if !granted {
            return Err(denied());
        }
        Ok(url)
    }
}

/// Whether `url` names this machine's loopback: `localhost`, `127.0.0.1` or `[::1]`.
///
/// The same three names as the MCP server's `Host` check (`rc-mcp/src/http.rs`), there on a
/// header's text, here on a parsed URL; narrower than `rc_engine::forwards::is_loopback`, which
/// takes all of `127.0.0.0/8` for an address a forward binds to (RC-110-30: three rules, kept).
fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(address)) => address == Ipv4Addr::LOCALHOST,
        Some(Host::Ipv6(address)) => address == Ipv6Addr::LOCALHOST,
        None => false,
    }
}

/// Whether an inventory source may be given `address`: HTTPS with a host, or plain HTTP to the
/// loopback; no user, no password.
pub(crate) fn entered_address_allowed(address: &Url) -> bool {
    let scheme = match address.scheme() {
        "https" => address.host().is_some(),
        "http" => is_loopback(address),
        _ => false,
    };
    scheme && address.username().is_empty() && address.password().is_none()
}

/// The port `address` reaches on this machine's loopback, if it names the loopback: what is held
/// against the ports no plugin reaches.
pub(crate) fn loopback_port(address: &Url) -> Option<u16> {
    is_loopback(address)
        .then(|| address.port_or_known_default())
        .flatten()
}

/// A store without the grant has no `http` linked at all, unless its target is one no plugin
/// reaches (a refused port, no address entered): then this denies every request (and if the
/// linker and the store ever disagree).
impl http::Host for PluginStoreState {
    async fn request(
        &mut self,
        method: String,
        url: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    ) -> Result<http::HttpResponse, types::Failure> {
        let Some(grant) = self.http.clone() else {
            return Err(self.handed(failure::coded(
                FailureKind::AccessDenied,
                failure::codes::PLUGIN_HTTP_DENIED,
            )));
        };
        let over_budget =
            || failure::coded(FailureKind::Other, failure::codes::PLUGIN_HTTP_TIME_BUDGET);
        if !self.http_time_left() {
            return Err(self.handed(over_budget()));
        }
        // The service is waiting, not the plugin thinking (rDownloader's RA-HOST-05) - within
        // the request's time limit and the call's budget (RC-080-69).
        let started = Instant::now();
        // A stopped call waits for no more reading. What changes something at the server runs to its
        // answer, and what is sent after the stop takes back what the plugin began.
        let reads = matches!(method.as_str(), "GET" | "HEAD") && !self.cancelled();
        let request = grant.request(&method, &url, &headers, body);
        let answer = if reads {
            self.unless_cancelled(request).await
        } else {
            request.await
        };
        if !self.credit_http_time(started.elapsed(), grant.timeout) {
            return Err(self.handed(over_budget()));
        }
        answer.map_err(|failure| self.handed(failure))
    }
}

impl PluginStoreState {
    /// `failure` as the plugin gets it, its code remembered.
    fn handed(&mut self, failure: Failure) -> types::Failure {
        if let Some(code) = failure.code()
            && !self.handed_codes.iter().any(|known| known == code)
        {
            self.handed_codes.push(code.to_owned());
        }
        to_wit_failure(failure)
    }
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "http/signed_tests.rs"]
mod signed_tests;

#[cfg(test)]
#[path = "http/signed_live_tests.rs"]
mod signed_live_tests;
