//! The component: the logic of this crate translated into the vocabulary of the contract. Built
//! only for `wasm32`; it holds no logic of its own, so it needs no test of its own.
#![allow(
    unsafe_code,
    reason = "the canonical-ABI glue wit-bindgen generates is the only unsafe code here"
)]

wit_bindgen::generate!({
    path: "../../crates/rc-plugin-api/wit",
    world: "packer-plugin",
});

use std::cell::RefCell;

use exports::rcommander::plugin::packer::{self as wit, Guest};
use rcommander::plugin::{entry_sinks, pack_sources, sink, source, types as wit_types};

use crate::{
    read::{self, Index, Kind, Member},
    time::{rfc3339, unix_seconds},
    types::{Failure, FailureKind, Sink, Source},
    write::{self, New, Writer},
};

struct Component;

/// The most entries one `list` answers; rCommander refuses more.
const BATCH: usize = 4096;
/// `FILE_ATTRIBUTE_READONLY`.
const READ_ONLY: u32 = 1;

/// The archive `open` read: a store holds one, for the calls after `open`.
struct Archive {
    src: Handle,
    index: Index,
    /// How many of its entries `list` answered so far.
    listed: usize,
}

thread_local! {
    static ARCHIVE: RefCell<Option<Archive>> = const { RefCell::new(None) };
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

/// A sink: an entry being extracted, or the archive being written.
struct Out(wit_types::Sink);

impl Sink for Out {
    fn write_at(&mut self, offset: u64, bytes: &[u8]) -> Result<(), Failure> {
        sink::write_at(self.0, offset, bytes).map_err(from_wit)
    }
}

impl Guest for Component {
    // The format has no directory: the whole walk over the headers is here, and `entries` lets
    // rCommander refuse an archive over the person's limit before it lists.
    fn open(
        archive: wit_types::Source,
        _password: Option<String>,
    ) -> Result<wit::ArchiveInfo, wit_types::Failure> {
        let mut src = Handle(archive);
        let index = read::index(&mut src).map_err(to_wit)?;
        let info = wit::ArchiveInfo {
            entries: Some(index.members.len() as u64),
            sequential: false,
            encrypted: false,
        };
        ARCHIVE.with(|slot| {
            *slot.borrow_mut() = Some(Archive {
                src,
                index,
                listed: 0,
            });
        });
        Ok(info)
    }

    fn list() -> Result<Vec<wit::ArchiveEntry>, wit_types::Failure> {
        ARCHIVE.with(|slot| {
            let mut slot = slot.borrow_mut();
            let archive = slot.as_mut().ok_or_else(not_supported)?;
            let from = archive.listed;
            let to = archive.index.members.len().min(from + BATCH);
            archive.listed = to;
            Ok(archive.index.members[from..to].iter().map(entry).collect())
        })
    }

    // One entry failing is an element of the answer; only what ends the whole call - the person
    // moved on - is its error.
    fn extract(indices: Vec<u64>) -> Result<Vec<(u64, wit_types::Failure)>, wit_types::Failure> {
        ARCHIVE.with(|slot| {
            let mut slot = slot.borrow_mut();
            let archive = slot.as_mut().ok_or_else(not_supported)?;
            let mut failed = Vec::new();
            for index in indices {
                let member = usize::try_from(index)
                    .ok()
                    .and_then(|at| archive.index.members.get(at));
                let Some(member) = member else {
                    failed.push((index, to_wit(Failure::of(FailureKind::BadData))));
                    continue;
                };
                let out = match entry_sinks::open(index) {
                    Ok(out) => out,
                    Err(refused) => {
                        failed.push((index, refused));
                        continue;
                    }
                };
                match read::extract(&mut archive.src, member, &mut Out(out)) {
                    Ok(()) => {
                        if let Err(refused) = entry_sinks::finish(out) {
                            failed.push((index, refused));
                        }
                    }
                    Err(stopped) if stopped.kind == FailureKind::Cancelled => {
                        return Err(to_wit(stopped));
                    }
                    Err(broken) => failed.push((index, to_wit(broken))),
                }
            }
            Ok(failed)
        })
    }

    // The format does not compress: the level has nothing to say.
    fn pack(
        target: wit_types::Sink,
        base: Option<wit_types::Source>,
        entries: Vec<wit::PackEntry>,
        _options: wit::PackOptions,
    ) -> Result<(), wit_types::Failure> {
        let mut writer = match base {
            Some(base) => Writer::onto(&mut Handle(base), Out(target)).map_err(to_wit)?,
            None => Writer::new(Out(target)),
        };
        for (position, entry) in entries.iter().enumerate() {
            let folder = matches!(entry.kind, wit_types::EntryKind::Folder);
            let new = New {
                name: &entry.path,
                folder,
                size: entry.size,
                modified: entry
                    .modified
                    .as_deref()
                    .and_then(unix_seconds)
                    .unwrap_or(0),
                readonly: entry.attributes & READ_ONLY != 0,
            };
            if folder {
                writer.add(&new, None::<&mut Handle>).map_err(to_wit)?;
                continue;
            }
            let src = pack_sources::open(position as u32)?;
            let written = writer.add(&new, Some(&mut Handle(src)));
            pack_sources::close(src);
            written.map_err(to_wit)?;
        }
        writer.finish().map_err(to_wit)
    }

    fn delete(
        base: wit_types::Source,
        target: wit_types::Sink,
        indices: Vec<u64>,
    ) -> Result<(), wit_types::Failure> {
        write::delete(&mut Handle(base), Out(target), &indices).map_err(to_wit)
    }
}

fn entry(member: &Member) -> wit::ArchiveEntry {
    let (folder, name) = member.folder_and_name();
    wit::ArchiveEntry {
        folder: folder.to_owned(),
        entry: wit_types::Entry {
            name: name.to_owned(),
            kind: match member.kind {
                Kind::Folder => wit_types::EntryKind::Folder,
                Kind::Link => wit_types::EntryKind::Link,
                Kind::File | Kind::Special => wit_types::EntryKind::File,
            },
            size: matches!(member.kind, Kind::File | Kind::Link).then_some(member.data.1),
            modified: Some(rfc3339(u64::from(member.modified))),
            attributes: if member.readonly { READ_ONLY } else { 0 },
        },
        packed: matches!(member.kind, Kind::File | Kind::Link).then_some(member.data.1),
        encrypted: false,
    }
}

fn to_wit(failure: Failure) -> wit_types::Failure {
    wit_types::Failure {
        kind: match failure.kind {
            FailureKind::NotSupported => wit_types::FailureKind::NotSupported,
            FailureKind::BadData => wit_types::FailureKind::BadData,
            FailureKind::Cancelled => wit_types::FailureKind::Cancelled,
            FailureKind::Io => wit_types::FailureKind::Io,
        },
        code: failure.code.map(str::to_owned),
        params: Vec::new(),
    }
}

/// A failure of the host's streams. Its code is the host's, which a plugin cannot answer with,
/// so only the class goes on.
fn from_wit(failure: wit_types::Failure) -> Failure {
    Failure::of(match failure.kind {
        wit_types::FailureKind::Cancelled => FailureKind::Cancelled,
        wit_types::FailureKind::BadData => FailureKind::BadData,
        _ => FailureKind::Io,
    })
}

fn not_supported() -> wit_types::Failure {
    to_wit(Failure::of(FailureKind::NotSupported))
}

export!(Component);
