//! What a secret source asks and answers, held to the host's rules (`docs/plugins.md`,
//! "Validation of plugin output"): ids it can be asked for again exactly, labels made safe to
//! show, a value of a bounded size; a lease's id as an entry's, its value as `get`'s
//! (RC-100-38); a lent account a plain login name (RC-130-11). A value of the source's own access
//! in an answer is masked where it is shown and refuses the answer everywhere else.

use rc_plugin_api::secrets::{SecretEntry, SecretField, SourceState};
use rc_plugin_types::{Failure, FailureKind};
use secrecy::SecretString;
use zeroize::Zeroizing;

use super::network::Network;
use crate::{
    bindings::secrets_world::exports::rcommander::plugin::secrets as wit,
    failure::{self, codes, readable},
};

/// The most entries one search answers.
pub const MAX_SEARCH_ENTRIES: u32 = 100;
/// The longest query handed to a plugin.
pub const MAX_QUERY_CHARS: usize = 256;
/// The longest entry id: handed back to `get` exactly, so it is never cut.
pub const MAX_ENTRY_ID_CHARS: usize = 256;
/// The longest title, user and address shown; longer ones are cut.
pub const MAX_ENTRY_TITLE_CHARS: usize = 200;
pub const MAX_ENTRY_TEXT_CHARS: usize = 512;
/// The largest secret `get` answers: a private key in PEM fits many times over (64 KiB).
pub const MAX_SECRET_BYTES: usize = 64 * 1024;
/// The longest reason for a checkout handed to a plugin.
pub const MAX_REASON_CHARS: usize = 500;
/// The longest account name a source lends.
const MAX_LENT_USER_CHARS: usize = 128;
/// The last second of the year 9999: a lease's end past it is no time.
const LAST_SECOND: u64 = 253_402_300_799;

/// A secret lent for a session, as `checkout` answered it (RC-100-38): the value only as a
/// secret, so its `Debug` shows none.
#[derive(Debug)]
pub struct Lease {
    /// The system's own id of the lease, handed back to `checkin` exactly.
    pub id: String,
    pub value: SecretString,
    /// The account the system lent, when it is another than the connection's (RC-130-11): a
    /// login name, plain or of a directory.
    pub user: Option<String>,
    /// When the system takes it back by itself, in Unix seconds; `None` when it does not.
    pub expires: Option<u64>,
}

/// Whether `id` can be handed to a plugin and back: not empty, not too long, no control
/// character.
pub(super) fn entry_id(id: &str) -> bool {
    !id.is_empty() && id.chars().count() <= MAX_ENTRY_ID_CHARS && !id.chars().any(char::is_control)
}

/// Whether `reason` can be handed to a plugin: some text, not too long, no control character.
pub(super) fn reason(reason: &str) -> bool {
    !reason.trim().is_empty()
        && reason.chars().count() <= MAX_REASON_CHARS
        && !reason.chars().any(char::is_control)
}

/// Whether `user` is a login name: a plain one, or one of a directory as `name@domain` or
/// `DOMAIN\\name`, both sides plain. It goes into the login alone, never into a command or an address.
fn user(user: &str) -> bool {
    let sides = user.split_once('@').or_else(|| user.split_once('\\'));
    user.len() <= MAX_LENT_USER_CHARS
        && match sides {
            Some((first, second)) => plain_name(first) && plain_name(second),
            None => plain_name(user),
        }
}

/// ASCII letters, digits, `.`, `_` and `-`, a letter, digit or `_` first: a `:`, a slash or a space
/// could change what the name is put into, a leading `-` be read as an option.
fn plain_name(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_alphanumeric() || first == '_')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

pub(super) fn state(state: wit::SourceState) -> SourceState {
    match state {
        wit::SourceState::Ready => SourceState::Ready,
        wit::SourceState::Locked => SourceState::Locked,
        wit::SourceState::Unreachable => SourceState::Unreachable,
        wit::SourceState::Unlicensed => SourceState::Unlicensed,
    }
}

