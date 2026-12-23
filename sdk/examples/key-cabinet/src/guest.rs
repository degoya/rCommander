//! The component: `lib.rs` translated into the vocabulary of the contract. Built only for
//! `wasm32`; it holds no logic of its own, so it needs no test of its own.
#![allow(
    unsafe_code,
    reason = "the canonical-ABI glue wit-bindgen generates is the only unsafe code here"
)]

// A plugin outside this repository has its own copy of the contract: `path: "wit"`.
wit_bindgen::generate!({
    path: "../../../crates/rc-plugin-api/wit",
    world: "secrets-plugin",
});

use exports::rcommander::plugin::secrets::{self as wit, Guest};
use rcommander::plugin::{http, settings, types as wit_types};

use crate::types::{
    Failure, FailureKind, Http, HttpResponse, LeaseTarget, SecretField, SourceState,
};

struct Component;

/// The `http` interface: requests to the port the manifest grants, nothing else.
struct Cabinet;

impl Http for Cabinet {
    fn send(&mut self, method: &str, url: &str, body: &str) -> Result<HttpResponse, Failure> {
        http::request(method, url, &[], body.as_bytes())
            .map(|answer| HttpResponse {
                status: answer.status,
                body: answer.body,
            })
            // The failure's own code is the host's, which a plugin cannot answer with.
            .map_err(|_| Failure::coded(FailureKind::Io, crate::NO_ANSWER))
    }
}

impl Guest for Component {
    fn status() -> wit::SourceState {
        match crate::status(&mut Cabinet) {
            SourceState::Ready => wit::SourceState::Ready,
            SourceState::Locked => wit::SourceState::Locked,
            SourceState::Unreachable => wit::SourceState::Unreachable,
        }
    }

    fn search(query: String, limit: u32) -> Result<Vec<wit::SecretEntry>, wit_types::Failure> {
        let found = crate::search(&mut Cabinet, &query, limit).map_err(to_wit)?;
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
        crate::get(&mut Cabinet, &id, from_wit(field)).map_err(to_wit)
    }

    /// Asked only of a plugin built against a contract before 0.9.0; `checkout-for` took its place.
    fn checkout(
        _id: String,
        _field: wit::SecretField,
        _reason: Option<String>,
    ) -> Result<wit::Lease, wit_types::Failure> {
        Err(wit_types::Failure {
            kind: wit_types::FailureKind::NotSupported,
            code: None,
            params: Vec::new(),
        })
    }

    fn checkout_for(
        id: String,
        field: wit::SecretField,
        reason: Option<String>,
        target: wit::LeaseTarget,
    ) -> Result<wit::Grant, wit_types::Failure> {
        let minutes = crate::loan_minutes(settings::setting("loan_minutes").as_deref());
        let target = LeaseTarget {
            host: target.host,
            address: target.address,
            port: target.port,
            user: target.user,
        };
        crate::checkout_for(
            &mut Cabinet,
            minutes,
            &id,
            from_wit(field),
            reason.as_deref(),
            &target,
        )
        .map(|grant| wit::Grant {
            id: grant.id,
            value: grant.value,
            user: grant.user,
            expires: grant.expires,
        })
        .map_err(to_wit)
    }

    fn checkin(lease_id: String) -> Result<(), wit_types::Failure> {
        crate::checkin(&mut Cabinet, &lease_id).map_err(to_wit)
    }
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
        code: failure.code.map(str::to_owned),
        params: Vec::new(),
    }
}

export!(Component);
