//! {{PLUGIN_NAME}}: a connection. rCommander shows its tree in a panel like a server's: it asks for
//! folders and files by path, copies out of it and into it, and never hands over a path of this
//! machine.
//!
//! The server is an example to replace with your own API. Its requests:
//!
//! - `GET /files/<folder>/` answers one entry per line: `file` or `folder`, the size in bytes, the
//!   time, the name, separated by tabs.
//! - `GET /files/<file>` answers the file, and a part of it to a `Range`.
//! - `PUT /files/<file>` takes a whole file: one cut off on the way leaves nothing behind.
//!   `PUT /files/<folder>/` makes a folder. With `If-None-Match: *` a taken name is a `412`.
//! - `HEAD /files/<file>` answers the file's `ETag`, another one once its contents are. `GET`, `PUT`
//!   and `DELETE` of a file with `If-Match` are a `412`, and do nothing, while it has another one.
//! - `DELETE /files/<file>` and `DELETE /files/<folder>/`, the folder empty, remove one.
//!
//! What rCommander promises:
//!
//! - A path is absolute, `/`-separated and checked: no `.`, no `..`, no empty name.
//! - A request with a relative address goes to the address the person entered, and there is no
//!   other. The token is a marker rCommander fills in on the way out; the plugin never holds it.
//! - The calls come one after another. `list` is asked again with the `next` it answered until that
//!   is none; everything answered is checked again, and a name that is no name is left out.
//!
//! The logic is plain Rust over the traits of `types.rs`; `src/guest.rs` translates it into the
//! contract.

pub mod types;

#[cfg(target_arch = "wasm32")]
mod guest;

use types::{Entry, Failure, FailureKind, Host, HttpResponse};

/// The header the token goes in; the marker names the slot of `manifest.toml`.
pub const AUTHORIZATION: (&str, &str) = ("Authorization", "Bearer {{secret:api_token}}");
/// The most entries one answer of `list` may hold; rCommander refuses more.
pub const BATCH: usize = 4096;
/// The most bytes one `http-streams.send` carries. A larger file goes in parts, each a `send` from
/// its own offset, if the server can put parts together.
pub const MAX_SEND: u64 = 64 * 1024 * 1024;
/// The code of a file larger than that.
pub const TOO_LARGE: &str = "{{PLUGIN_ID}}.too_large";
/// The contract's own code, whose text rCommander has: another version of the file is there than the
/// one a call was for.
pub const VERSION_CHANGED: &str = "version.changed";
/// The code of an answer that is no listing (`locales/en.json`).
pub const BAD_LISTING: &str = "{{PLUGIN_ID}}.bad_listing";

/// The entries of the folder at `path` from the position `cursor` names, and the cursor of the
/// rest. A server that lists page by page has a token of its own for that; this one answers
/// everything at once, so the cursor is a count.
pub fn list(
    host: &mut impl Host,
    path: &str,
    cursor: Option<&str>,
) -> Result<(Vec<Entry>, Option<String>), Failure> {
    let from: usize = match cursor {
        None => 0,
        Some(cursor) => cursor.parse().map_err(|_| bad_listing())?,
    };
    let all = folder(host, path)?;
    let to = all.len().min(from.saturating_add(BATCH));
    let next = (to < all.len()).then(|| to.to_string());
    Ok((all.get(from..to).unwrap_or_default().to_vec(), next))
}

/// One entry: this server has no request for it, so it is looked up in its folder.
pub fn stat(host: &mut impl Host, path: &str) -> Result<Entry, Failure> {
    let (parent, name) = path
        .rsplit_once('/')
        .ok_or_else(|| Failure::of(FailureKind::NotFound))?;
    if name.is_empty() {
        folder(host, "/")?;
        return Ok(Entry {
            name: String::new(),
            folder: true,
            size: None,
            modified: None,
        });
    }
    folder(host, parent)?
        .into_iter()
        .find(|entry| entry.name == name)
        .ok_or_else(|| Failure::of(FailureKind::NotFound))
}

