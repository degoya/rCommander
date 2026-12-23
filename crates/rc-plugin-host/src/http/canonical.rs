//! The address of a signed request in the one form that is both signed and sent (RC-130-09):
//! every byte but the unreserved ones and the `/` of the path percent-encoded exactly once, the
//! query sorted.
//!
//! The rules are AWS's (`UriEncode`, "Create a canonical request" in the Amazon S3 developer
//! guide, "Signature Calculations for the Authorization Header"). An address is read as an
//! address: `%20` and a plain space are the same space, `+` is a plus sign and no space, and a `%`
//! that starts no escape is refused - the plugin meant either `%25` or something it did not say.
//! What an address parser would change on its way out - `.` and `..`, also written `%2e` or behind
//! a `%2F`, a backslash, a tab, a fragment - is refused, or already encoded when the parser sees
//! it. The built address is compared with what was meant once more before it is used.

use rc_plugin_types::Failure;
use url::Url;

use super::request::too_large;
use crate::failure;

/// The longest address a plugin may name: an S3 key of 1024 bytes, encoded, with a long query.
const MAX_ADDRESS_BYTES: usize = 16 * 1024;
/// Query parameters that carry a signature of their own; the host's is in the headers.
const RESERVED_PARAMETERS: &str = "x-amz-";

fn refused() -> Failure {
    failure::bad_output("address")
}

/// The address `raw` names at the server of `base`, encoded as it is signed. `raw` is absolute, or
/// relative to `base`; that an absolute one names the entered server is the grant's check
/// (`HttpGrant::target`) - here the server is `base`'s whatever `raw` says.
pub(super) fn target(base: &Url, raw: &str) -> Result<Url, Failure> {
    if raw.len() > MAX_ADDRESS_BYTES {
        return Err(too_large());
    }
    if raw
        .bytes()
        .any(|byte| byte.is_ascii_control() || byte == b'\\' || byte == b'#')
    {
        return Err(refused());
    }
    let absolute = raw
        .split_once("://")
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case(base.scheme()));
    let (written, query) = match absolute {
        Some((_, rest)) => {
            let end = rest.find(['/', '?']).unwrap_or(rest.len());
            if end == 0 {
                return Err(refused());
            }
            split_query(&rest[end..])
        }
        // A scheme without `//`, or a server of its own.
        None if raw.starts_with("//") || Url::parse(raw).is_ok() => return Err(refused()),
        None => split_query(raw),
    };
    let path = if written.starts_with('/') {
        path(written)?
    } else if absolute.is_some() {
        "/".to_owned()
    } else if written.is_empty() {
        path(base.path())?
    } else {
        let folder = base.path().rfind('/').map_or(0, |slash| slash + 1);
        path(&format!("{}{written}", &base.path()[..folder]))?
    };
    let query = canonical_query(query)?;
    let mut address = base.origin().ascii_serialization();
    address.push_str(&path);
    if !query.is_empty() {
        address.push('?');
        address.push_str(&query);
    }
    let url = Url::parse(&address).map_err(|_| refused())?;
    let unchanged = url.origin() == base.origin()
        && url.path() == path
        && url.query().unwrap_or_default() == query;
    if unchanged { Ok(url) } else { Err(refused()) }
}

fn split_query(text: &str) -> (&str, &str) {
    text.split_once('?').unwrap_or((text, ""))
}

/// `raw` with every segment encoded once. Empty segments stay: `a//b` is another object than `a/b`.
fn path(raw: &str) -> Result<String, Failure> {
    let bytes = decoded(raw)?;
    if bytes
        .split(|byte| *byte == b'/')
        .any(|segment| segment == b"." || segment == b"..")
    {
        return Err(refused());
    }
    Ok(encoded(&bytes, true))
}

/// The parameters encoded, then sorted by name and value, each with its `=`.
fn canonical_query(raw: &str) -> Result<String, Failure> {
    let mut pairs = Vec::new();
    for piece in raw.split('&').filter(|piece| !piece.is_empty()) {
        let (name, value) = piece.split_once('=').unwrap_or((piece, ""));
        let name = encoded(&decoded(name)?, false);
        if name.to_ascii_lowercase().starts_with(RESERVED_PARAMETERS) {
            return Err(refused());
        }
        pairs.push((name, encoded(&decoded(value)?, false)));
    }
    pairs.sort();
    Ok(pairs
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("&"))
}

/// The bytes `text` stands for.
fn decoded(text: &str) -> Result<Vec<u8>, Failure> {
    let bytes = text.as_bytes();
    let mut plain = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            plain.push(super::mask::hex_pair(&bytes[at + 1..]).ok_or_else(refused)?);
            at += 3;
        } else {
            plain.push(bytes[at]);
            at += 1;
        }
    }
    Ok(plain)
}

/// AWS's `UriEncode`.
fn encoded(bytes: &[u8], keep_slash: bool) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut text = String::with_capacity(bytes.len());
    for &byte in bytes {
        let plain = byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'.' | b'_' | b'~')
            || (keep_slash && byte == b'/');
        if plain {
            text.push(char::from(byte));
        } else {
            text.push('%');
            text.push(char::from(HEX[usize::from(byte >> 4)]));
            text.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    text
}

#[cfg(test)]
#[path = "canonical_tests.rs"]
mod tests;
