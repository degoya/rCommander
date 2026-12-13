//! What a packer's running `extract` or `pack` asks the host for (RC-120-40): the sink of one
//! entry (`entry-sinks`) and the contents of one file to pack (`pack-sources`).
//!
//! The plugin never names a target or a file: it asks by the index it was handed, and the
//! caller's [`EntrySinks`] or [`PackSources`] opens what that index stands for. The host keeps
//! the count: an entry is asked for at most once and only when the call wanted it, its sink
//! takes no byte beyond the size its listing stated and is finished only at exactly that size,
//! and an entry still open when the call ends - an answer, a failure or a trap - is discarded,
//! so nothing half-written is ever put in place.

use std::{collections::BTreeMap, io, sync::Arc, time::Instant};

use async_trait::async_trait;
use rc_plugin_api::packer::MAX_OPEN_PACK_SOURCES;
use rc_plugin_types::{Failure, FailureKind};

use crate::{
    bindings::rcommander::plugin::types,
    failure::{self, codes},
    host_impls::to_wit_failure,
    runtime::PluginStoreState,
    streams::{SinkWriter, SourceReader},
};

/// Where the entries of one `extract` go. Implemented by the caller: a pipe into a reading
/// stream, a file of a job, a counter that discards (a test).
#[async_trait]
pub trait EntrySinks: Send {
    /// The target of entry `index`, which its listing states as `size` bytes.
    async fn open(&mut self, index: u64, size: u64) -> io::Result<Box<dyn SinkWriter>>;
    /// The entry went out whole - exactly its listed size, synced, its writer dropped: put it in
    /// place.
    async fn finish(&mut self, index: u64) -> io::Result<()>;
    /// The entry failed or the call ended over it, its writer dropped: nothing of it stays.
    async fn discard(&mut self, index: u64);
}

/// The files of one `pack`, opened one at a time as the plugin reaches them.
#[async_trait]
pub trait PackSources: Send {
    /// The contents of `entries[index]`.
    async fn open(&mut self, index: u32) -> io::Result<Arc<dyn SourceReader>>;
}

/// The running bulk call of a packer's store.
pub(crate) enum PackerCall {
    Extract(ExtractCall),
    Pack(PackCall),
}

/// How far one asked-for entry got.
enum Progress {
    /// Not asked for by the plugin yet.
    Pending,
    /// Its sink is open.
    Open,
    /// In place.
    Done,
    Failed(Failure),
}

struct Asked {
    /// The size its listing stated: the sink's limit and the length it must end at.
    size: u64,
    progress: Progress,
}

/// One `extract`: the entries wanted, each with its listed size.
pub(crate) struct ExtractCall {
    sinks: Box<dyn EntrySinks>,
    entries: BTreeMap<u64, Asked>,
    /// The open sinks, by handle.
    open: BTreeMap<u32, u64>,
}

impl ExtractCall {
    /// `wanted`: each index with the size its listing stated.
    pub(crate) fn new(sinks: Box<dyn EntrySinks>, wanted: &[(u64, u64)]) -> Self {
        Self {
            sinks,
            entries: wanted
                .iter()
                .map(|(index, size)| {
                    (
                        *index,
                        Asked {
                            size: *size,
                            progress: Progress::Pending,
                        },
                    )
                })
                .collect(),
            open: BTreeMap::new(),
        }
    }
}

/// One `pack`: how many entries it packs and which of their sources are open.
pub(crate) struct PackCall {
    sources: Box<dyn PackSources>,
    count: u32,
    /// The open sources: handle to index.
    open: BTreeMap<u32, u32>,
}

impl PackCall {
    pub(crate) fn new(sources: Box<dyn PackSources>, count: u32) -> Self {
        Self {
            sources,
            count,
            open: BTreeMap::new(),
        }
    }
}

fn refused(kind: FailureKind, code: &str) -> types::Failure {
    to_wit_failure(failure::coded(kind, code))
}

impl PluginStoreState {
    /// `entry-sinks.open`: the sink of entry `index` of the running `extract`.
    pub(crate) async fn open_entry(&mut self, index: u64) -> Result<u32, types::Failure> {
        let started = Instant::now();
        let Some(PackerCall::Extract(call)) = &mut self.packer else {
            return Err(refused(
                FailureKind::NotSupported,
                codes::PLUGIN_ENTRY_NOT_ASKED,
            ));
        };
        let Some(asked) = call.entries.get_mut(&index) else {
            return Err(refused(
                FailureKind::NotFound,
                codes::PLUGIN_ENTRY_NOT_ASKED,
            ));
        };
        if !matches!(asked.progress, Progress::Pending) {
            // Asked for a second time: whatever the first sink holds is not trusted any more.
            let twice = failure::coded(FailureKind::BadData, codes::PLUGIN_ENTRY_TWICE);
            if matches!(asked.progress, Progress::Open) {
                let handle = call
                    .open
                    .iter()
                    .find_map(|(handle, at)| (*at == index).then_some(*handle));
                if let Some(handle) = handle {
                    call.open.remove(&handle);
                    drop(self.streams.take_sink(handle));
                }
                call.sinks.discard(index).await;
            }
            asked.progress = Progress::Failed(twice.clone());
            return Err(to_wit_failure(twice));
        }
        let opened = call.sinks.open(index, asked.size).await;
        let answer = match opened {
            Ok(writer) => {
                let handle = self.streams.add_sink(writer, asked.size);
                asked.progress = Progress::Open;
                call.open.insert(handle, index);
                Ok(handle)
            }
            Err(error) => {
                tracing::debug!(%error, "an entry's target could not be opened");
                let failed = failure::coded(FailureKind::Io, codes::PLUGIN_SINK_FAILED);
                asked.progress = Progress::Failed(failed.clone());
                Err(to_wit_failure(failed))
            }
        };
        // The target is the caller's to open, not the plugin thinking.
        self.credit_host_time(started.elapsed());
        answer
    }

