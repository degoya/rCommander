//! Writing a file: small ones in one request, larger ones in parts (`multipart.rs`). Either way
//! the file is there when all of it is, and not before.

use crate::S3;
use crate::answers::MAX_ETAG;
use crate::errors::{bad_answer, codes, exists};
use crate::multipart::{self, MAX_PARTS};
use crate::object::look;
use crate::path::{inside, opaque};
use crate::read::forget;
use crate::request::{Body, Guard, Headers, Refusal, Repeat, Request, call, guarded, header};
use crate::types::{Failure, FailureKind, Host, Source, WriteMode};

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

pub(crate) fn write(
    s3: &mut S3,
    host: &mut dyn Host,
    path: &str,
    mode: WriteMode,
    src: Source,
) -> Result<(), Failure> {
    let place = inside(host, path)?;
    if mode == WriteMode::Append {
        return Err(Failure::of(FailureKind::NotSupported));
    }
    let size = host.source_size(src);
    let Some(part) = part_size(size) else {
        return Err(Failure::coded(FailureKind::NotSupported, codes::TOO_LARGE));
    };
    let guard = match mode {
        WriteMode::CreateNew => look(host, path)?,
        _ => Guard::Replace,
    };
    forget(&mut s3.versions, path);
    let url = place.url();
    if size <= PART {
        let body = || match size {
            0 => Body::Bytes(&[]),
            _ => Body::Part(src, 0, size),
        };
        return put(host, &url, guard, body).map_err(taken);
    }
    let parts = size.div_ceil(part);
    multipart::run(
        s3,
        host,
        (&url, path),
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
    url: &str,
    guard: Guard,
    body: impl Fn() -> Body<'a>,
) -> Result<(), Refusal> {
    guarded(guard, |headers: Headers, repeat: Repeat| {
        let request = Request {
            headers,
            body: body(),
            repeat,
            ..Request::new("PUT", url)
        };
        call(host, &request).map(drop)
    })
}

/// A target that must be new and is not.
pub(crate) fn taken(refusal: Refusal) -> Failure {
    if refusal.unmet() {
        exists()
    } else {
        refusal.failure
    }
}

/// A folder is an empty object whose key ends with `/`, as the storage's own consoles make it.
pub(crate) fn mkdir(host: &mut dyn Host, path: &str) -> Result<(), Failure> {
    let place = inside(host, path)?;
    let guard = look(host, path)?;
    put(host, &place.marker_url(), guard, || Body::Bytes(&[])).map_err(taken)
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;
