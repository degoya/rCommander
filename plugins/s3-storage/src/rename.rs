//! Renaming a file: a copy on the server, then the removal of the original. Nothing is removed
//! before the server confirmed the copy and the original is still what was copied: looked at, and
//! named in the removal for a server that knows the condition.

use crate::answers;
use crate::errors::{bad_answer, changed, codes, exists};
use crate::object::{Facts, file, head, is_folder, look, remove};
use crate::path::{Place, inside};
use crate::read::{Versions, forget};
use crate::request::{Guard, Headers, Refusal, Request, call, guarded, header};
use crate::types::{Failure, FailureKind, Host};
use crate::versions::{self, Version, version_of};

/// `CopyObject` takes "up to 5 GB"; read as the smaller of the two units. A larger file is refused:
/// copying it in parts takes the server longer than the 60 seconds one call may wait for answers.
const MAX_COPY: u64 = 5_000_000_000;

/// What a file is renamed onto.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Onto<'a> {
    /// A free name.
    Free,
    /// Whatever is there.
    Any,
    /// This version of a file.
    Version(Version<&'a str>),
}

pub(crate) fn rename(
    versions: &mut Versions,
    host: &mut dyn Host,
    old_path: &str,
    new_path: &str,
    onto: Onto<'_>,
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
    let guard = match onto {
        Onto::Free => look(host, new_path)?,
        Onto::Any => Guard::Replace,
        Onto::Version(version) => versions::guard(host, &new, version)?,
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
    let removed = match version_of(&facts) {
        Some(version) => versions::remove(host, &old, version),
        None => remove(host, &old.url()),
    };
    removed.map_err(|_| left())
}

/// What is copied: this object, in the version looked at.
fn source(old: &Place, facts: &Facts) -> Headers {
    let mut headers = vec![("x-amz-copy-source".to_owned(), old.url())];
    if let Some(version) = version_of(facts) {
        let version = version.0.to_owned();
        headers.push(("x-amz-copy-source-if-match".to_owned(), version));
    }
    headers
}

/// `CopyObject`, which carries the metadata over by itself.
fn copy(
    host: &mut dyn Host,
    old: &Place,
    (new, new_path): (&Place, &str),
    facts: &Facts,
    guard: Guard<'_>,
) -> Result<(), Failure> {
    let url = new.url();
    let copied = guarded(host, (new, new_path), guard, |host, mut headers, repeat| {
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
        Err(refusal) if refusal.unmet() && !refusal.unsure => Err(match guard {
            Guard::Create { .. } if look(host, new_path) == Err(exists()) => exists(),
            Guard::Same(version) => match versions::still(host, new, version) {
                Err(failure) => failure,
                Ok(()) => changed(),
            },
            _ => changed(),
        }),
        Err(refusal) => Err(match guard {
            Guard::Same(_) => guard.failure(refusal),
            _ if refusal.unmet() => changed(),
            _ => refusal.failure,
        }),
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