    /// `entry-sinks.finish`: the entry behind `out` is complete. Its length is checked against
    /// the listing; only then is it put in place.
    pub(crate) async fn finish_entry(&mut self, out: u32) -> Result<(), types::Failure> {
        let started = Instant::now();
        let Some(PackerCall::Extract(call)) = &mut self.packer else {
            return Err(refused(FailureKind::NotFound, codes::PLUGIN_UNKNOWN_HANDLE));
        };
        let Some(index) = call.open.remove(&out) else {
            return Err(refused(FailureKind::NotFound, codes::PLUGIN_UNKNOWN_HANDLE));
        };
        let size = call.entries.get(&index).map_or(0, |asked| asked.size);
        // The writer is dropped with the slot, before the caller is told either way.
        let written = match self.streams.take_sink(out) {
            None => Err(failure::host_failed("an entry's sink is gone")),
            Some(mut slot) => {
                if let Some(code) = slot.refused {
                    Err(failure::coded(FailureKind::Io, code))
                } else if slot.committed != size {
                    Err(failure::coded(
                        FailureKind::BadData,
                        codes::PLUGIN_ENTRY_LENGTH,
                    ))
                } else {
                    slot.sync().await
                }
            }
        };
        let outcome = match written {
            Ok(()) => call.sinks.finish(index).await.map_err(|error| {
                tracing::debug!(%error, "an entry could not be put in place");
                failure::coded(FailureKind::Io, codes::PLUGIN_SINK_FAILED)
            }),
            Err(failed) => {
                call.sinks.discard(index).await;
                Err(failed)
            }
        };
        if let Some(asked) = call.entries.get_mut(&index) {
            asked.progress = match &outcome {
                Ok(()) => Progress::Done,
                Err(failed) => Progress::Failed(failed.clone()),
            };
        }
        self.credit_host_time(started.elapsed());
        outcome.map_err(to_wit_failure)
    }

    /// Ends the running `extract`, however it ended: an entry whose sink is still open is
    /// discarded. Answers every wanted entry that is not in place, with why.
    pub(crate) async fn end_extract(&mut self) -> Vec<(u64, Failure)> {
        let Some(PackerCall::Extract(mut call)) = self.packer.take() else {
            return Vec::new();
        };
        for (handle, index) in std::mem::take(&mut call.open) {
            drop(self.streams.take_sink(handle));
            call.sinks.discard(index).await;
            if let Some(asked) = call.entries.get_mut(&index) {
                asked.progress = Progress::Failed(failure::coded(
                    FailureKind::BadData,
                    codes::PLUGIN_ENTRY_UNFINISHED,
                ));
            }
        }
        call.entries
            .into_iter()
            .filter_map(|(index, asked)| match asked.progress {
                Progress::Done => None,
                Progress::Failed(failed) => Some((index, failed)),
                Progress::Pending | Progress::Open => Some((
                    index,
                    failure::coded(FailureKind::BadData, codes::PLUGIN_ENTRY_UNFINISHED),
                )),
            })
            .collect()
    }

    /// `pack-sources.open`: the contents of `entries[index]` of the running `pack`.
    pub(crate) async fn open_pack_source(&mut self, index: u32) -> Result<u32, types::Failure> {
        let started = Instant::now();
        let Some(PackerCall::Pack(call)) = &mut self.packer else {
            return Err(refused(
                FailureKind::NotSupported,
                codes::PLUGIN_ENTRY_NOT_ASKED,
            ));
        };
        if index >= call.count {
            return Err(refused(
                FailureKind::NotFound,
                codes::PLUGIN_ENTRY_NOT_ASKED,
            ));
        }
        if call.open.len() >= MAX_OPEN_PACK_SOURCES {
            return Err(refused(FailureKind::Other, codes::PLUGIN_REQUEST_TOO_LARGE));
        }
        let opened = call.sources.open(index).await;
        let answer = match opened {
            Ok(source) => {
                let handle = self.streams.add_source(source);
                call.open.insert(handle, index);
                Ok(handle)
            }
            Err(error) => {
                tracing::debug!(%error, "a file to pack could not be opened");
                Err(refused(FailureKind::Io, codes::PLUGIN_SOURCE_FAILED))
            }
        };
        self.credit_host_time(started.elapsed());
        answer
    }

    /// `pack-sources.close`: done with a source `open` handed out. Any other handle - the base
    /// archive's among them - stays.
    pub(crate) fn close_pack_source(&mut self, src: u32) {
        if let Some(PackerCall::Pack(call)) = &mut self.packer
            && call.open.remove(&src).is_some()
        {
            self.streams.remove_source(src);
        }
    }
}