/// The file's bytes from `offset` into the sink, at most `length` of them.
pub fn read(
    host: &mut impl Host,
    path: &str,
    offset: u64,
    length: Option<u64>,
) -> Result<(), Failure> {
    let entry = stat(host, path)?;
    let size = entry
        .size
        .ok_or_else(|| Failure::of(FailureKind::NotSupported))?;
    let rest = size.saturating_sub(offset);
    let wanted = length.map_or(rest, |length| length.min(rest));
    if wanted == 0 {
        return Ok(());
    }
    let address = address(host, path);
    let mut headers = vec![authorization()];
    let part = wanted < size;
    if part {
        let last = offset + wanted - 1;
        headers.push(("Range".to_owned(), format!("bytes={offset}-{last}")));
    }
    let answer = checked(host.receive(&address, &headers, wanted)?)?;
    // `200` to a request for a part is the whole file: not the bytes that were asked for.
    if part && answer.status != 206 {
        return Err(Failure::of(FailureKind::BadData));
    }
    Ok(())
}

/// The file of the call to `path`; with `create_new` a taken name is `exists`.
pub fn write(host: &mut impl Host, path: &str, create_new: bool) -> Result<(), Failure> {
    let condition = create_new.then(only_new);
    checked(send(host, path, condition)?).map(drop)
}

/// The file of the call to `path`, if `condition` holds there.
fn send(
    host: &mut impl Host,
    path: &str,
    condition: Option<(String, String)>,
) -> Result<HttpResponse, Failure> {
    let size = host.size();
    if size > MAX_SEND {
        return Err(Failure::coded(FailureKind::NotSupported, TOO_LARGE));
    }
    if host.should_stop() {
        return Err(Failure::of(FailureKind::Cancelled));
    }
    let address = address(host, path);
    let headers: Vec<_> = [authorization()].into_iter().chain(condition).collect();
    host.put(&address, &headers, size)
}

/// The version of the file at `path`: its `ETag`. `None` for a server that has none, or a weak one,
/// which may stand for different bytes: rCommander compares size and time then, and calls none of
/// the three below. Answer it only for a server that knows `If-Match`.
pub fn stat_version(host: &mut impl Host, path: &str) -> Result<Option<String>, Failure> {
    let address = address(host, path);
    let answer = checked(host.request("HEAD", &address, &[authorization()])?)?;
    Ok(etag(&answer).map(str::to_owned))
}

/// `length` bytes of `version` from `offset` into the sink, fewer where that version ends.
pub fn read_version(
    host: &mut impl Host,
    path: &str,
    version: &str,
    (offset, length): (u64, u64),
) -> Result<(), Failure> {
    if length == 0 {
        return Ok(());
    }
    let last = offset.saturating_add(length - 1);
    let range = ("Range".to_owned(), format!("bytes={offset}-{last}"));
    let headers = [authorization(), range, only_if(version)];
    let address = address(host, path);
    let answer = host.receive(&address, &headers, length)?;
    if answer.status == 416 {
        // Behind the end - of this version, if it is still there.
        return match stat_version(host, path)? {
            Some(now) if now == version => Ok(()),
            _ => Err(version_changed()),
        };
    }
    let answer = unchanged(answer)?;
    // What a server says it sent counts, whether it compared or not.
    match etag(&answer) {
        Some(sent) if sent != version => Err(version_changed()),
        Some(_) if answer.status == 206 && covers(&answer, offset, last) => Ok(()),
        _ => Err(Failure::of(FailureKind::BadData)),
    }
}

/// Whether `answer` holds the bytes `first` to `last`, or up to the end of the file. A server may
/// send fewer than were asked for, and rCommander takes fewer for the end.
fn covers(answer: &HttpResponse, first: u64, last: u64) -> bool {
    let range = header(answer, "content-range").and_then(|range| {
        let (range, size) = range.strip_prefix("bytes ")?.split_once('/')?;
        let (from, to) = range.split_once('-')?;
        let number = |text: &str| text.parse::<u64>().ok();
        Some((number(from)?, number(to)?, number(size)?))
    });
    range.is_some_and(|(from, to, size)| from == first && to == last.min(size.saturating_sub(1)))
}

/// The file of the call in the place of `version`.
pub fn write_version(host: &mut impl Host, path: &str, version: &str) -> Result<(), Failure> {
    unchanged(send(host, path, Some(only_if(version)))?).map(drop)
}

/// Removes the file at `path` while it is `version`.
pub fn remove_version(host: &mut impl Host, path: &str, version: &str) -> Result<(), Failure> {
    let address = address(host, path);
    let headers = [authorization(), only_if(version)];
    unchanged(host.request("DELETE", &address, &headers)?).map(drop)
}

