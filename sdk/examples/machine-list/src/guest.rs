//! The component: `lib.rs` translated into the vocabulary of the contract. Built only for
//! `wasm32`; it holds no logic of its own, so it needs no test of its own.
#![allow(
    unsafe_code,
    reason = "the canonical-ABI glue wit-bindgen generates is the only unsafe code here"
)]

// A plugin outside this repository has its own copy of the contract: `path: "wit"`.
wit_bindgen::generate!({
    path: "../../../crates/rc-plugin-api/wit",
    world: "inventory-plugin",
});

use exports::rcommander::plugin::inventory::{self as wit, Guest};
use rcommander::plugin::{host, http, settings, types as wit_types};

use crate::types::{Failure, FailureKind, Host, HttpResponse, Protocol};

struct Component;

/// rCommander's side: requests to the address the person entered, the log and the settings.
struct Imports;

impl Host for Imports {
    fn get(&mut self, path: &str, headers: &[(String, String)]) -> Result<HttpResponse, Failure> {
        http::request("GET", path, headers, &[])
            .map(|answer| HttpResponse {
                status: answer.status,
                body: answer.body,
            })
            // The failure's code is the host's, which a plugin cannot answer with.
            .map_err(|_| Failure::of(FailureKind::Io))
    }

    fn log(&mut self, level: &str, message: &str) {
        host::log(level, message);
    }

    fn setting(&mut self, name: &str) -> Option<String> {
        settings::setting(name)
    }
}

impl Guest for Component {
    fn list() -> Result<Vec<wit::InventoryHost>, wit_types::Failure> {
        let hosts = crate::list(&mut Imports).map_err(to_wit)?;
        Ok(hosts
            .into_iter()
            .map(|host| wit::InventoryHost {
                external_id: host.external_id,
                name: host.name,
                address: host.address,
                port: host.port,
                protocol: match host.protocol {
                    Protocol::Ssh => wit::Protocol::Ssh,
                    Protocol::Sftp => wit::Protocol::Sftp,
                    Protocol::Ftp => wit::Protocol::Ftp,
                    Protocol::Ftps => wit::Protocol::Ftps,
                },
                user: host.user,
                folder: host.folder,
                tags: host.tags,
                note: host.note,
            })
            .collect())
    }
}

fn to_wit(failure: Failure) -> wit_types::Failure {
    wit_types::Failure {
        kind: match failure.kind {
            FailureKind::AccessDenied => wit_types::FailureKind::AccessDenied,
            FailureKind::BadData => wit_types::FailureKind::BadData,
            FailureKind::Io => wit_types::FailureKind::Io,
        },
        code: failure.code.map(str::to_owned),
        params: failure.params,
    }
}

export!(Component);
