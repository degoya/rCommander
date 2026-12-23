//! Paths of the tree and the keys behind them, and how both are written into an address.

use crate::errors::{bad_answer, codes};
use crate::types::{Failure, FailureKind, Host};

/// The longest key S3 takes, in bytes.
const MAX_KEY: usize = 1024;

/// A bucket and a key in it; the key is empty for the bucket itself, and never ends with `/`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Place {
    pub(crate) bucket: String,
    pub(crate) key: String,
}

impl Place {
    /// The key all of a folder's contents start with: empty for the bucket.
    pub(crate) fn prefix(&self) -> String {
        if self.key.is_empty() {
            String::new()
        } else {
            format!("{}/", self.key)
        }
    }

    /// The bucket's address, relative to the server.
    pub(crate) fn bucket_url(&self) -> String {
        format!("/{}", self.bucket)
    }

    /// The object's address, relative to the server; also what `x-amz-copy-source` takes.
    pub(crate) fn url(&self) -> String {
        format!("/{}/{}", self.bucket, encode_key(&self.key))
    }

    /// The address of the object that marks the folder.
    pub(crate) fn marker_url(&self) -> String {
        format!("{}/", self.url())
    }

    /// The last name.
    pub(crate) fn name(&self) -> &str {
        if self.key.is_empty() {
            return &self.bucket;
        }
        self.key.rsplit('/').next().unwrap_or(&self.key)
    }
}

/// What `path` is: `None` for the list of buckets, which is `/` when the form names no bucket.
pub(crate) fn place(host: &mut dyn Host, path: &str) -> Result<Option<Place>, Failure> {
    let bad = || Failure::coded(FailureKind::BadData, codes::BAD_NAME);
    let path = path.strip_prefix('/').ok_or_else(bad)?;
    if !path.is_empty() && !path.split('/').all(valid_name) {
        return Err(bad());
    }
    let chosen = host.field("bucket").unwrap_or_default();
    let chosen = chosen.trim();
    let (bucket, key) = if !chosen.is_empty() {
        (chosen, path)
    } else if path.is_empty() {
        return Ok(None);
    } else {
        path.split_once('/').unwrap_or((path, ""))
    };
    if !valid_bucket(bucket) {
        return Err(Failure::coded(FailureKind::BadData, codes::BAD_BUCKET));
    }
    if key.len() > MAX_KEY {
        return Err(Failure::coded(
            FailureKind::NotSupported,
            codes::KEY_TOO_LONG,
        ));
    }
    Ok(Some(Place {
        bucket: bucket.to_owned(),
        key: key.to_owned(),
    }))
}

/// [`place`] for what is changed: something in a bucket. Buckets are neither made nor removed here.
pub(crate) fn inside(host: &mut dyn Host, path: &str) -> Result<Place, Failure> {
    place(host, path)?
        .filter(|place| !place.key.is_empty())
        .ok_or_else(|| Failure::coded(FailureKind::NotSupported, codes::NO_BUCKETS))
}

/// Whether `name` can be one name of a path: rCommander refuses the same ones.
pub(crate) fn valid_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
}

/// A bucket's name, also an old one with capitals or `_`; its characters need no encoding.
pub(crate) fn valid_bucket(name: &str) -> bool {
    valid_name(name)
        && name.len() <= 255
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_'))
}

fn unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
}

fn encoded(text: &str, keep_slash: bool) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(text.len() + 16);
    for byte in text.bytes() {
        if unreserved(byte) || (keep_slash && byte == b'/') {
            out.push(char::from(byte));
        } else {
            // Writing into a `String` does not fail.
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// A key in an address: every byte but RFC 3986's unreserved ones and `/` as `%XX`, once.
pub(crate) fn encode_key(key: &str) -> String {
    encoded(key, true)
}

/// A value in a query.
pub(crate) fn encode_value(value: &str) -> String {
    encoded(value, false)
}

/// A key as `encoding-type=url` writes it: `%XX`, and `+` for a blank (a `+` itself is `%2B`).
/// `None` when that is no UTF-8 text.
pub(crate) fn decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        bytes.push(match byte {
            b'+' => b' ',
            b'%' => {
                let high = char::from(rest.next()?).to_digit(16)?;
                let low = char::from(rest.next()?).to_digit(16)?;
                u8::try_from(high * 16 + low).ok()?
            }
            other => other,
        });
    }
    String::from_utf8(bytes).ok()
}

/// A text a server hands out to be sent back (a token, an upload id, an `ETag`): one line of
/// printable ASCII, not too long.
pub(crate) fn opaque(text: &str, longest: usize) -> Result<String, Failure> {
    let fine = !text.is_empty()
        && text.len() <= longest
        && text.bytes().all(|byte| (b' '..=b'~').contains(&byte));
    fine.then(|| text.to_owned()).ok_or_else(bad_answer)
}

#[cfg(test)]
#[path = "path_tests.rs"]
mod tests;
