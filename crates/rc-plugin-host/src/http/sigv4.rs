//! AWS Signature Version 4, in the `Authorization` header (RC-130-09): the signature of one request
//! from its parts, nothing sent and nothing kept.
//!
//! After "Signature Calculations for the Authorization Header: Transferring Payload in a Single
//! Chunk" of the Amazon S3 developer guide. The path and the query are signed as the [`Url`] holds
//! them, which is what goes over the wire; that they are in AWS's form is `canonical.rs`' part. A
//! service other than S3 signs its path encoded a second time and is not served by this.

use hmac::{Hmac, KeyInit, Mac};
use secrecy::{ExposeSecret as _, SecretString};
use sha2::Sha256;
use url::Url;
use zeroize::{Zeroize as _, Zeroizing};

use super::clock::Timestamp;
use crate::compile_cache::sha256_hex;

const ALGORITHM: &str = "AWS4-HMAC-SHA256";
const TERMINATOR: &str = "aws4_request";

/// What a person stored for the connection.
pub(super) struct Keys {
    pub(super) key_id: SecretString,
    pub(super) secret: SecretString,
    /// The security token of temporary credentials; a header of its own (`x-amz-security-token`).
    pub(super) token: Option<SecretString>,
}

/// One request as it is sent.
pub(super) struct Request<'a> {
    pub(super) method: &'a str,
    pub(super) url: &'a Url,
    /// The headers to sign, `host` and `x-amz-date` among them, in the order they are sent.
    pub(super) headers: &'a [(String, Zeroizing<String>)],
    /// The body's SHA-256, lower-case hexadecimal.
    pub(super) payload_hash: &'a str,
}

/// A request's signature.
pub(super) struct Signed {
    /// The value of the `Authorization` header.
    pub(super) authorization: Zeroizing<String>,
    /// The signature alone, to be masked in what the server answers.
    pub(super) signature: String,
}

/// Signs `request` for `region` and `service` at `time`.
pub(super) fn sign(
    request: &Request<'_>,
    keys: &Keys,
    region: &str,
    service: &str,
    time: Timestamp,
) -> Signed {
    let (canonical, signed_headers) = canonical_request(request);
    let day = time.day();
    let scope = format!("{day}/{region}/{service}/{TERMINATOR}");
    let to_sign = format!(
        "{ALGORITHM}\n{}\n{scope}\n{}",
        time.amz(),
        sha256_hex(canonical.as_bytes())
    );
    let key = signing_key(&keys.secret, &day, region, service);
    let signature = hex::encode(&mac(&key[..], to_sign.as_bytes())[..]);
    let authorization = Zeroizing::new(format!(
        "{ALGORITHM} Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
        keys.key_id.expose_secret()
    ));
    Signed {
        authorization,
        signature,
    }
}

/// The canonical request, which holds the security token, and the names of the signed headers.
fn canonical_request(request: &Request<'_>) -> (Zeroizing<String>, String) {
    let mut names: Vec<String> = request
        .headers
        .iter()
        .map(|(name, _)| name.to_ascii_lowercase())
        .collect();
    names.sort();
    names.dedup();
    let signed_headers = names.join(";");
    let query = request.url.query().unwrap_or_default();
    // Large enough from the start, so no copy with the token is left behind by growing.
    let size = request
        .headers
        .iter()
        .map(|(name, value)| name.len() + value.len() + 2)
        .sum::<usize>()
        + request.url.as_str().len()
        + signed_headers.len()
        + request.payload_hash.len()
        + request.method.len()
        + 8;
    let mut text = Zeroizing::new(String::with_capacity(size));
    for line in [request.method, request.url.path(), query] {
        text.push_str(line);
        text.push('\n');
    }
    for name in &names {
        text.push_str(name);
        text.push(':');
        let values = request
            .headers
            .iter()
            .filter(|(other, _)| other.eq_ignore_ascii_case(name));
        // A header sent twice is one line, its values in the order they are sent.
        for (index, (_, value)) in values.enumerate() {
            if index > 0 {
                text.push(',');
            }
            text.push_str(&trimmed(value));
        }
        text.push('\n');
    }
    text.push('\n');
    text.push_str(&signed_headers);
    text.push('\n');
    text.push_str(request.payload_hash);
    (text, signed_headers)
}

/// A header's value without outer white space, its runs of spaces a single one.
pub(super) fn trimmed(value: &str) -> Zeroizing<String> {
    let mut text = Zeroizing::new(String::with_capacity(value.len()));
    for character in value.trim().chars() {
        if character != ' ' || !text.ends_with(' ') {
            text.push(character);
        }
    }
    text
}

/// The key of one day, region and service; every step of it wiped when dropped.
fn signing_key(
    secret: &SecretString,
    day: &str,
    region: &str,
    service: &str,
) -> Zeroizing<[u8; 32]> {
    let secret = secret.expose_secret();
    let mut start = Zeroizing::new(Vec::with_capacity(secret.len() + 4));
    start.extend_from_slice(b"AWS4");
    start.extend_from_slice(secret.as_bytes());
    let mut key = mac(&start, day.as_bytes());
    for part in [region, service, TERMINATOR] {
        key = mac(&key[..], part.as_bytes());
    }
    key
}

fn mac(key: &[u8], message: &[u8]) -> Zeroizing<[u8; 32]> {
    let mut mac =
        <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC takes a key of any length");
    mac.update(message);
    let mut bytes = mac.finalize().into_bytes();
    let mut key = Zeroizing::new([0_u8; 32]);
    key.copy_from_slice(&bytes[..]);
    bytes[..].zeroize();
    key
}

#[cfg(test)]
#[path = "sigv4_tests.rs"]
mod tests;
