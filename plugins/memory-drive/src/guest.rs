//! The component: the logic of this crate translated into the vocabulary of the contract. Built
//! only for `wasm32`; it holds no logic of its own, so it needs no test of its own.
#![allow(
    unsafe_code,
    reason = "the canonical-ABI glue wit-bindgen generates is the only unsafe code here"
)]

wit_bindgen::generate!({
    path: "../../crates/rc-plugin-api/wit",
    world: "filesystem-plugin",
});

use std::cell::RefCell;

use exports::rcommander::plugin::filesystem::{self as wit, Guest};
use rc_plugin_kit::types::{Failure, FailureKind, Sink, Source};
use rcommander::plugin::{host, sink, source, types as wit_types};

use crate::tree::{Entry, Mode, Tree};

struct Component;

thread_local! {
    /// The drive of this store.
    static TREE: RefCell<Tree> = RefCell::new(Tree::salted(&host::random_bytes(8)));
}

/// The file behind a `source` handle.
struct Handle(wit_types::Source);

impl Source for Handle {
    fn size(&self) -> u64 {
        source::info(self.0).size
    }

    fn read_at(&mut self, offset: u64, length: u32) -> Result<Vec<u8>, Failure> {
        source::read_at(self.0, offset, length).map_err(from_wit)
    }

    fn should_stop(&mut self) -> bool {
        source::should_stop()
    }
}

/// The target of a `read`.
struct Out(wit_types::Sink);

impl Sink for Out {
    fn write_at(&mut self, offset: u64, bytes: &[u8]) -> Result<(), Failure> {
        sink::write_at(self.0, offset, bytes).map_err(from_wit)
    }
}

fn with<T>(call: impl FnOnce(&mut Tree) -> Result<T, Failure>) -> Result<T, wit_types::Failure> {
    TREE.with(|tree| call(&mut tree.borrow_mut()))
        .map_err(to_wit)
}

impl Guest for Component {
    fn list(path: String, cursor: Option<String>) -> Result<wit::Listing, wit_types::Failure> {
        let (entries, next) = with(|tree| tree.list(&path, cursor.as_deref()))?;
        Ok(wit::Listing {
            entries: entries.into_iter().map(entry).collect(),
            next,
        })
    }

    fn stat(path: String) -> Result<wit_types::Entry, wit_types::Failure> {
        with(|tree| tree.stat(&path)).map(entry)
    }

    fn read(
        path: String,
        offset: u64,
        length: Option<u64>,
        out: wit_types::Sink,
    ) -> Result<(), wit_types::Failure> {
        with(|tree| tree.read(&path, offset, length, &mut Out(out)))
    }

    fn write(
        path: String,
        mode: wit::WriteMode,
        src: wit_types::Source,
    ) -> Result<(), wit_types::Failure> {
        let mode = match mode {
            wit::WriteMode::CreateNew => Mode::CreateNew,
            wit::WriteMode::Truncate => Mode::Truncate,
            wit::WriteMode::Append => Mode::Append,
        };
        let now = host::now_unix_seconds();
        with(|tree| tree.write(&path, mode, &mut Handle(src), now))
    }

    fn rename(old: String, new: String, replace: bool) -> Result<(), wit_types::Failure> {
        with(|tree| tree.rename(&old, &new, replace))
    }

    fn mkdir(path: String) -> Result<(), wit_types::Failure> {
        with(|tree| tree.mkdir(&path, host::now_unix_seconds()))
    }

    fn remove_file(path: String) -> Result<(), wit_types::Failure> {
        with(|tree| tree.remove_file(&path))
    }

    fn remove_dir(path: String) -> Result<(), wit_types::Failure> {
        with(|tree| tree.remove_dir(&path))
    }

    fn set_mtime(path: String, modified: String) -> Result<(), wit_types::Failure> {
        with(|tree| tree.set_mtime(&path, modified))
    }

    fn set_attributes(path: String, attributes: u32) -> Result<(), wit_types::Failure> {
        with(|tree| tree.set_attributes(&path, attributes))
    }

    fn free_space(_path: String) -> Option<u64> {
        TREE.with(|tree| Some(tree.borrow().free()))
    }

    fn stat_version(path: String) -> Result<Option<String>, wit_types::Failure> {
        with(|tree| tree.version(&path))
    }

    fn read_version(
        path: String,
        version: String,
        offset: u64,
        length: u64,
        out: wit_types::Sink,
    ) -> Result<(), wit_types::Failure> {
        with(|tree| {
            tree.still(&path, &version)?;
            tree.read(&path, offset, Some(length), &mut Out(out))
        })
    }

    fn write_version(
        path: String,
        version: String,
        src: wit_types::Source,
    ) -> Result<(), wit_types::Failure> {
        let now = host::now_unix_seconds();
        with(|tree| {
            tree.still(&path, &version)?;
            tree.write(&path, Mode::Truncate, &mut Handle(src), now)
        })
    }

    fn rename_version(old: String, new: String, version: String) -> Result<(), wit_types::Failure> {
        with(|tree| {
            tree.still(&new, &version)?;
            tree.rename(&old, &new, true)
        })
    }

    fn remove_version(path: String, version: String) -> Result<(), wit_types::Failure> {
        with(|tree| {
            tree.still(&path, &version)?;
            tree.remove_file(&path)
        })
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
        modified: Some(entry.modified),
        attributes: entry.attributes,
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
        params: failure.params,
    }
}

/// A failure of the host's streams. Its code is the host's, which a plugin cannot answer with,
/// so only the class goes on.
fn from_wit(failure: wit_types::Failure) -> Failure {
    Failure::of(match failure.kind {
        wit_types::FailureKind::Cancelled => FailureKind::Cancelled,
        _ => FailureKind::Io,
    })
}

export!(Component);
