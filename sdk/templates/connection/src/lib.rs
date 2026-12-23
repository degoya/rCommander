//! {{PLUGIN_NAME}}: a connection. rCommander shows its tree in a panel like a server's: it asks for
//! folders and files by path, copies out of it, and never hands over a path of this machine.
//!
//! The server is an example to replace with your own API. It has two requests:
//!
//! - `GET /files/<folder>/` answers one entry per line: `file` or `folder`, the size in bytes, the
//!   time, the name, separated by tabs.
//! - `GET /files/<file>` answers the file, and a part of it to a `Range`.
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

/// Every entry of a folder.
fn folder(host: &mut impl Host, path: &str) -> Result<Vec<Entry>, Failure> {
    let address = format!("{}/", address(host, path));
    let answer = checked(host.get(&address, &[authorization()])?)?;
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

/// A good answer, or what its status means.
fn checked(answer: HttpResponse) -> Result<HttpResponse, Failure> {
    match answer.status {
        200 | 206 => Ok(answer),
        401 | 403 => Err(Failure::of(FailureKind::AccessDenied)),
        404 => Err(Failure::of(FailureKind::NotFound)),
        _ => Err(Failure::of(FailureKind::Io)),
    }
}

fn bad_listing() -> Failure {
    Failure {
        kind: FailureKind::BadData,
        code: Some(BAD_LISTING.to_owned()),
    }
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
