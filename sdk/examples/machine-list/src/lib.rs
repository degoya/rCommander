//! Machine list: an example of an inventory. rCommander keeps a folder of connections in step with
//! the machines of a list; what the person adds to a connection is never touched.
//!
//! The list is invented: `examples/list_server.rs` is a small one to run beside the plugin. It answers
//! JSON, a page at a time:
//!
//! - `GET /v1/machines?state=<active|all>&size=100&page=1` with `Authorization: Bearer <token>`:
//!   `{ "pages": 3, "machines": [ ... ] }`, a machine being
//!   `{ "id": 17, "name", "address", "port", "protocol", "user", "place": ["North", "Rack 2"],
//!   "tags": [], "note" }`.
//!
//! What rCommander promises an inventory, and what it expects:
//!
//! - A relative path goes to the address the person entered; the plugin never learns it.
//! - The token is a marker, filled in on the way out; the plugin never sees it.
//! - The answer is the whole list or a failure. A machine that is missing from it is taken for
//!   gone, so a page that does not come fails the call instead of shortening the list.
//! - Every host is checked again. One that breaks a rule is left out, and its id - when it has
//!   one - keeps its connection from being marked as gone.
//! - At most 10 000 hosts, at most 50 log lines a call.
//!
//! The logic is plain Rust over the shapes of `types.rs`; `guest.rs` translates it into the
//! contract.

pub mod types;

#[cfg(target_arch = "wasm32")]
mod guest;

use serde_json::Value;
use types::{Failure, FailureKind, Host, InventoryHost, Protocol};

/// The header the token goes in; the marker names the slot of `manifest.toml`.
pub const AUTHORIZATION: (&str, &str) = ("Authorization", "Bearer {{secret:api_token}}");
/// The most hosts rCommander takes.
pub const MAX_HOSTS: usize = 10_000;
/// The machines asked for with one request; the server may answer fewer.
const PAGE_SIZE: usize = 100;
/// The most requests of one call, whatever number of pages a server claims to have.
pub const MAX_PAGES: u64 = 1_000;

/// A server that does not take the token. `locales/` has the texts of the codes.
pub const TOKEN_REFUSED: &str = "01a2a278-b9de-7342-81a3-344a34a2ec2b.token_refused";
/// An answer that is no machine list.
pub const BAD_ANSWER: &str = "01a2a278-b9de-7342-81a3-344a34a2ec2b.bad_answer";
/// More machines than rCommander takes.
pub const TOO_MANY: &str = "01a2a278-b9de-7342-81a3-344a34a2ec2b.too_many";

/// One page of the list, its machines still as they came.
struct Page {
    pages: u64,
    machines: Vec<Value>,
}

/// Every machine of the list.
///
/// # Errors
///
/// A page that does not come, is no machine list, or belongs to a list that is too long.
pub fn list(host: &mut impl Host) -> Result<Vec<InventoryHost>, Failure> {
    // Compared with the values the manifest names, so nothing else ever gets into the address.
    let state = match host.setting("machines").as_deref() {
        Some("all") => "all",
        _ => "active",
    };
    let mut hosts = Vec::new();
    let mut seen = 0_usize;
    let mut unusable = 0_usize;
    let mut number = 1;
    loop {
        let page = page(host, state, number)?;
        seen += page.machines.len();
        if seen > MAX_HOSTS || page.pages > MAX_PAGES {
            return Err(Failure::coded(FailureKind::BadData, TOO_MANY).with("limit", MAX_HOSTS));
        }
        for machine in &page.machines {
            let (found, usable) = read(machine);
            hosts.extend(found);
            unusable += usize::from(!usable);
        }
        if number >= page.pages {
            break;
        }
        number += 1;
    }
    // One line with a count, not one per machine: a list of thousands must not fill the log.
    if unusable > 0 {
        host.log(
            "info",
            &format!("left out {unusable} of {seen}: no id, address, port or known protocol"),
        );
    }
    Ok(hosts)
}

fn page(host: &mut impl Host, state: &str, number: u64) -> Result<Page, Failure> {
    let path = format!("/v1/machines?state={state}&size={PAGE_SIZE}&page={number}");
    let headers = [(AUTHORIZATION.0.to_owned(), AUTHORIZATION.1.to_owned())];
    let answer = host.get(&path, &headers)?;
    match answer.status {
        200 => {}
        401 | 403 => return Err(Failure::coded(FailureKind::AccessDenied, TOKEN_REFUSED)),
        _ => return Err(Failure::of(FailureKind::Io)),
    }
    let bad = || Failure::coded(FailureKind::BadData, BAD_ANSWER);
    let mut body: Value = serde_json::from_slice(&answer.body).map_err(|_| bad())?;
    let pages = body.get("pages").and_then(Value::as_u64).ok_or_else(bad)?;
    match body.get_mut("machines").map(Value::take) {
        Some(Value::Array(machines)) => Ok(Page { pages, machines }),
        _ => Err(bad()),
    }
}

/// One machine as a host, and whether it can be reached.
///
/// A machine without an id is dropped: nothing could match it again. One with an id and no usable
/// address is handed over all the same, with an empty address and port 0. rCommander leaves such a
/// host out, but it has seen the id, so a connection made earlier is not marked as gone because of a
/// gap in the list.
fn read(machine: &Value) -> (Option<InventoryHost>, bool) {
    let Some(id) = machine.get("id").and_then(Value::as_u64) else {
        return (None, false);
    };
    let reached = reached(machine);
    let usable = reached.is_some();
    let (address, port, protocol) = reached.unwrap_or(("", 0, Protocol::Ssh));
    let host = InventoryHost {
        external_id: id.to_string(),
        name: text(machine, "name").unwrap_or(address).to_owned(),
        address: address.to_owned(),
        port,
        protocol,
        user: text(machine, "user").map(str::to_owned),
        // A `/` in the name of a place would be one more folder.
        folder: texts(machine, "place")
            .map(|place| place.replace('/', "-"))
            .collect::<Vec<_>>()
            .join("/"),
        tags: texts(machine, "tags").map(str::to_owned).collect(),
        note: text(machine, "note").map(str::to_owned),
    };
    (Some(host), usable)
}

/// Where a machine is reached; `None` when the list does not say it.
fn reached(machine: &Value) -> Option<(&str, u16, Protocol)> {
    let protocol = match text(machine, "protocol")? {
        "ssh" => Protocol::Ssh,
        "sftp" => Protocol::Sftp,
        "ftp" => Protocol::Ftp,
        "ftps" => Protocol::Ftps,
        _ => return None,
    };
    let port = machine.get("port")?.as_u64()?;
    let port = u16::try_from(port).ok().filter(|port| *port != 0)?;
    Some((text(machine, "address")?, port, protocol))
}

/// The text under `name`, trimmed; `None` when there is none.
fn text<'a>(machine: &'a Value, name: &str) -> Option<&'a str> {
    let text = machine.get(name)?.as_str()?.trim();
    (!text.is_empty()).then_some(text)
}

/// The texts of the list under `name`; anything else in it is passed over.
fn texts<'a>(machine: &'a Value, name: &str) -> impl Iterator<Item = &'a str> + use<'a> {
    machine
        .get(name)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