/// Creates one folder.
pub fn mkdir(host: &mut impl Host, path: &str) -> Result<(), Failure> {
    let address = format!("{}/", address(host, path));
    checked(host.request("PUT", &address, &[authorization(), only_new()])?).map(drop)
}

/// Removes a file.
pub fn remove_file(host: &mut impl Host, path: &str) -> Result<(), Failure> {
    let address = address(host, path);
    checked(host.request("DELETE", &address, &[authorization()])?).map(drop)
}

/// Removes an empty folder; rCommander empties it first.
pub fn remove_dir(host: &mut impl Host, path: &str) -> Result<(), Failure> {
    let address = format!("{}/", address(host, path));
    checked(host.request("DELETE", &address, &[authorization()])?).map(drop)
}

/// Every entry of a folder.
fn folder(host: &mut impl Host, path: &str) -> Result<Vec<Entry>, Failure> {
    let address = format!("{}/", address(host, path));
    let answer = checked(host.request("GET", &address, &[authorization()])?)?;
    let text = String::from_utf8(answer.body).map_err(|_| bad_listing())?;
    text.lines()
        .map(|line| entry(line).ok_or_else(bad_listing))
        .collect()
}

/// One line of a listing, or `None` when it is not one.
fn entry(line: &str) -> Option<Entry> {
    let mut parts = line.splitn(4, '\t');
    let folder = match parts.next()? {
        "folder" => true,
        "file" => false,
        _ => return None,
    };
    let size = parts.next()?.parse().ok();
    let modified = parts.next().filter(|time| !time.is_empty());
    Some(Entry {
        folder,
        size: if folder { None } else { size },
        modified: modified.map(str::to_owned),
        name: parts.next()?.to_owned(),
    })
}

/// The address of a path below the form's share, without a `/` at its end. Everything but letters,
/// digits and `-._~` is `%XX`: a name with a `?` or a `#` would end the path.
fn address(host: &mut impl Host, path: &str) -> String {
    let share = host.field("share").unwrap_or_default();
    let mut address = String::from("/files");
    for name in share.split('/').chain(path.split('/')) {
        if name.is_empty() {
            continue;
        }
        address.push('/');
        for byte in name.bytes() {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                address.push(char::from(byte));
            } else {
                address.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    address
}

fn authorization() -> (String, String) {
    (AUTHORIZATION.0.to_owned(), AUTHORIZATION.1.to_owned())
}

/// The server refuses the request with `412` when the name is taken.
fn only_new() -> (String, String) {
    ("If-None-Match".to_owned(), "*".to_owned())
}

/// The server refuses the request with `412` when the file is another version by now.
fn only_if(version: &str) -> (String, String) {
    ("If-Match".to_owned(), version.to_owned())
}

/// The header `name` of an answer.
fn header<'a>(answer: &'a HttpResponse, name: &str) -> Option<&'a str> {
    let mut headers = answer.headers.iter();
    let found = headers.find(|(known, _)| known.eq_ignore_ascii_case(name));
    found.map(|(_, value)| value.trim())
}

/// The `ETag` of an answer that can be a version: strong, and as rCommander takes one.
fn etag(answer: &HttpResponse) -> Option<&str> {
    let etag = header(answer, "etag")?;
    let fine = !etag.starts_with("W/")
        && (1..=256).contains(&etag.len())
        && etag.bytes().all(|byte| (b' '..=b'~').contains(&byte));
    fine.then_some(etag)
}

/// [`checked`] for a request with [`only_if`].
fn unchanged(answer: HttpResponse) -> Result<HttpResponse, Failure> {
    match answer.status {
        412 => Err(version_changed()),
        _ => checked(answer),
    }
}

fn version_changed() -> Failure {
    Failure::coded(FailureKind::Io, VERSION_CHANGED)
}

/// A good answer, or what its status means.
fn checked(answer: HttpResponse) -> Result<HttpResponse, Failure> {
    match answer.status {
        200 | 201 | 204 | 206 => Ok(answer),
        401 | 403 => Err(Failure::of(FailureKind::AccessDenied)),
        404 => Err(Failure::of(FailureKind::NotFound)),
        412 => Err(Failure::of(FailureKind::Exists)),
        _ => Err(Failure::of(FailureKind::Io)),
    }
}

fn bad_listing() -> Failure {
    Failure::coded(FailureKind::BadData, BAD_LISTING)
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
