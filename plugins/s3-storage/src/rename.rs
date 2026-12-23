//! Renaming a file: a copy on the server, then the removal of the original. Nothing is removed
//! before the server confirmed the copy and the original is still what was copied.

use crate::answers;
use crate::errors::{bad_answer, changed, codes, exists};
use crate::object::{Facts, file, head, is_folder, look, remove};
use crate::path::{Place, inside};
use crate::read::{Versions, forget};
use crate::request::{Guard, Headers, Refusal, Request, call, guarded, header};
use crate::types::{Failure, FailureKind, Host};

/// `CopyObject` takes "up to 5 GB"; read as the smaller of the two units. A larger file is refused:
/// copying it in parts takes the server longer than the 60 seconds one call may wait for answers.
const MAX_COPY: u64 = 5_000_000_000;

pub(crate) fn rename(
    versions: &mut Versions,
    host: &mut dyn Host,
    old_path: &str,
    new_path: &str,
    replace: bool,
) -> Result<(), Failure> {
    let old = inside(host, old_path)?;
    let new = inside(host, new_path)?;
    let facts = match file(host, &old) {
        Ok(facts) => facts,
        Err(failure) if failure.kind == FailureKind::NotFound && failure.code.is_none() => {
            return Err(if is_folder(host, &old)? {
                Failure::coded(FailureKind::NotSupported, codes::RENAME_FOLDER)
            } else {
                failure
            });
        }
        Err(failure) => return Err(failure),
    };
    if old == new {
        return Ok(());
    }
    if facts.size.ok_or_else(bad_answer)? > MAX_COPY {
        return Err(Failure::coded(
            FailureKind::NotSupported,
            codes::COPY_TOO_LARGE,
        ));
    }
    let guard = if replace {
        Guard::Replace
    } else {
        look(host, new_path)?
    };
    forget(versions, new_path);
    copy(host, &old, (&new, new_path), &facts, guard)?;
    // Whoever wrote the original anew in the meantime keeps it.
    let left = || Failure::coded(FailureKind::Other, codes::SOURCE_LEFT);
    match head(host, &old) {
        Ok(Some(now)) if now.etag == facts.etag && now.size == facts.size => {}
        Ok(None) => return Ok(()),
        _ => return Err(left()),
    }
    remove(host, &old.url()).map_err(|_| left())
}

/// What is copied: this object, in the version looked at.
fn source(old: &Place, facts: &Facts) -> Headers {
    let mut headers = vec![("x-amz-copy-source".to_owned(), old.url())];
    if let Some(etag) = &facts.etag {
        headers.push(("x-amz-copy-source-if-match".to_owned(), etag.clone()));
    }
    headers
}

/// `CopyObject`, which carries the metadata over by itself.
fn copy(
    host: &mut dyn Host,
    old: &Place,
    (new, new_path): (&Place, &str),
    facts: &Facts,
    guard: Guard,
) -> Result<(), Failure> {
    let url = new.url();
    let copied = guarded(guard, |mut headers, repeat| {
        headers.extend(source(old, facts));
        headers.extend(storage_class(facts));
        let answer = call(
            host,
            &Request {
                headers,
                repeat,
                ..Request::new("PUT", &url)
            },
        )?;
        answers::copied(&answer.body, "CopyObjectResult").map_err(Refusal::from)
    });
    match copied {
        Ok(_) => Ok(()),
        // Two conditions, one status: the target is taken, or the original is another one now.
        Err(refusal) if refusal.unmet() => Err(match guard {
            Guard::Create { .. } if look(host, new_path) == Err(exists()) => exists(),
            _ => changed(),
        }),
        Err(refusal) => Err(refusal.failure),
    }
}

/// A copy lands in the bucket's default class unless it is told otherwise. The archive classes are
/// not here: what is in one cannot be copied, and a restored file is not archived again unasked.
fn storage_class(facts: &Facts) -> Option<(String, String)> {
    const KEPT: [&str; 5] = [
        "GLACIER_IR",
        "INTELLIGENT_TIERING",
        "ONEZONE_IA",
        "REDUCED_REDUNDANCY",
        "STANDARD_IA",
    ];
    let class = header(&facts.answer, "x-amz-storage-class")?;
    KEPT.contains(&class)
        .then(|| ("x-amz-storage-class".to_owned(), class.to_owned()))
}

#[cfg(test)]
#[path = "rename_tests.rs"]
mod tests;
