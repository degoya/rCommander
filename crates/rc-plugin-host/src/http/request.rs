//! One request of a plugin on its way out and its answer on the way back: checked, its markers
//! filled, signed when its grant says so, sent, and read within the limits.

use std::time::Duration;

use rc_plugin_types::{Failure, FailureKind};
use reqwest::{
    Method,
    header::{self, HeaderMap, HeaderName, HeaderValue},
};
use url::Url;
use zeroize::Zeroizing;

use super::{HttpGrant, Target, canonical, clock::Timestamp, http, markers, signer::Signer};
use crate::{
    compile_cache::sha256_hex,
    failure::{self, codes},
};

/// The methods a plugin may send; anything else is refused before the request is built.
const METHODS: [&str; 6] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"];
/// The most headers one request may carry, and their size together.
const MAX_HEADERS: usize = 64;
const MAX_HEADER_BYTES: usize = 64 * 1024;
/// The largest body one request may carry (1 MiB, a window).
const MAX_BODY_BYTES: usize = 1024 * 1024;
/// The most answer headers handed back, and their size together; the rest are dropped.
const MAX_ANSWER_HEADERS: usize = 128;
const MAX_ANSWER_HEADER_BYTES: usize = 64 * 1024;
/// Headers the host sets itself: a plugin naming one could smuggle a second request or another
/// target past the check.
const RESERVED_HEADERS: [&str; 6] = [
    "host",
    "connection",
    "content-length",
    "transfer-encoding",
    "upgrade",
    "proxy-authorization",
];
/// How far apart a signed request's time and the server's may be: 15 minutes, S3's own limit.
const MAX_CLOCK_SKEW_SECONDS: u64 = 15 * 60;
/// What an S3 server names a request it refused for its time.
const SKEWED: &[u8] = b"<Code>RequestTimeTooSkewed</Code>";

/// A request that passed every check, its markers filled.
pub(super) struct Checked {
    method: Method,
    url: Url,
    headers: HeaderMap,
}

/// An answer whose body is still to be read.
pub(super) struct Reply {
    pub(super) response: reqwest::Response,
    /// The signature the request went out with.
    signature: Option<String>,
}

pub(super) fn too_large() -> Failure {
    failure::coded(FailureKind::BadData, codes::PLUGIN_REQUEST_TOO_LARGE)
}

pub(super) fn answer_too_large() -> Failure {
    failure::coded(FailureKind::BadData, codes::PLUGIN_HTTP_TOO_LARGE)
}

pub(super) fn request_failed() -> Failure {
    failure::coded(FailureKind::Io, codes::PLUGIN_HTTP_FAILED)
}

fn bad() -> Failure {
    failure::coded(FailureKind::BadData, codes::PLUGIN_BAD_OUTPUT)
}

