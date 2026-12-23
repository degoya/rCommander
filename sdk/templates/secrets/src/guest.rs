//! The component: `src/lib.rs` translated into the vocabulary of `wit/rcommander.wit`. Built
//! only for `wasm32`; it holds no logic of its own, so it needs no test of its own.
#![allow(
    unsafe_code,
    reason = "the canonical-ABI glue wit-bindgen generates is the only unsafe code here"
)]

wit_bindgen::generate!({
    path: "wit",
    world: "secrets-plugin",
});

use exports::rcommander::plugin::secrets::{self as wit, Guest};
use rcommander::plugin::{http, types as wit_types};

use crate::types::{
    Failure, FailureKind, Grant, Http, HttpResponse, LeaseTarget, SecretField, SourceState,
};

struct Component;

/// The `http` interface: requests to the port the manifest grants, nothing else.
struct Bridge;

impl Http for Bridge {
    fn get(&mut self, url: &str) -> Result<HttpResponse, Failure> {
        send("GET", url, &[], &[])
    }

    fn post(&mut self, url: &str, form: &str) -> Result<HttpResponse, Failure> {
        let kind = "application/x-www-form-urlencoded".to_owned();
        let headers = [("Content-Type".to_owned(), kind)];
        send("POST", url, &headers, form.as_bytes())
    }
}

fn send(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<HttpResponse, Failure> {
    http::request(method, url, headers, body)
        .map(|answer| HttpResponse {
            status: answer.status,
            body: answer.body,
        })
        .map_err(|_| Failure::of(FailureKind::Io))
}

impl Guest for Component {
    fn status() -> wit::SourceState {
        match crate::status(&mut Bridge) {
            SourceState::Ready => wit::SourceState::Ready,
            SourceState::Locked => wit::SourceState::Locked,
            SourceState::Unreachable => wit::SourceState::Unreachable,
            SourceState::Unlicensed => wit::SourceState::Unlicensed,
        }
    }

    fn search(query: String, limit: u32) -> Result<Vec<wit::SecretEntry>, wit_types::Failure> {
        let found = crate::search(&mut Bridge, &query, limit).map_err(to_wit)?;
        Ok(found
            .into_iter()
            .map(|entry| wit::SecretEntry {
                id: entry.id,
                title: entry.title,
                user: entry.user,
                url: entry.url,
            })
            .collect())
    }

    fn get(id: String, field: wit::SecretField) -> Result<String, wit_types::Failure> {
        crate::get(&mut Bridge, &id, from_wit(field)).map_err(to_wit)
    }

    // rCommander asks the following only when the manifest says `[secrets] checkout = true`, and
    // `checkout-for` in place of `checkout`, which is there for the contracts before 0.9.0.

    fn checkout(
        id: String,
        field: wit::SecretField,
        reason: Option<String>,
    ) -> Result<wit::Lease, wit_types::Failure> {
        let lent = lend(&id, field, reason.as_deref(), None)?;
        Ok(wit::Lease {
            id: lent.id,
            value: lent.value,
            expires: lent.expires,
        })
    }

    fn checkout_for(
        id: String,
        field: wit::SecretField,
        reason: Option<String>,
        target: wit::LeaseTarget,
    ) -> Result<wit::Grant, wit_types::Failure> {
        let target = LeaseTarget {
            host: target.host,
            address: target.address,
            port: target.port,
            user: target.user,
        };
        let lent = lend(&id, field, reason.as_deref(), Some(&target))?;
        Ok(wit::Grant {
            id: lent.id,
            value: lent.value,
            user: lent.user,
            expires: lent.expires,
        })
    }

    fn checkin(lease_id: String) -> Result<(), wit_types::Failure> {
        crate::checkin(&mut Bridge, &lease_id).map_err(to_wit)
    }
}

fn lend(
    id: &str,
    field: wit::SecretField,
    reason: Option<&str>,
    target: Option<&LeaseTarget>,
) -> Result<Grant, wit_types::Failure> {
    crate::checkout(&mut Bridge, id, from_wit(field), reason, target).map_err(to_wit)
}

fn from_wit(field: wit::SecretField) -> SecretField {
    match field {
        wit::SecretField::Password => SecretField::Password,
        wit::SecretField::PrivateKey => SecretField::PrivateKey,
        wit::SecretField::Passphrase => SecretField::Passphrase,
        wit::SecretField::Totp => SecretField::Totp,
    }
}

fn to_wit(failure: Failure) -> wit_types::Failure {
    wit_types::Failure {
        kind: match failure.kind {
            FailureKind::NotFound => wit_types::FailureKind::NotFound,
            FailureKind::AccessDenied => wit_types::FailureKind::AccessDenied,
            FailureKind::BadData => wit_types::FailureKind::BadData,
            FailureKind::Io => wit_types::FailureKind::Io,
        },
        code: failure.code,
        params: Vec::new(),
    }
}

export!(Component);
