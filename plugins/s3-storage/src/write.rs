//! Writing a file: small ones in one request, larger ones in parts (`multipart.rs`). Either way
//! the file is there when all of it is, and not before.

use crate::S3;
use crate::answers::MAX_ETAG;
use crate::errors::{bad_answer, codes};
use crate::multipart::{self, MAX_PARTS};
use crate::object::look;
use crate::path::{Place, inside, opaque};
use crate::read::forget;
use crate::request::{Body, Guard, Request, call, guarded, header};
use crate::types::{Failure, FailureKind, Host, Source, WriteMode};
use crate::versions::{self, Version};

pub(crate) const MIB: u64 = 1024 * 1024;
/// The size of a part, and of the largest file sent in one request.
pub(crate) const PART: u64 = 16 * MIB;
/// The largest part: the host holds a part in memory while it hashes and signs it.
const MAX_PART: u64 = crate::types::MAX_SEND_BYTES;

/// The size of the parts of a file of `size` bytes, so that S3's 10 000 suffice; `None` for a file
/// too large even for the largest parts (625 GiB).
pub(crate) fn part_size(size: u64) -> Option<u64> {
    let needed = size.div_ceil(MAX_PARTS).next_multiple_of(MIB).max(PART);
    (needed <= MAX_PART).then_some(needed)
}

/// What a file is written over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Onto<'a> {
    Mode(WriteMode),
    /// This version of it.
    Version(Version<&'a str>),
}

pub(crate) fn write(
    s3: &mut S3,
    host: &mut dyn Host,
    path: &str,
    onto: Onto<'_>,
    src: Source,
) -> Result<(), Failure> {
    let place = inside(host, path)?;
    if onto == Onto::Mode(WriteMode::Append) {
        return Err(Failure::of(FailureKind::NotSupported));
    }
    let size = host.source_size(src);
    let Some(part) = part_size(size) else {
        return Err(Failure::coded(FailureKind::NotSupported, codes::TOO_LARGE));
    };
    let guard = match onto {
        Onto::Mode(WriteMode::CreateNew) => look(host, path)?,
        Onto::Mode(_) => Guard::Replace,
        Onto::Version(version) => versions::guard(host, &place, version)?,
    };
    forget(&mut s3.versions, path);
    if size <= PART {
        let body = || match size {
            0 => Body::Bytes(&[]),
            _ => Body::Part(src, 0, size),
        };
        return put(host, (&place, path), &place.url(), guard, body);
    }
    let parts = size.div_ceil(part);
    multipart::run(
        s3,
        host,
        (&place, path),
        (guard, parts),
        |host, upload, number| {
            let offset = (number - 1) * part;
            let answer = call(
                host,
                &Request {
                    body: Body::Part(src, offset, part.min(size - offset)),
                    ..Request::new("PUT", &upload.part_url(number))
                },
            )?;
            opaque(header(&answer, "etag").ok_or_else(bad_answer)?, MAX_ETAG)
        },
    )
}

/// One `PutObject`.
fn put<'a>(
    host: &mut dyn Host,
    target: (&Place, &str),
    url: &str,
    guard: Guard<'_>,
    body: impl Fn() -> Body<'a>,
) -> Result<(), Failure> {
    let done = guarded(host, target, guard, |host, headers, repeat| {
        let request = Request {
            headers,
            body: body(),
            repeat,
            ..Request::new("PUT", url)
        };
        call(host, &request).map(drop)
    });
    done.map_err(|refusal| guard.failure_of_write(refusal))
}

/// A folder is an empty object whose key ends with `/`, as the storage's own consoles make it.
pub(crate) fn mkdir(host: &mut dyn Host, path: &str) -> Result<(), Failure> {
    let place = inside(host, path)?;
    let guard = look(host, path)?;
    let body = || Body::Bytes(&[]);
    put(host, (&place, path), &place.marker_url(), guard, body)
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;
