//! The signature of a connection's requests (`sign` in the manifest, RC-130-09): which headers a
//! plugin may bring, which the host sets, and what of it is masked afterwards.

use std::{collections::VecDeque, sync::Mutex};

use rc_plugin_types::{Failure, FailureKind};
use reqwest::header::{self, HeaderMap, HeaderName, HeaderValue};
use secrecy::{ExposeSecret as _, SecretString};
use url::Url;
use zeroize::Zeroizing;

use super::{
    clock::Timestamp,
    markers::{self, Slots},
    sigv4::{self, Keys, Request},
};
use crate::{
    failure,
    manifest::{Sign, SignScheme},
    recover::LockOrRecover as _,
};

const DATE: &str = "x-amz-date";
const CONTENT_SHA256: &str = "x-amz-content-sha256";
const SECURITY_TOKEN: &str = "x-amz-security-token";
/// The headers the host sets beside those no plugin sets anywhere (`RESERVED_HEADERS`).
const HOST_HEADERS: [&str; 5] = [
    "host",
    "authorization",
    DATE,
    CONTENT_SHA256,
    SECURITY_TOKEN,
];
/// Every header of this family is signed.
const SIGNED_FAMILY: &str = "x-amz-";
/// What is signed beside `host` and the family: what the body is said to be.
const ALSO_SIGNED: [&str; 2] = ["content-type", "content-md5"];
/// How many signatures of earlier requests stay masked: a server may repeat one in a later answer.
const RECENT_SIGNATURES: usize = 16;
const MAX_REGION_CHARS: usize = 64;

/// Signs every request of one connection.
pub(super) struct Signer {
    keys: Keys,
    region: String,
    service: String,
    /// The slots the keys came from: filled into no marker.
    slots: Vec<String>,
    recent: Mutex<VecDeque<String>>,
}

impl Signer {
    /// The signer of `grant` for `region`, what the person entered in the field the grant names.
    /// Its slots are taken out of `secrets`, so no marker can be filled with one.
    ///
    /// # Errors
    ///
    /// `plugin_secret_missing` when the key id or the secret key is not stored or no key id,
    /// `plugin_sign_region` when the region is no plain name.
    pub(super) fn new(
        grant: &Sign,
        region: &str,
        secrets: &mut Vec<(String, SecretString)>,
    ) -> Result<Self, Failure> {
        // The one scheme of the contract; another one has to be decided here.
        let SignScheme::AwsSigV4 = grant.scheme;
        let region = region.trim();
        if region.is_empty()
            || region.len() > MAX_REGION_CHARS
            || !region
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        {
            return Err(failure::coded(
                FailureKind::BadData,
                failure::codes::PLUGIN_SIGN_REGION,
            ));
        }
        let mut take = |slot: &str| {
            let at = secrets.iter().position(|(name, _)| name == slot)?;
            let (_, value) = secrets.swap_remove(at);
            (!value.expose_secret().is_empty()).then_some(value)
        };
        let key_id = take(&grant.key_id);
        let secret = take(&grant.secret);
        let token = grant.token.as_deref().and_then(&mut take);
        let key_id = key_id
            .filter(|key_id| {
                key_id
                    .expose_secret()
                    .bytes()
                    .all(|byte| byte.is_ascii_graphic() && !matches!(byte, b'/' | b',' | b'='))
            })
            .ok_or_else(markers::missing)?;
        Ok(Self {
            keys: Keys {
                key_id,
                secret: secret.ok_or_else(markers::missing)?,
                token,
            },
            region: region.to_owned(),
            service: grant.service.clone(),
            slots: grant.slots().map(str::to_owned).collect(),
            recent: Mutex::new(VecDeque::with_capacity(RECENT_SIGNATURES)),
        })
    }

    /// Whether the host sets `name` itself. A [`HeaderName`] is lower case, however it was written.
    pub(super) fn sets(name: &HeaderName) -> bool {
        HOST_HEADERS.contains(&name.as_str())
    }

    /// Whether `value` names a slot the signature is made from.
    pub(super) fn named_in(&self, value: &str) -> bool {
        self.slots
            .iter()
            .any(|slot| markers::names_slot(value, slot))
    }

    /// Sets the host's headers in `headers` and signs; answers the signature. A signed header is
    /// sent in the form it is signed in, so a server that does not trim it agrees too.
    pub(super) fn sign(
        &self,
        method: &str,
        url: &Url,
        headers: &mut HeaderMap,
        payload_hash: &str,
        time: Timestamp,
    ) -> Result<String, Failure> {
        let value = |text: &str| HeaderValue::from_str(text).map_err(|_| markers::missing());
        headers.insert(DATE, value(&time.amz())?);
        headers.insert(CONTENT_SHA256, value(payload_hash)?);
        if let Some(token) = &self.keys.token {
            let mut token = value(token.expose_secret())?;
            token.set_sensitive(true);
            headers.insert(SECURITY_TOKEN, token);
        }
        let mut signed = vec![("host".to_owned(), Zeroizing::new(host(url)))];
        for (name, value) in headers.iter_mut() {
            if !name.as_str().starts_with(SIGNED_FAMILY) && !ALSO_SIGNED.contains(&name.as_str()) {
                continue;
            }
            let bad = || failure::bad_output("header");
            let text = sigv4::trimmed(value.to_str().map_err(|_| bad())?);
            let sensitive = value.is_sensitive();
            *value = HeaderValue::from_str(text.as_str()).map_err(|_| bad())?;
            value.set_sensitive(sensitive);
            signed.push((name.as_str().to_owned(), text));
        }
        let request = Request {
            method,
            url,
            headers: &signed,
            payload_hash,
        };
        let signed = sigv4::sign(&request, &self.keys, &self.region, &self.service, time);
        let mut authorization = value(signed.authorization.as_str())?;
        authorization.set_sensitive(true);
        headers.insert(header::AUTHORIZATION, authorization);
        let mut recent = self.recent.lock_or_recover("http.recent_signatures");
        if recent.len() == RECENT_SIGNATURES {
            recent.pop_front();
        }
        recent.push_back(signed.signature.clone());
        Ok(signed.signature)
    }

    /// `text` with the keys, the values of `slots`, `signature` and the recent signatures masked;
    /// `None` when it holds none of them. The key id only with `key_id`: it is no secret, and in
    /// an answer that succeeded the same letters may be part of a file's name (RC-130-54).
    pub(super) fn masked(
        &self,
        text: &[u8],
        slots: &Slots,
        signature: Option<&str>,
        key_id: bool,
    ) -> Option<Vec<u8>> {
        let recent: Vec<String> = {
            let recent = self.recent.lock_or_recover("http.recent_signatures");
            recent.iter().cloned().collect()
        };
        let keys = [
            key_id.then_some(&self.keys.key_id),
            Some(&self.keys.secret),
            self.keys.token.as_ref(),
        ];
        let values: Vec<&[u8]> = keys
            .into_iter()
            .flatten()
            .chain(slots.iter().map(|(_, value)| value))
            .map(|value| value.expose_secret().as_bytes())
            .chain(recent.iter().map(String::as_bytes))
            .chain(signature.map(str::as_bytes))
            .collect();
        super::mask::masked(text, &values)
    }
}

/// The `Host` header an HTTP client sends for `url`: the port only when it is not the scheme's.
fn host(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    }
}
