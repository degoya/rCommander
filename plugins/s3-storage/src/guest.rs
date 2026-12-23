//! The component: `src/lib.rs` translated into the connection world of
//! `crates/rc-plugin-api/wit/rcommander.wit`. Built only for `wasm32`; nothing here decides
//! anything, so it needs no test of its own - the conformance run of `scripts/build-plugins.sh`
//! asks the built component.
#![allow(
    unsafe_code,
    reason = "the canonical-ABI glue wit-bindgen generates is the only unsafe code here"
)]

wit_bindgen::generate!({
    path: "../../crates/rc-plugin-api/wit",
    world: "connection-plugin",
});

use std::cell::RefCell;

use exports::rcommander::plugin::filesystem::{self as wit, Guest};
use rcommander::plugin::{connection, host, http, http_streams, sink, source, types as wit_types};

use crate::S3;
use crate::types::{
    Entry, EntryKind, Failure, FailureKind, Host, HttpResponse, Sink, Source, WriteMode,
};

struct Component;

thread_local! {
    static STORAGE: RefCell<S3> = RefCell::new(S3::default());
}

/// The interfaces of the world.
struct World;

impl Host for World {
    fn log(&mut self, level: &str, message: &str) {
        host::log(level, message);
    }

    fn source_size(&mut self, src: Source) -> u64 {
        source::info(src).size
    }

    fn should_stop(&mut self) -> bool {
        source::should_stop()
    }

    fn field(&mut self, name: &str) -> Option<String> {
        connection::field(name)
    }

    fn http(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<HttpResponse, Failure> {
        http::request(method, url, headers, body)
            .map(response)
            .map_err(from_wit)
    }

    fn send(
        &mut self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Source,
        offset: u64,
        length: u64,
    ) -> Result<HttpResponse, Failure> {
        http_streams::send(method, url, headers, body, offset, length)
            .map(response)
            .map_err(from_wit)
    }

    fn receive(
        &mut self,
        url: &str,
        headers: &[(String, String)],
        out: Sink,
        length: u64,
    ) -> Result<HttpResponse, Failure> {
        http_streams::receive(url, headers, out, length)
            .map(response)
            .map_err(from_wit)
    }

    fn committed(&mut self, out: Sink) -> u64 {
        sink::committed(out)
    }
}

/// Runs one call on the store's storage.
fn with<T>(
    run: impl FnOnce(&mut S3, &mut dyn Host) -> Result<T, Failure>,
) -> Result<T, wit_types::Failure> {
    STORAGE.with(|storage| run(&mut storage.borrow_mut(), &mut World).map_err(to_wit))
}

impl Guest for Component {
    fn list(path: String, cursor: Option<String>) -> Result<wit::Listing, wit_types::Failure> {
        with(|s3, host| s3.list(host, &path, cursor.as_deref())).map(|listing| wit::Listing {
            entries: listing.entries.into_iter().map(entry).collect(),
            next: listing.next,
        })
    }

    fn stat(path: String) -> Result<wit_types::Entry, wit_types::Failure> {
        with(|s3, host| s3.stat(host, &path)).map(entry)
    }

    fn read(
        path: String,
        offset: u64,
        length: Option<u64>,
        out: wit_types::Sink,
    ) -> Result<(), wit_types::Failure> {
        with(|s3, host| s3.read(host, &path, offset, length, out))
    }

    fn write(
        path: String,
        mode: wit::WriteMode,
        src: wit_types::Source,
    ) -> Result<(), wit_types::Failure> {
        let mode = match mode {
            wit::WriteMode::CreateNew => WriteMode::CreateNew,
            wit::WriteMode::Truncate => WriteMode::Truncate,
            wit::WriteMode::Append => WriteMode::Append,
        };
        with(|s3, host| s3.write(host, &path, mode, src))
    }

    fn rename(old_path: String, new_path: String, replace: bool) -> Result<(), wit_types::Failure> {
        with(|s3, host| s3.rename(host, &old_path, &new_path, replace))
    }

    fn mkdir(path: String) -> Result<(), wit_types::Failure> {
        with(|s3, host| s3.mkdir(host, &path))
    }

    fn remove_file(path: String) -> Result<(), wit_types::Failure> {
        with(|s3, host| s3.remove_file(host, &path))
    }

    fn remove_dir(path: String) -> Result<(), wit_types::Failure> {
        with(|s3, host| s3.remove_dir(host, &path))
    }

    // Neither is a feature of the manifest, so rCommander never calls them.

    fn set_mtime(_path: String, _modified: String) -> Result<(), wit_types::Failure> {
        Err(to_wit(Failure::of(FailureKind::NotSupported)))
    }

    fn set_attributes(_path: String, _attributes: u32) -> Result<(), wit_types::Failure> {
        Err(to_wit(Failure::of(FailureKind::NotSupported)))
    }

    fn free_space(_path: String) -> Option<u64> {
        None
    }

    fn stat_version(path: String) -> Result<Option<String>, wit_types::Failure> {
        with(|s3, host| s3.stat_version(host, &path))
    }

    fn read_version(
        path: String,
        version: String,
        offset: u64,
        length: u64,
        out: wit_types::Sink,
    ) -> Result<(), wit_types::Failure> {
        with(|s3, host| s3.read_version(host, (&path, &version), (offset, length), out))
    }

    fn write_version(
        path: String,
        version: String,
        src: wit_types::Source,
    ) -> Result<(), wit_types::Failure> {
        with(|s3, host| s3.write_version(host, (&path, &version), src))
    }

    fn rename_version(
        old_path: String,
        new_path: String,
        version: String,
    ) -> Result<(), wit_types::Failure> {
        with(|s3, host| s3.rename_version(host, &old_path, (&new_path, &version)))
    }

    fn remove_version(path: String, version: String) -> Result<(), wit_types::Failure> {
        with(|s3, host| s3.remove_version(host, (&path, &version)))
    }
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
        kind: match entry.kind {
            EntryKind::File => wit_types::EntryKind::File,
            EntryKind::Folder => wit_types::EntryKind::Folder,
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
            wit_types::FailureKind::Exists => FailureKind::Exists,
            wit_types::FailureKind::AccessDenied => FailureKind::AccessDenied,
            wit_types::FailureKind::NotSupported => FailureKind::NotSupported,
            wit_types::FailureKind::BadData => FailureKind::BadData,
            wit_types::FailureKind::WrongPassword => FailureKind::WrongPassword,
            wit_types::FailureKind::Cancelled => FailureKind::Cancelled,
            wit_types::FailureKind::Io => FailureKind::Io,
            wit_types::FailureKind::Other => FailureKind::Other,
        },
        code: failure.code,
        params: failure.params.into_iter().collect(),
    }
}

fn to_wit(failure: Failure) -> wit_types::Failure {
    wit_types::Failure {
        kind: match failure.kind {
            FailureKind::NotFound => wit_types::FailureKind::NotFound,
            FailureKind::Exists => wit_types::FailureKind::Exists,
            FailureKind::AccessDenied => wit_types::FailureKind::AccessDenied,
            FailureKind::NotSupported => wit_types::FailureKind::NotSupported,
            FailureKind::BadData => wit_types::FailureKind::BadData,
            FailureKind::WrongPassword => wit_types::FailureKind::WrongPassword,
            FailureKind::Cancelled => wit_types::FailureKind::Cancelled,
            FailureKind::Io => wit_types::FailureKind::Io,
            FailureKind::Other => wit_types::FailureKind::Other,
        },
        code: failure.code,
        params: failure.params.into_iter().collect(),
    }
}

export!(Component);
