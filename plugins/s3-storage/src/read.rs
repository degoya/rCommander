//! Reading a file, from any position. rCommander reads a large one in several calls, so the version
//! a reading began with is remembered: every request names its `ETag`, and a file replaced in between
//! ends the reading instead of putting two files together.

use crate::errors::{bad_answer, changed, cut_short, stopped};
use crate::object;
use crate::path::inside;
use crate::request::{Headers, header, refused};
use crate::types::{Failure, FailureKind, Host, Sink};

/// How many readings are remembered.
const MAX_VERSIONS: usize = 32;
const TRIES: u32 = 3;

/// One reading of a file: its version, and where the next call goes on.
#[derive(Clone)]
pub(crate) struct Version {
    path: String,
    etag: Option<String>,
    size: u64,
    next: u64,
}

/// Without the `ETag`, which is rCommander's word for the version.
impl std::fmt::Debug for Version {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Version")
            .field("path", &self.path)
            .field("size", &self.size)
            .field("next", &self.next)
            .finish_non_exhaustive()
    }
}

/// The newest last.
pub(crate) type Versions = Vec<Version>;

pub(crate) fn read(
    versions: &mut Versions,
    host: &mut dyn Host,
    path: &str,
    (offset, length): (u64, Option<u64>),
    out: Sink,
) -> Result<(), Failure> {
    let place = inside(host, path)?;
    let mut version = match known(versions, path, offset) {
        Some(version) => version,
        None => {
            let facts = object::file(host, &place)?;
            Version {
                path: path.to_owned(),
                etag: facts.etag,
                size: facts.size.ok_or_else(bad_answer)?,
                next: 0,
            }
        }
    };
    let rest = version.size.saturating_sub(offset);
    let wanted = length.map_or(rest, |length| length.min(rest));
    let received = if wanted == 0 {
        Ok(())
    } else {
        receive(host, &place.url(), &version, (offset, wanted), out)
    };
    if received == Err(changed()) {
        versions.retain(|other| other.path != version.path || other.etag != version.etag);
        return received;
    }
    // Also after a failure: whoever tries again from here goes on with the same version.
    version.next = if received.is_ok() {
        offset + wanted
    } else {
        offset
    };
    if versions.len() >= MAX_VERSIONS {
        versions.remove(0);
    }
    versions.push(version);
    received
}

/// The version to go on with, taken out of `versions`: of the reading that got to `offset`, else -
/// a jump - the newest of the file. The start of a file is always a new reading.
fn known(versions: &mut Versions, path: &str, offset: u64) -> Option<Version> {
    if offset == 0 {
        return None;
    }
    let going_on = versions
        .iter()
        .rposition(|version| version.path == path && version.next == offset);
    if let Some(at) = going_on {
        return Some(versions.remove(at));
    }
    versions
        .iter()
        .rev()
        .find(|version| version.path == path)
        .cloned()
}

/// What `path` is changed to is another version: a reading that goes on would only fail.
pub(crate) fn forget(versions: &mut Versions, path: &str) {
    versions.retain(|version| version.path != path);
}

/// `wanted` bytes from `offset` into the sink. The body goes there as it comes, so a connection
/// that breaks is not tried again here: what is already written cannot be taken back.
fn receive(
    host: &mut dyn Host,
    url: &str,
    version: &Version,
    (offset, wanted): (u64, u64),
    out: Sink,
) -> Result<(), Failure> {
    let last = offset + wanted - 1;
    let whole = wanted == version.size;
    // A weak `ETag` never matches; the comparison below is left for it.
    let mut conditional = version
        .etag
        .as_ref()
        .is_some_and(|etag| !etag.starts_with("W/"));
    let mut tries = 0;
    let answer = loop {
        if host.should_stop() {
            return Err(stopped());
        }
        let mut headers = Headers::new();
        if !whole {
            headers.push(("Range".to_owned(), format!("bytes={offset}-{last}")));
        }
        if let Some(etag) = version.etag.as_ref().filter(|_| conditional) {
            headers.push(("If-Match".to_owned(), etag.clone()));
        }
        let answer = host.receive(url, &headers, out, wanted)?;
        // A good answer's body is in the sink, and nothing of it here.
        let Some(refusal) = refused(&answer) else {
            break answer;
        };
        if refusal.unmet() || refusal.status == 416 {
            return Err(changed());
        }
        if refusal.status == 404 {
            return Err(Failure::of(FailureKind::NotFound));
        }
        tries += 1;
        if conditional && refusal.unknown_to_server() {
            conditional = false;
        } else if !refusal.transient() || tries >= TRIES {
            return Err(refusal.failure);
        }
    };
    // A server that ignores `If-Match` still says what it sent.
    let sent = header(&answer, "etag");
    if version.etag.is_some() && sent.is_some() && sent != version.etag.as_deref() {
        return Err(changed());
    }
    let fits = if answer.status == 206 {
        header(&answer, "content-range")
            .is_some_and(|range| range.starts_with(&format!("bytes {offset}-{last}/")))
    } else {
        whole && header(&answer, "content-length").is_none_or(|length| length == wanted.to_string())
    };
    if !fits {
        return Err(bad_answer());
    }
    // A connection may end a body early without saying so: that is not the end of the file.
    if host.committed(out) != wanted {
        return Err(cut_short());
    }
    Ok(())
}

#[cfg(test)]
#[path = "read_tests.rs"]
mod tests;
