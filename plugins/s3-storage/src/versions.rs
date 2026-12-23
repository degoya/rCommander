//! The version of a file, which is its `ETag`, and the calls that act on one version alone.
//!
//! Every request that reads, replaces or removes a version names it in `If-Match`, so the server
//! itself compares and acts in one step. Not every server knows the condition, and one may ignore
//! it without a word: a reading is checked by the `ETag` of each answer as well, and before a file is
//! replaced or removed it is looked at once more. What is left on such a server is the moment
//! between that look and the request.
//!
//! A version is compared with another and nothing else: the `ETag` of an upload in parts is no
//! checksum of the file, so none is ever taken for one. A weak one (`W/`) says itself that it may
//! stand for different bytes, and is no version.

use crate::errors::{bad_answer, cut_short, other_version, stopped};
use crate::object::{self, Facts};
use crate::path::{Place, inside};
use crate::request::{Guard, Refusal, Request, call, guarded, header, refused};
use crate::types::{Failure, FailureKind, Host, HttpResponse, Sink};

/// How many sizes are remembered.
const MAX_SIZES: usize = 32;
const TRIES: u32 = 3;
/// An `ETag` of no file.
const NO_VERSION: &str = "\"rcommander-no-such-version\"";

/// An `ETag` as the version of a file. rCommander's word for it is opaque, so no `Debug` output, which
/// a log or a failed check may show, repeats it.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct Version<S>(pub(crate) S);

impl<S> std::fmt::Debug for Version<S> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Version(..)")
    }
}

/// What the readings of versions found out.
#[derive(Debug, Default)]
pub(crate) struct Sizes {
    /// How long the versions are, the newest last: a version never gets another size.
    known: Vec<(String, Version<String>, u64)>,
    /// Whether the server compares `If-Match` before it sends a file, once it was asked.
    compares: Option<bool>,
}

impl Sizes {
    fn of(&self, path: &str, version: &str) -> Option<u64> {
        let mut known = self.known.iter().rev();
        known
            .find(|(of, is, _)| of == path && is.0 == version)
            .map(|(_, _, size)| *size)
    }

    fn note(&mut self, path: &str, version: &str, size: u64) {
        if self.of(path, version).is_some() {
            return;
        }
        if self.known.len() >= MAX_SIZES {
            self.known.remove(0);
        }
        let version = Version(version.to_owned());
        self.known.push((path.to_owned(), version, size));
    }

    /// Whether the server compares `If-Match` when it sends the file at `url`: one byte of a version
    /// that no file has is asked for, and only a `412` is a yes.
    fn compares(&mut self, host: &mut dyn Host, url: &str) -> bool {
        if let Some(known) = self.compares {
            return known;
        }
        let headers = [
            ("Range".to_owned(), "bytes=0-0".to_owned()),
            ("If-Match".to_owned(), NO_VERSION.to_owned()),
        ];
        let Ok(answer) = host.http("GET", url, &headers, &[]) else {
            return false;
        };
        self.compares = match refused(&answer) {
            None => Some(false),
            Some(refusal) if refusal.unmet() => Some(true),
            // Busy, or no such file any more: nothing about the condition.
            Some(_) => None,
        };
        self.compares == Some(true)
    }
}

/// `etag` as a version; `None` for a weak or empty one.
fn strong(etag: Option<&str>) -> Option<&str> {
    etag.filter(|etag| !etag.starts_with("W/") && !matches!(*etag, "" | "\"\""))
}

/// The version `facts` tell. An `ETag` that rCommander would not take, too long or not printable, is
/// none in `facts` already.
pub(crate) fn version_of(facts: &Facts) -> Option<Version<&str>> {
    strong(facts.etag.as_deref()).map(Version)
}

pub(crate) fn stat_version(host: &mut dyn Host, path: &str) -> Result<Option<String>, Failure> {
    let place = inside(host, path)?;
    let facts = object::file(host, &place)?;
    Ok(version_of(&facts).map(|version| version.0.to_owned()))
}

/// The look before `version` of the file at `place` is replaced or removed, for a server that does
/// not know the condition or ignores it.
pub(crate) fn still(
    host: &mut dyn Host,
    place: &Place,
    version: Version<&str>,
) -> Result<(), Failure> {
    let facts = object::file(host, place)?;
    if version_of(&facts) == Some(version) {
        Ok(())
    } else {
        Err(other_version())
    }
}

/// [`Guard::Same`] of the file at `place`, after a look.
pub(crate) fn guard<'a>(
    host: &mut dyn Host,
    place: &Place,
    version: Version<&'a str>,
) -> Result<Guard<'a>, Failure> {
    still(host, place, version)?;
    Ok(Guard::Same(version))
}

pub(crate) fn remove_version(
    host: &mut dyn Host,
    path: &str,
    version: &str,
) -> Result<(), Failure> {
    let place = inside(host, path)?;
    still(host, &place, Version(version))?;
    remove(host, &place, Version(version))
}

