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
use rcommander::plugin::{connection, http, http_streams, source, types as wit_types};

use crate::types::{Entry, Failure, FailureKind, Host, HttpResponse};

struct Component;

/// The interfaces of the world, for one call: `out` is the sink of a `read`, `src` the file of a
/// `write`.
#[derive(Default)]
struct Call {
    out: Option<wit_types::Sink>,
    src: Option<wit_types::Source>,
}

impl Host for Call {
    fn field(&mut self, name: &str) -> Option<String> {
        connection::field(name)
    }

    fn request(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
    ) -> Result<HttpResponse, Failure> {
        http::request(method, path, headers, &[])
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

    fn size(&mut self) -> u64 {
        self.src.map_or(0, |src| source::info(src).size)
    }

    fn put(
        &mut self,
        path: &str,
        headers: &[(String, String)],
        length: u64,
    ) -> Result<HttpResponse, Failure> {
        let src = self
            .src
            .ok_or_else(|| Failure::of(FailureKind::NotSupported))?;
        http_streams::send("PUT", path, headers, src, 0, length)
            .map(response)
            .map_err(from_wit)
    }

    fn should_stop(&mut self) -> bool {
        source::should_stop()
    }
}

impl Guest for Component {
    fn list(path: String, cursor: Option<String>) -> Result<wit::Listing, wit_types::Failure> {
        let (entries, next) =
            crate::list(&mut Call::default(), &path, cursor.as_deref()).map_err(to_wit)?;
        Ok(wit::Listing {
            entries: entries.into_iter().map(entry).collect(),
            next,
        })
    }

    fn stat(path: String) -> Result<wit_types::Entry, wit_types::Failure> {
        crate::stat(&mut Call::default(), &path)
            .map(entry)
            .map_err(to_wit)
    }

    fn read(
        path: String,
        offset: u64,
        length: Option<u64>,
        out: wit_types::Sink,
    ) -> Result<(), wit_types::Failure> {
        let mut call = Call {
            out: Some(out),
            src: None,
        };
        crate::read(&mut call, &path, offset, length).map_err(to_wit)
    }

    fn write(
        path: String,
        mode: wit::WriteMode,
        src: wit_types::Source,
    ) -> Result<(), wit_types::Failure> {
        let create_new = match mode {
            wit::WriteMode::CreateNew => true,
            wit::WriteMode::Truncate => false,
            // Never asked for: the manifest does not name `append`.
            wit::WriteMode::Append => return Err(not_supported()),
        };
        let mut call = Call {
            out: None,
            src: Some(src),
        };
        crate::write(&mut call, &path, create_new).map_err(to_wit)
    }

    fn mkdir(path: String) -> Result<(), wit_types::Failure> {
        crate::mkdir(&mut Call::default(), &path).map_err(to_wit)
    }

    fn remove_file(path: String) -> Result<(), wit_types::Failure> {
        crate::remove_file(&mut Call::default(), &path).map_err(to_wit)
    }

    fn remove_dir(path: String) -> Result<(), wit_types::Failure> {
        crate::remove_dir(&mut Call::default(), &path).map_err(to_wit)
    }

    fn stat_version(path: String) -> Result<Option<String>, wit_types::Failure> {
        crate::stat_version(&mut Call::default(), &path).map_err(to_wit)
    }

    fn read_version(
        path: String,
        version: String,
        offset: u64,
        length: u64,
        out: wit_types::Sink,
    ) -> Result<(), wit_types::Failure> {
        let mut call = Call {
            out: Some(out),
            src: None,
        };
        crate::read_version(&mut call, &path, &version, (offset, length)).map_err(to_wit)
    }

    fn write_version(
        path: String,
        version: String,
        src: wit_types::Source,
    ) -> Result<(), wit_types::Failure> {
        let mut call = Call {
            out: None,
            src: Some(src),
        };
        crate::write_version(&mut call, &path, &version).map_err(to_wit)
    }

    fn remove_version(path: String, version: String) -> Result<(), wit_types::Failure> {
        crate::remove_version(&mut Call::default(), &path, &version).map_err(to_wit)
    }

    // rCommander calls none of these: the manifest does not name their features.

    fn rename_version(
        _old: String,
        _new: String,
        _version: String,
    ) -> Result<(), wit_types::Failure> {
        Err(not_supported())
    }

    fn rename(_old: String, _new: String, _replace: bool) -> Result<(), wit_types::Failure> {
        Err(not_supported())
    }

    fn set_mtime(_path: String, _modified: String) -> Result<(), wit_types::Failure> {
        Err(not_supported())
    }

    fn set_attributes(_path: String, _attributes: u32) -> Result<(), wit_types::Failure> {
        Err(not_supported())
    }

    fn free_space(_path: String) -> Option<u64> {
        None
    }
}

fn not_supported() -> wit_types::Failure {
    to_wit(Failure::of(FailureKind::NotSupported))
}

fn response(answer: http::HttpResponse) -> HttpResponse {
    HttpResponse {
        status: answer.status,
        headers: answer.headers,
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
            FailureKind::Exists => wit_types::FailureKind::Exists,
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
