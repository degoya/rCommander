//! One object or folder: what it is, and its removal.

use crate::answers::MAX_ETAG;
use crate::errors::{codes, exists};
use crate::list::{folder, page};
use crate::path::{Place, inside, opaque, place};
use crate::request::{Guard, Refusal, Request, call, header};
use crate::time::from_header;
use crate::types::{Entry, EntryKind, Failure, FailureKind, Host, HttpResponse};

/// What `HeadObject` says about an object.
#[derive(Clone)]
pub(crate) struct Facts {
    pub(crate) size: Option<u64>,
    pub(crate) etag: Option<String>,
    pub(crate) answer: HttpResponse,
}

/// The object at `place`; `None` when there is none.
pub(crate) fn head(host: &mut dyn Host, place: &Place) -> Result<Option<Facts>, Refusal> {
    match call(host, &Request::new("HEAD", &place.url())) {
        Ok(answer) => Ok(Some(Facts {
            size: header(&answer, "content-length").and_then(|size| size.parse().ok()),
            etag: header(&answer, "etag").and_then(|etag| opaque(etag, MAX_ETAG).ok()),
            answer,
        })),
        Err(refusal) if refusal.status == 404 => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// [`head`] of a file that has to be there.
pub(crate) fn file(host: &mut dyn Host, place: &Place) -> Result<Facts, Failure> {
    match head(host, place) {
        Ok(Some(facts)) => Ok(facts),
        Ok(None) => Err(Failure::of(FailureKind::NotFound)),
        Err(refusal) => {
            anything_below(host, place, &refusal)?;
            Err(refusal.failure)
        }
    }
}

/// Whether there is a folder at `place`. A `HEAD` has no body, so a refused one says only its
/// status; the listing's refusal says why, and is the error then.
fn anything_below(host: &mut dyn Host, place: &Place, refusal: &Refusal) -> Result<bool, Failure> {
    if !(300..500).contains(&refusal.status) {
        return Err(refusal.failure.clone());
    }
    is_folder(host, place)
}

/// Whether a key starts with the folder's name.
pub(crate) fn is_folder(host: &mut dyn Host, place: &Place) -> Result<bool, Failure> {
    let page = page(host, place, &place.prefix(), false, 1, None)?;
    Ok(!page.objects.is_empty() || page.unreadable > 0 || page.truncated)
}

pub(crate) fn stat(host: &mut dyn Host, path: &str) -> Result<Entry, Failure> {
    let Some(place) = place(host, path)? else {
        return Ok(folder(String::new()));
    };
    if place.key.is_empty() {
        // An empty bucket is a folder too; one that is not there is the listing's error.
        is_folder(host, &place)?;
        let name = path.trim_start_matches('/');
        return Ok(folder(name.to_owned()));
    }
    match head(host, &place) {
        Ok(Some(facts)) => Ok(Entry {
            name: place.name().to_owned(),
            kind: EntryKind::File,
            size: facts.size,
            modified: header(&facts.answer, "last-modified").and_then(from_header),
        }),
        Ok(None) => {
            if is_folder(host, &place)? {
                Ok(folder(place.name().to_owned()))
            } else {
                Err(Failure::of(FailureKind::NotFound))
            }
        }
        // `403` for a key that is there, or for any key when listing is not allowed: only the
        // listing tells them apart, and neither is "not found".
        Err(refusal) => {
            if anything_below(host, &place, &refusal)? {
                Ok(folder(place.name().to_owned()))
            } else {
                Err(refusal.failure)
            }
        }
    }
}

/// The look before something new is written at `path`: `exists` for a file or a folder there. It
/// always comes first, since a server that does not know `If-None-Match` may also ignore it. An
/// access key that may not look leaves it to the condition alone.
pub(crate) fn look(host: &mut dyn Host, path: &str) -> Result<Guard<'static>, Failure> {
    match stat(host, path) {
        Ok(_) => Err(exists()),
        Err(failure) => match failure.kind {
            FailureKind::NotFound => Ok(Guard::Create { looked: true }),
            FailureKind::AccessDenied => Ok(Guard::Create { looked: false }),
            _ => Err(failure),
        },
    }
}

/// `DeleteObject`. Not found after a lost answer is what was asked for.
pub(crate) fn remove(host: &mut dyn Host, url: &str) -> Result<(), Failure> {
    match call(host, &Request::new("DELETE", url)) {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.unsure && refusal.code == "NoSuchKey" => Ok(()),
        Err(refusal) => Err(refusal.failure),
    }
}

pub(crate) fn remove_file(host: &mut dyn Host, path: &str) -> Result<(), Failure> {
    let place = inside(host, path)?;
    remove(host, &place.url())
}

/// Removes the folder's marker when nothing else is in it. A folder without a marker is gone with
/// its last file, which is what a deletion wants: no error.
pub(crate) fn remove_dir(host: &mut dyn Host, path: &str) -> Result<(), Failure> {
    let place = inside(host, path)?;
    let prefix = place.prefix();
    let page = page(host, &place, &prefix, false, 2, None)?;
    let others = page
        .objects
        .iter()
        .any(|object| object.key != prefix || object.size != Some(0));
    if others || page.truncated || page.unreadable > 0 {
        return Err(Failure::coded(FailureKind::Other, codes::NOT_EMPTY));
    }
    if page.objects.is_empty() {
        return Ok(());
    }
    remove(host, &place.marker_url())
}

#[cfg(test)]
#[path = "object_tests.rs"]
mod tests;