/// `DeleteObject` of `version`, which was looked at just before.
pub(crate) fn remove(
    host: &mut dyn Host,
    place: &Place,
    version: Version<&str>,
) -> Result<(), Failure> {
    let url = place.url();
    // The path is for a target that must be new alone.
    let guard = Guard::Same(version);
    let removed = guarded(host, (place, ""), guard, |host, headers, repeat| {
        let request = Request {
            headers,
            repeat,
            ..Request::new("DELETE", &url)
        };
        call(host, &request)
    });
    match removed {
        Ok(_) => Ok(()),
        // Whether it ran nobody said. It did when the file is gone.
        Err(refusal) if refusal.unsure => match object::file(host, place) {
            Err(failure) if failure.kind == FailureKind::NotFound => Ok(()),
            Ok(facts) if version_of(&facts) != Some(version) => Err(other_version()),
            _ => Err(refusal.failure),
        },
        Err(refusal) if refusal.unmet() => Err(other_version()),
        Err(refusal) => Err(refusal.failure),
    }
}

/// `length` bytes of `version` from `offset` into the sink; fewer where that version ends.
pub(crate) fn read_version(
    sizes: &mut Sizes,
    host: &mut dyn Host,
    (path, version): (&str, &str),
    (offset, length): (u64, u64),
    out: Sink,
) -> Result<(), Failure> {
    let place = inside(host, path)?;
    let ended = sizes.of(path, version).is_some_and(|size| offset >= size);
    if ended || length == 0 {
        return Ok(());
    }
    let (answer, conditional) = match ask(host, &place.url(), version, (offset, length), out) {
        Ok(answer) => answer,
        // Behind the end - of this version, as long as it is still there.
        Err(refusal) if refusal.status == 416 => {
            let facts = object::file(host, &place)?;
            if version_of(&facts) != Some(Version(version)) {
                return Err(other_version());
            }
            let size = facts.size.filter(|size| offset >= *size);
            sizes.note(path, version, size.ok_or_else(bad_answer)?);
            return Ok(());
        }
        Err(refusal) if refusal.unmet() => return Err(other_version()),
        Err(refusal) => return Err(refusal.failure),
    };
    // Also where the server compared: one that ignores `If-Match` still says what it sent. A proxy
    // that compresses may take the `ETag` off or make it weak; what it sent is of this version then
    // only when the server is known to compare. Looking once more would prove nothing: the file can
    // have been replaced and put back.
    match strong(header(&answer, "etag")) {
        Some(sent) if sent == version => {}
        Some(_) => return Err(other_version()),
        None if conditional && sizes.compares(host, &place.url()) => {}
        None => return Err(bad_answer()),
    }
    let (sent, size) = extent(&answer, offset, length).ok_or_else(bad_answer)?;
    // A connection may end a body early without saying so: that is not the end of the file.
    if host.committed(out) != sent {
        return Err(cut_short());
    }
    sizes.note(path, version, size);
    Ok(())
}

/// The request for a part of `version`. Its body goes into the sink as it comes, so a connection that
/// breaks is not tried again: what is already written cannot be taken back. The answer, and whether
/// it was asked for with the condition.
fn ask(
    host: &mut dyn Host,
    url: &str,
    version: &str,
    (offset, length): (u64, u64),
    out: Sink,
) -> Result<(HttpResponse, bool), Refusal> {
    let last = offset.saturating_add(length - 1);
    let mut conditional = true;
    let mut tries = 0;
    loop {
        if host.should_stop() {
            return Err(stopped().into());
        }
        let mut headers = vec![("Range".to_owned(), format!("bytes={offset}-{last}"))];
        if conditional {
            headers.push(("If-Match".to_owned(), version.to_owned()));
        }
        let answer = host.receive(url, &headers, out, length)?;
        // A good answer's body is in the sink, and nothing of it here.
        let Some(refusal) = refused(&answer) else {
            return Ok((answer, conditional));
        };
        tries += 1;
        if conditional && refusal.unknown_to_server() {
            conditional = false;
        } else if !refusal.transient() || tries >= TRIES {
            return Err(refusal);
        }
    }
}

/// How many bytes `answer` holds and how large the file is; `None` when it is not the part asked for.
fn extent(answer: &HttpResponse, offset: u64, length: u64) -> Option<(u64, u64)> {
    if answer.status != 206 {
        // The whole file, from a server that knows no ranges.
        let size = header(answer, "content-length")?.parse().ok()?;
        return (offset == 0 && size <= length).then_some((size, size));
    }
    let range = header(answer, "content-range")?.strip_prefix("bytes ")?;
    let (range, size) = range.split_once('/')?;
    let (first, last) = range.split_once('-')?;
    let (first, last): (u64, u64) = (first.parse().ok()?, last.parse().ok()?);
    let size: u64 = size.parse().ok()?;
    let end = offset.saturating_add(length).min(size);
    (first == offset && end > offset && last == end - 1).then_some((end - offset, size))
}

#[cfg(test)]
#[path = "versions_tests.rs"]
mod tests;