pub(super) fn field(field: SecretField) -> wit::SecretField {
    match field {
        SecretField::Password => wit::SecretField::Password,
        SecretField::PrivateKey => wit::SecretField::PrivateKey,
        SecretField::Passphrase => wit::SecretField::Passphrase,
        SecretField::Totp => wit::SecretField::Totp,
    }
}

/// A search's answer: at most `limit` entries, each with an id that goes back exactly; titles,
/// users and addresses cut and their control characters spelled out.
pub(super) fn entries(
    raw: Vec<wit::SecretEntry>,
    limit: u32,
    network: &Network,
) -> Result<Vec<SecretEntry>, Failure> {
    if raw.len() > limit as usize {
        return Err(bad_output());
    }
    // Masked before it is cut, so a cut never leaves half a value behind.
    let label = |mut text: String, most: usize| {
        network.mask_in_place(&mut text);
        readable(&text, most)
    };
    let shown = |text: Option<String>| {
        text.filter(|text| !text.trim().is_empty())
            .map(|text| label(text, MAX_ENTRY_TEXT_CHARS))
    };
    raw.into_iter()
        .map(|entry| {
            if !entry_id(&entry.id) || network.holds_access(&entry.id) {
                return Err(bad_output());
            }
            Ok(SecretEntry {
                id: entry.id,
                title: label(entry.title, MAX_ENTRY_TITLE_CHARS),
                user: shown(entry.user),
                url: shown(entry.url),
            })
        })
        .collect()
}

fn bad_output() -> Failure {
    failure::coded(FailureKind::BadData, codes::PLUGIN_BAD_OUTPUT)
}

/// The value `get` answered, as a secret: never empty, never larger than
/// [`MAX_SECRET_BYTES`], no NUL, and never the source's own access, which would go to the
/// connection's server as its password. The string handed in is wiped, also when it is refused; the
/// secret is an exact copy, so making it moves no bytes into a buffer nobody wipes.
pub(super) fn secret(value: String, network: &Network) -> Result<SecretString, Failure> {
    let value = Zeroizing::new(value);
    if value.len() > MAX_SECRET_BYTES {
        return Err(failure::coded(
            FailureKind::BadData,
            codes::PLUGIN_OUTPUT_TOO_LARGE,
        ));
    }
    if value.is_empty() || value.contains('\0') || network.holds_access(&value) {
        return Err(bad_output());
    }
    Ok(SecretString::from(value.as_str()))
}

/// A lease `checkout` answered: its value held as [`secret`] holds `get`'s, wiped also when the
/// lease is refused; its id one `checkin` can be handed exactly.
pub(super) fn lease(raw: wit::Lease, network: &Network) -> Result<Lease, Failure> {
    let grant = wit::Grant {
        id: raw.id,
        value: raw.value,
        user: None,
        expires: raw.expires,
    };
    lent(grant, network)
}

/// What `checkout-for` answered: as [`lease`], its account a plain login name and its end a time
/// there is. An end that has passed is no refusal - clocks differ - and serves one connect.
pub(super) fn grant(raw: wit::Grant, network: &Network) -> Result<Lease, Failure> {
    let bad_user = raw
        .user
        .as_deref()
        .is_some_and(|name| !user(name) || network.holds_access(name));
    let bad_end = raw.expires.is_some_and(|expires| expires > LAST_SECOND);
    let lease = lent(raw, network)?;
    if bad_user || bad_end {
        return Err(bad_output());
    }
    Ok(lease)
}

fn lent(raw: wit::Grant, network: &Network) -> Result<Lease, Failure> {
    let value = secret(raw.value, network)?;
    if !entry_id(&raw.id) || network.holds_access(&raw.id) {
        return Err(bad_output());
    }
    Ok(Lease {
        id: raw.id,
        value,
        user: raw.user,
        expires: raw.expires,
    })
}
