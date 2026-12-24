//! Key cabinet: an example of a secret source. A connection's password, key or passphrase is
//! borrowed from the cabinet when rCommander connects and given back when the session ends.
//!
//! The cabinet is invented: `examples/cabinet_server.rs` is a small one to run beside the plugin. It
//! listens on this machine only and speaks plain text:
//!
//! - `GET /status`: `ready` or `locked`;
//! - `GET /keys?find=<text>`: a line per key, its id, title, user and address between tabs;
//! - `GET /keys/<id>/<field>`: one value;
//! - `POST /loans` with `key`, `field`, `minutes`, `host`, `port` and `reason` as a form: the loan
//!   as `name: value` lines, an empty line, then the value;
//! - `DELETE /loans/<id>`: the loan given back.
//!
//! What rCommander promises a secret source, and what it expects:
//!
//! - Every call runs in a fresh instance: nothing is kept between two calls, so the cabinet, not
//!   the plugin, remembers what it lent.
//! - `search` never answers a value; it runs while the person types.
//! - A source whose manifest says `[secrets] checkout = true` is asked [`checkout_for`] for a
//!   connection, never [`get`].
//! - A [`checkin`] that fails is tried again later, so a failure means "still lent".
//!
//! The logic is plain Rust over the shapes of `types.rs`; `guest.rs` translates it into the
//! contract.

pub mod types;

#[cfg(target_arch = "wasm32")]
mod guest;

use types::{
    Failure, FailureKind, Grant, Http, HttpResponse, LeaseTarget, SecretEntry, SecretField,
    SourceState,
};

/// The port of `[capabilities]`; a request anywhere else is refused by rCommander.
pub const CABINET: &str = "http://localhost:8741";

/// The code that makes rCommander ask the person for a reason and take it to the next connect. It
/// is the contract's own, the same for every source, and rCommander has its text.
pub const REASON_REQUIRED: &str = "checkout.reason_required";
/// The cabinet is locked. A code of the plugin's own starts with its id, and `locales/` has its
/// text; rCommander shows no other.
pub const LOCKED: &str = "01a2a278-b9de-7342-81a3-34494196bf0b.locked";
/// The cabinet does not answer, or refuses for a reason the plugin does not know.
pub const NO_ANSWER: &str = "01a2a278-b9de-7342-81a3-34494196bf0b.no_answer";

/// The setting's default, for a value this version does not know.
const DEFAULT_MINUTES: u32 = 60;

/// Whether the cabinet answers. It never fails: a cabinet that is not there is `Unreachable`.
pub fn status(http: &mut impl Http) -> SourceState {
    let Ok(answer) = http.send("GET", &format!("{CABINET}/status"), "") else {
        return SourceState::Unreachable;
    };
    match (answer.status, answer.body.trim_ascii()) {
        (200, b"ready") => SourceState::Ready,
        (200, b"locked") => SourceState::Locked,
        _ => SourceState::Unreachable,
    }
}

/// At most `limit` keys matching `query`. More than `limit` would be refused as a whole.
///
/// # Errors
///
/// The cabinet is locked or does not answer.
pub fn search(http: &mut impl Http, query: &str, limit: u32) -> Result<Vec<SecretEntry>, Failure> {
    let url = format!("{CABINET}/keys?find={}", encode(query));
    let found = text(http.send("GET", &url, "")?)?;
    Ok(found
        .lines()
        .filter_map(entry)
        .take(limit as usize)
        .collect())
}

/// One line of a search answer. Only the four columns are taken, whatever else a line holds.
fn entry(line: &str) -> Option<SecretEntry> {
    let mut columns = line.split('\t').map(str::trim);
    let id = columns.next().filter(|id| !id.is_empty())?;
    let title = columns.next().filter(|title| !title.is_empty());
    let mut optional = || {
        columns
            .next()
            .filter(|column| !column.is_empty())
            .map(str::to_owned)
    };
    Some(SecretEntry {
        id: id.to_owned(),
        title: title.unwrap_or(id).to_owned(),
        user: optional(),
        url: optional(),
    })
}

