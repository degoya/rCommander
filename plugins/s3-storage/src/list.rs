//! A folder page by page: the server's continuation token is rCommander's cursor.

use crate::answers::{self, Page};
use crate::errors::bad_answer;
use crate::path::{Place, encode_value, place, valid_name};
use crate::request::{Request, call};
use crate::time::from_listing;
use crate::types::{Entry, EntryKind, Failure, FailureKind, Host, Listing};

/// The most keys S3 answers at once.
const PAGE: u32 = 1000;

pub(crate) fn list(
    host: &mut dyn Host,
    path: &str,
    cursor: Option<&str>,
) -> Result<Listing, Failure> {
    match place(host, path)? {
        None => list_buckets(host, cursor),
        Some(place) => list_folder(host, &place, cursor),
    }
}

fn list_buckets(host: &mut dyn Host, cursor: Option<&str>) -> Result<Listing, Failure> {
    let mut url = format!("/?max-buckets={PAGE}");
    if let Some(token) = cursor {
        url.push_str("&continuation-token=");
        url.push_str(&encode_value(token));
    }
    let answer = call(host, &Request::new("GET", &url))?;
    let answer = answers::buckets(&answer.body)?;
    report(host, answer.skipped);
    let mut entries = nameless(answer.skipped);
    for (name, created) in answer.buckets {
        entries.push(Entry {
            modified: from_listing(&created),
            ..folder(name)
        });
    }
    Ok(Listing {
        entries,
        next: moved_on(cursor, answer.next)?,
    })
}

fn list_folder(
    host: &mut dyn Host,
    place: &Place,
    cursor: Option<&str>,
) -> Result<Listing, Failure> {
    let prefix = place.prefix();
    let page = page(host, place, &prefix, true, PAGE, cursor)?;
    let mut skipped = page.unreadable;
    let mut marked = false;
    let mut entries = Vec::with_capacity(page.objects.len() + page.folders.len());
    for object in page.objects {
        let name = below(&object.key, &prefix)?;
        // The object that marks this very folder. One with contents is a file nobody could reach
        // by its name, and counts as such.
        if name.is_empty() && object.size == Some(0) {
            marked = true;
        } else if valid_name(name) {
            entries.push(Entry {
                name: name.to_owned(),
                kind: EntryKind::File,
                size: object.size,
                modified: from_listing(&object.modified),
            });
        } else {
            skipped += 1;
        }
    }
    // After the files: where a file and a folder share a name, rCommander keeps the first, and
    // `stat` answers the file as well.
    for key in page.folders {
        let name = below(&key, &prefix)?
            .strip_suffix('/')
            .filter(|name| valid_name(name));
        match name {
            Some(name) => entries.push(folder(name.to_owned())),
            None => skipped += 1,
        }
    }
    report(host, skipped);
    entries.extend(nameless(skipped));
    let nothing = entries.is_empty() && !marked && !page.truncated;
    if nothing && cursor.is_none() && !prefix.is_empty() {
        return Err(Failure::of(FailureKind::NotFound));
    }
    let next = if page.truncated { page.next } else { None };
    Ok(Listing {
        entries,
        next: moved_on(cursor, next)?,
    })
}

/// `key` after the folder's `prefix`. The request asked for keys that start with it alone, so an
/// answer with any other is not one to that request: left out, a folder would look empty.
fn below<'a>(key: &'a str, prefix: &str) -> Result<&'a str, Failure> {
    key.strip_prefix(prefix).ok_or_else(bad_answer)
}

/// One page of the keys starting with `prefix`; with `folders`, those below a further `/` are
/// answered as one.
pub(crate) fn page(
    host: &mut dyn Host,
    place: &Place,
    prefix: &str,
    folders: bool,
    most: u32,
    token: Option<&str>,
) -> Result<Page, Failure> {
    let mut url = format!(
        "{}?list-type=2&encoding-type=url&max-keys={most}",
        place.bucket_url()
    );
    if folders {
        url.push_str("&delimiter=%2F");
    }
    if !prefix.is_empty() {
        url.push_str("&prefix=");
        url.push_str(&encode_value(prefix));
    }
    if let Some(token) = token {
        url.push_str("&continuation-token=");
        url.push_str(&encode_value(token));
    }
    let answer = call(host, &Request::new("GET", &url))?;
    answers::page(&answer.body)
}

/// A folder's entry: object storage knows neither its size nor its time.
pub(crate) fn folder(name: String) -> Entry {
    Entry {
        name,
        kind: EntryKind::Folder,
        size: None,
        modified: None,
    }
}

/// An entry without a name for each of `skipped` keys: rCommander shows none of them, but knows how
/// many the folder has beside those shown, and that it is not all there (RC-130-26).
fn nameless(skipped: u64) -> Vec<Entry> {
    (0..skipped.min(u64::from(PAGE)))
        .map(|_| Entry {
            name: String::new(),
            kind: EntryKind::File,
            size: None,
            modified: None,
        })
        .collect()
}

/// A token that repeats itself would list the same page for ever.
fn moved_on(cursor: Option<&str>, next: Option<String>) -> Result<Option<String>, Failure> {
    if next.is_some() && next.as_deref() == cursor {
        return Err(bad_answer());
    }
    Ok(next)
}

/// Says how much is not shown; a key itself is the storage's text and stays out of the log.
fn report(host: &mut dyn Host, skipped: u64) {
    if skipped > 0 {
        host.log(
            "warn",
            &format!("{skipped} name(s) of this page are no path here and are not shown"),
        );
    }
}

#[cfg(test)]
#[path = "list_tests.rs"]
mod tests;
