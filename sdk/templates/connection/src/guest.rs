//! The component: `src/lib.rs` translated into the vocabulary of `wit/rcommander.wit`. Built
//! only for `wasm32`; it holds no logic of its own, so it needs no test of its own.
#![allow(
    unsafe_code,
    reason = "the canonical-ABI glue wit-bindgen generates is the only unsafe code here"
)]

wit_bindgen::generate!({
    path: "wit",
    world: "connection-plugin",
});

use exports::rcommander::plugin::filesystem::{self as wit, Guest};
use rcommander::plugin::{connection, http, http_streams, types as wit_types};

use crate::types::{Entry, Failure, FailureKind, Host, HttpResponse};

struct Component;

/// The interfaces of the world, for one call; `out` is the sink of a `read`.
struct Call {
    out: Option<wit_types::Sink>,
}

impl Host for Call {
    fn field(&mut self, name: &str) -> Option<String> {
        connection::field(name)
    }

    fn get(&mut self, path: &str, headers: &[(String, String)]) -> Result<HttpResponse, Failure> {
        http::request("GET", path, headers, &[])
            .map(response)
            .map_err(from_wit)
    }

    fn receive(
        &mut self,
        path: &str,
        headers: &[(String, String)],
        length: u64,
    ) -> Result<HttpResponse, Failure> {
        let out = self
            .out
            .ok_or_else(|| Failure::of(FailureKind::NotSupported))?;
        http_streams::receive(path, headers, out, length)
            .map(response)
            .map_err(from_wit)
    }
}

const READ_ONLY: Failure = Failure {
    kind: FailureKind::NotSupported,
    code: None,
};

impl Guest for Component {
    fn list(path: String, cursor: Option<String>) -> Result<wit::Listing, wit_types::Failure> {
        let (entries, next) =
            crate::list(&mut Call { out: None }, &path, cursor.as_deref()).map_err(to_wit)?;
        Ok(wit::Listing {
            entries: entries.into_iter().map(entry).collect(),
            next,
        })
    }

    fn stat(path: String) -> Result<wit_types::Entry, wit_types::Failure> {
        crate::stat(&mut Call { out: None }, &path)
            .map(entry)
            .map_err(to_wit)
    }

    fn read(
        path: String,
        offset: u64,
        length: Option<u64>,
        out: wit_types::Sink,
    ) -> Result<(), wit_types::Failure> {
        crate::read(&mut Call { out: Some(out) }, &path, offset, length).map_err(to_wit)
    }

    // rCommander calls none of these: the manifest names no `features`.

    fn write(
        _path: String,
        _mode: wit::WriteMode,
        _src: wit_types::Source,
    ) -> Result<(), wit_types::Failure> {
        Err(to_wit(READ_ONLY))
    }

    fn rename(_old: String, _new: String, _replace: bool) -> Result<(), wit_types::Failure> {
        Err(to_wit(READ_ONLY))
    }

    fn mkdir(_path: String) -> Result<(), wit_types::Failure> {
        Err(to_wit(READ_ONLY))
    }

    fn remove_file(_path: String) -> Result<(), wit_types::Failure> {
        Err(to_wit(READ_ONLY))
    }

    fn remove_dir(_path: String) -> Result<(), wit_types::Failure> {
        Err(to_wit(READ_ONLY))
    }

    fn set_mtime(_path: String, _modified: String) -> Result<(), wit_types::Failure> {
        Err(to_wit(READ_ONLY))
    }

    fn set_attributes(_path: String, _attributes: u32) -> Result<(), wit_types::Failure> {
        Err(to_wit(READ_ONLY))
    }

    fn free_space(_path: String) -> Option<u64> {
        None
    }
}

fn response(answer: http::HttpResponse) -> HttpResponse {
    HttpResponse {
        status: answer.status,
        body: answer.body,
    }
}

fn entry(entry: Entry) -> wit_types::Entry {
    wit_types::Entry {
        name: entry.name,
        kind: if entry.folder {
            wit_types::EntryKind::Folder
        } else {
            wit_types::EntryKind::File
        },
        size: entry.size,
        modified: entry.modified,
        attributes: 0,
    }
}

fn from_wit(failure: wit_types::Failure) -> Failure {
    Failure {
        kind: match failure.kind {
            wit_types::FailureKind::NotFound => FailureKind::NotFound,
            wit_types::FailureKind::AccessDenied => FailureKind::AccessDenied,
            wit_types::FailureKind::NotSupported => FailureKind::NotSupported,
            wit_types::FailureKind::BadData => FailureKind::BadData,
            wit_types::FailureKind::Cancelled => FailureKind::Cancelled,
            _ => FailureKind::Io,
        },
        code: failure.code,
    }
}

fn to_wit(failure: Failure) -> wit_types::Failure {
    wit_types::Failure {
        kind: match failure.kind {
            FailureKind::NotFound => wit_types::FailureKind::NotFound,
            FailureKind::AccessDenied => wit_types::FailureKind::AccessDenied,
            FailureKind::NotSupported => wit_types::FailureKind::NotSupported,
            FailureKind::BadData => wit_types::FailureKind::BadData,
            FailureKind::Cancelled => wit_types::FailureKind::Cancelled,
            FailureKind::Io => wit_types::FailureKind::Io,
        },
        code: failure.code,
        params: Vec::new(),
    }
}

export!(Component);
