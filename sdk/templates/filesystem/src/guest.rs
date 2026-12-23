//! The component: `src/lib.rs` translated into the vocabulary of `wit/rcommander.wit`. Built
//! only for `wasm32`; it holds no logic of its own, so it needs no test of its own.
#![allow(
    unsafe_code,
    reason = "the canonical-ABI glue wit-bindgen generates is the only unsafe code here"
)]

wit_bindgen::generate!({
    path: "wit",
    world: "filesystem-plugin",
});

use std::cell::RefCell;

use exports::rcommander::plugin::filesystem::{self as wit, Guest};
use rcommander::plugin::{sink, source, types as wit_types};

use crate::{
    Tree,
    types::{Entry, Failure, FailureKind, Sink, Source},
};

struct Component;

thread_local! {
    /// The tree of this store: every call of a session reaches the same one.
    static TREE: RefCell<Tree> = RefCell::new(Tree::default());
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
        let create_new = match mode {
            wit::WriteMode::CreateNew => true,
            wit::WriteMode::Truncate => false,
            wit::WriteMode::Append => return Err(not_supported()),
        };
        with(|tree| tree.write(&path, create_new, &mut Handle(src)))
    }

    fn mkdir(path: String) -> Result<(), wit_types::Failure> {
        with(|tree| tree.mkdir(&path))
    }

    fn remove_file(path: String) -> Result<(), wit_types::Failure> {
        with(|tree| tree.remove_file(&path))
    }

    fn remove_dir(path: String) -> Result<(), wit_types::Failure> {
        with(|tree| tree.remove_dir(&path))
    }

    // The manifest names none of the following, so rCommander never calls them. The contract
    // wants them all the same.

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

fn entry(entry: Entry) -> wit_types::Entry {
    wit_types::Entry {
        name: entry.name,
        kind: if entry.folder {
            wit_types::EntryKind::Folder
        } else {
            wit_types::EntryKind::File
        },
        size: entry.size,
        modified: None,
        attributes: 0,
    }
}

fn to_wit(failure: Failure) -> wit_types::Failure {
    wit_types::Failure {
        kind: match failure.kind {
            FailureKind::NotFound => wit_types::FailureKind::NotFound,
            FailureKind::Exists => wit_types::FailureKind::Exists,
            FailureKind::NotSupported => wit_types::FailureKind::NotSupported,
            FailureKind::Cancelled => wit_types::FailureKind::Cancelled,
            FailureKind::Io => wit_types::FailureKind::Io,
            FailureKind::Other => wit_types::FailureKind::Other,
        },
        code: failure.code,
        params: Vec::new(),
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

fn not_supported() -> wit_types::Failure {
    to_wit(Failure::of(FailureKind::NotSupported))
}

export!(Component);