/// The secret `field` of key `id`, for good. rCommander asks it only of a source that does not
/// lend; the cabinet shows both ways.
///
/// # Errors
///
/// The cabinet is locked, does not answer, or has no such key or field.
pub fn get(http: &mut impl Http, id: &str, field: SecretField) -> Result<String, Failure> {
    let url = format!("{CABINET}/keys/{}/{}", encode(id), field.as_str());
    text(http.send("GET", &url, "")?)
}

/// How long a key is asked for: the person's setting, else the default.
#[must_use]
pub fn loan_minutes(setting: Option<&str>) -> u32 {
    setting
        .and_then(|minutes| minutes.parse().ok())
        .unwrap_or(DEFAULT_MINUTES)
}

/// Borrows the secret `field` of key `id` for a session on `target`.
///
/// # Errors
///
/// The cabinet wants a reason ([`REASON_REQUIRED`]), is locked, does not answer, or has no such key
/// or field.
pub fn checkout_for(
    http: &mut impl Http,
    minutes: u32,
    id: &str,
    field: SecretField,
    reason: Option<&str>,
    target: &LeaseTarget,
) -> Result<Grant, Failure> {
    let (minutes, port) = (minutes.to_string(), target.port.to_string());
    let form = [
        ("key", id),
        ("field", field.as_str()),
        ("minutes", minutes.as_str()),
        ("host", target.host.as_str()),
        ("port", port.as_str()),
        ("reason", reason.unwrap_or_default()),
    ]
    .map(|(name, value)| format!("{name}={}", encode(value)))
    .join("&");
    let answer = http.send("POST", &format!("{CABINET}/loans"), &form)?;
    // The cabinet decides whether it wants a reason; the plugin only passes the question on.
    if answer.status == 400 && answer.body.trim_ascii() == b"reason-missing" {
        return Err(Failure::coded(FailureKind::AccessDenied, REASON_REQUIRED));
    }
    loan(&text(answer)?).ok_or(Failure::of(FailureKind::BadData))
}

/// A loan as the cabinet writes it. The value comes last, after an empty line, because a private
/// key has lines of its own.
fn loan(text: &str) -> Option<Grant> {
    let (head, value) = text.split_once("\n\n")?;
    Some(Grant {
        id: named(head, "loan")?.to_owned(),
        value: value.to_owned(),
        user: named(head, "account").map(str::to_owned),
        expires: Some(named(head, "until")?.parse().ok()?),
    })
}

/// The value of the line `<name>: <value>`.
fn named<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix(": "))
}

/// Gives the loan `id` back. One the cabinet does not know is back already, or its time was up: that
/// is a success, since rCommander asks again after a failure and nothing is left to give back.
///
/// # Errors
///
/// The cabinet is locked or does not answer, so the key may still be out.
pub fn checkin(http: &mut impl Http, id: &str) -> Result<(), Failure> {
    let answer = http.send("DELETE", &format!("{CABINET}/loans/{}", encode(id)), "")?;
    if answer.status == 404 {
        return Ok(());
    }
    text(answer).map(|_| ())
}

/// The body of a `200` as text, any other status as its failure.
fn text(answer: HttpResponse) -> Result<String, Failure> {
    match answer.status {
        200 => String::from_utf8(answer.body).map_err(|_| Failure::of(FailureKind::BadData)),
        404 => Err(Failure::of(FailureKind::NotFound)),
        423 => Err(Failure::coded(FailureKind::AccessDenied, LOCKED)),
        _ => Err(Failure::coded(FailureKind::Io, NO_ANSWER)),
    }
}

/// `text` as one path segment or form value: unreserved characters as they are, every other byte
/// percent-encoded, so an id can never name another path.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