impl HttpGrant {
    /// Sends one request and reads its answer, at most `max_response_bytes` of it.
    pub(crate) async fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Vec<u8>,
    ) -> Result<http::HttpResponse, Failure> {
        // A marker is filled only once its request is known to go where the person confirmed.
        let target = self.target(url)?;
        if markers::named_in(&body) {
            return Err(markers::not_allowed());
        }
        let checked = self.checked(target, method, url, headers)?;
        if body.len() > MAX_BODY_BYTES {
            return Err(too_large());
        }
        let hash = self.signer.as_ref().map(|_| sha256_hex(&body));
        let reply = self
            .dispatch(checked, body, hash.as_deref(), self.timeout)
            .await?;
        self.answer(reply).await
    }

    /// The request a plugin asked for to `target`, which [`HttpGrant::target`] answered for `url`:
    /// the method one of the known ones, the headers within their limits and none of the host's,
    /// every marker filled. Nothing is sent before all of it holds.
    pub(super) fn checked(
        &self,
        target: Url,
        method: &str,
        url: &str,
        headers: &[(String, String)],
    ) -> Result<Checked, Failure> {
        if markers::named(url) {
            return Err(markers::not_allowed());
        }
        let method = METHODS
            .iter()
            .find(|known| **known == method)
            .and_then(|known| Method::from_bytes(known.as_bytes()).ok())
            .ok_or_else(bad)?;
        let url = match (&self.signer, &self.target) {
            (Some(_), Target::Entered { base, .. }) => canonical::target(base, url)?,
            _ => target,
        };
        let header_bytes: usize = headers
            .iter()
            .map(|(name, value)| name.len() + value.len())
            .sum();
        if headers.len() > MAX_HEADERS || header_bytes > MAX_HEADER_BYTES {
            return Err(too_large());
        }
        let mut map = HeaderMap::new();
        for (name, value) in headers {
            let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| bad())?;
            if RESERVED_HEADERS.contains(&name.as_str()) {
                return Err(bad());
            }
            // Twice the same header is one line to one server and the first or last one to
            // another: the plugin's own never stands beside one with a secret in it, and none is
            // signed as something the server does not read.
            if map.contains_key(&name) {
                return Err(bad());
            }
            if let Some(signer) = &self.signer {
                if Signer::sets(&name) {
                    return Err(bad());
                }
                if signer.named_in(value) {
                    return Err(markers::not_allowed());
                }
            }
            if !markers::named(value) {
                map.append(name, HeaderValue::from_str(value).map_err(|_| bad())?);
                continue;
            }
            if markers::NO_SECRET_HEADERS.contains(&name.as_str()) {
                return Err(markers::not_allowed());
            }
            let filled: Zeroizing<String> = markers::fill(value, &self.secrets)?;
            let mut value = HeaderValue::from_str(&filled).map_err(|_| bad())?;
            value.set_sensitive(true);
            map.append(name, value);
        }
        Ok(Checked {
            method,
            url,
            headers: map,
        })
    }

    /// Signs `checked` when the grant signs, and sends it at once; `limit` bounds the request with
    /// its answer. `payload_hash` is the SHA-256 of `body`; without one nothing is signed, and a
    /// grant that signs sends nothing then.
    pub(super) async fn dispatch(
        &self,
        checked: Checked,
        body: Vec<u8>,
        payload_hash: Option<&str>,
        limit: Duration,
    ) -> Result<Reply, Failure> {
        let Checked {
            method,
            url,
            mut headers,
        } = checked;
        let signature = match (&self.signer, payload_hash) {
            (Some(signer), Some(hash)) => {
                Some(signer.sign(method.as_str(), &url, &mut headers, hash, Timestamp::now())?)
            }
            (Some(_), None) => return Err(failure::host_failed("a request without its hash")),
            (None, _) => None,
        };
        let response = self
            .client
            .request(method, url)
            .headers(headers)
            .body(body)
            .timeout(limit)
            .send()
            .await
            .map_err(|_| request_failed())?;
        Ok(Reply {
            response,
            signature,
        })
    }

    /// Reads the whole answer, at most `max_response_bytes` of it.
    ///
    /// # Errors
    ///
    /// `plugin_clock_wrong` when the server refused a signed request for its time.
    pub(super) async fn answer(&self, mut reply: Reply) -> Result<http::HttpResponse, Failure> {
        // The answer may be a secret: wiped when it is refused, and every buffer it outgrows.
        let mut body = Zeroizing::new(Vec::new());
        while let Some(chunk) = reply.response.chunk().await.map_err(|_| request_failed())? {
            if (body.len() + chunk.len()) as u64 > self.max_response_bytes {
                return Err(answer_too_large());
            }
            append(&mut body, &chunk);
        }
        if self.signer.is_some() && clock_refused(&reply.response, &body, Timestamp::now()) {
            return Err(failure::coded(
                FailureKind::Other,
                codes::PLUGIN_CLOCK_WRONG,
            ));
        }
        let refused = !reply.response.status().is_success() || is_error(&body);
        let (status, headers) = self.head(&reply, refused);
        if self.masks_answers
            && let Some(masked) = self.masked(&body, reply.signature.as_deref(), refused)
        {
            body = Zeroizing::new(masked);
        }
        Ok(http::HttpResponse {
            status,
            headers,
            body: std::mem::take(&mut *body),
        })
    }

    /// The status and the headers of an answer, as the plugin sees them; the key id is masked in
    /// one that `refused` the request.
    pub(super) fn head(&self, reply: &Reply, refused: bool) -> (u16, Vec<(String, String)>) {
        let mut size = 0;
        let headers = reply
            .response
            .headers()
            .iter()
            .filter_map(|(name, value)| Some((name.to_string(), value.to_str().ok()?.to_owned())))
            .take(MAX_ANSWER_HEADERS)
            .take_while(|(name, value)| {
                size += name.len() + value.len();
                size <= MAX_ANSWER_HEADER_BYTES
            })
            .map(|(name, value)| {
                let masked = self
                    .masks_answers
                    .then(|| self.masked(value.as_bytes(), reply.signature.as_deref(), refused))
                    .flatten();
                match masked {
                    Some(masked) => (name, String::from_utf8_lossy(&masked).into_owned()),
                    None => (name, value),
                }
            })
            .collect();
        (reply.response.status().as_u16(), headers)
    }
}

/// Whether `body` is an S3 error: the server may send one after a `200`, when a copy or an upload
/// failed that it had already begun to answer. Blanks it sent meanwhile stand before the text.
fn is_error(body: &[u8]) -> bool {
    let mut rest = body.trim_ascii_start();
    if rest.starts_with(b"<?")
        && let Some(end) = rest.windows(2).position(|pair| pair == b"?>")
    {
        rest = rest[end + 2..].trim_ascii_start();
    }
    rest.strip_prefix(b"<Error")
        .and_then(<[u8]>::first)
        .is_some_and(|next| matches!(next, b'>' | b'/') || next.is_ascii_whitespace())
}

/// Whether the server refused a signed request for its time: it says so, or its own clock, in the
/// answer's `Date`, is further from `now` than a signature may be - the answer to a `HEAD` has no
/// text to say it in, and not every server names it as S3 does.
fn clock_refused(response: &reqwest::Response, body: &[u8], now: Timestamp) -> bool {
    if !matches!(response.status().as_u16(), 400 | 401 | 403) {
        return false;
    }
    let server = response
        .headers()
        .get(header::DATE)
        .and_then(|date| date.to_str().ok())
        .and_then(Timestamp::from_http_date);
    server.is_some_and(|server| server.apart(now) > MAX_CLOCK_SKEW_SECONDS)
        || body.windows(SKEWED.len()).any(|window| window == SKEWED)
}

/// Appends `chunk` to `body`. A buffer too small is copied into a larger one, and the old one is
/// wiped as it is dropped - a `Vec` that grows by itself leaves its old bytes behind.
pub(super) fn append(body: &mut Zeroizing<Vec<u8>>, chunk: &[u8]) {
    if body.capacity() - body.len() < chunk.len() {
        let wanted = (body.len() + chunk.len()).max(body.capacity() * 2);
        let mut larger = Zeroizing::new(Vec::with_capacity(wanted));
        larger.extend_from_slice(body);
        *body = larger;
    }
    body.extend_from_slice(chunk);
}
