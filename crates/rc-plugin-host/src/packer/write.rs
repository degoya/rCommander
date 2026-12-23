//! Writing through a packer (RC-120-40): `pack` a new archive - from scratch, or the entries of
//! a base archive and more - and `delete`, a base archive without some of its entries. Each is
//! one call in a fresh store, against the idle deadline.
//!
//! The target is a sink the caller opened - a temporary file beside the archive, renamed into
//! place by the job once the call succeeded and the new archive verified - held to the caller's
//! limit; the host's count of what reached it is the answer, never the plugin's word.

use std::sync::{Arc, atomic::AtomicBool};

use rc_plugin_api::packer::{
    DEFAULT_LEVEL, EntryKind, MAX_LEVEL, PackEntry, PackOptions, PackerFeature,
};
use rc_plugin_types::{Failure, FailureKind};
use wasmtime::Store;

use super::{
    PackerPlugin,
    call::{PackCall, PackSources, PackerCall},
    session::unbounded,
};
use crate::{
    bindings::{
        packer_world::exports::rcommander::plugin::packer as wit, rcommander::plugin::types,
    },
    failure::{self, codes},
    runtime::PluginStoreState,
    streams::{SinkWriter, SourceReader},
    viewer::{Ended, settle},
};

/// One `pack`.
pub struct PackRequest {
    /// Where the new archive is written.
    pub target: Box<dyn SinkWriter>,
    /// The most bytes the new archive may take.
    pub target_limit: u64,
    /// The archive whose entries are kept (adding); needs the feature `modify`. Without one the
    /// archive is new and the feature `pack` is needed.
    pub base: Option<Arc<dyn SourceReader>>,
    /// What to pack; `sources` opens the contents of each file by its position here.
    pub entries: Vec<PackEntry>,
    pub sources: Box<dyn PackSources>,
    pub options: PackOptions,
}

/// One `delete`: `base` without the entries at `indices` (its listing's order) into `target`.
pub struct DeleteRequest {
    pub base: Arc<dyn SourceReader>,
    pub target: Box<dyn SinkWriter>,
    /// The most bytes the new archive may take.
    pub target_limit: u64,
    pub indices: Vec<u64>,
}

fn missing(feature: PackerFeature) -> Failure {
    failure::coded(FailureKind::NotSupported, codes::PLUGIN_FEATURE_MISSING)
        .with_param("feature", feature.as_str())
}

fn too_large() -> Failure {
    failure::coded(FailureKind::Other, codes::PLUGIN_REQUEST_TOO_LARGE)
}

impl PackerPlugin {
    /// Writes a new archive; answers the bytes that reached the target. Refused before the
    /// plugin runs: a feature its manifest does not name (`plugin_feature_missing`), a link among
    /// the entries, a level over [`MAX_LEVEL`], a password without the feature `encrypt`. Without
    /// the feature `level` the plugin is told [`DEFAULT_LEVEL`], whatever the request says.
    pub async fn pack(
        &self,
        mut request: PackRequest,
        cancel: Arc<AtomicBool>,
    ) -> Result<u64, Failure> {
        let needed = if request.base.is_some() {
            PackerFeature::Modify
        } else {
            PackerFeature::Pack
        };
        if !self.has(needed) {
            return Err(missing(needed));
        }
        if request.options.password.is_some() && !self.has(PackerFeature::Encrypt) {
            return Err(missing(PackerFeature::Encrypt));
        }
        let count = u32::try_from(request.entries.len()).map_err(|_| too_large())?;
        if request.options.level > MAX_LEVEL
            || request
                .entries
                .iter()
                .any(|entry| entry.kind == EntryKind::Link)
        {
            return Err(too_large());
        }
        if !self.has(PackerFeature::Level) {
            request.options.level = DEFAULT_LEVEL;
        }
        self.shared
            .calls
            .recorded("pack", self.pack_in_store(request, count, cancel))
            .await
    }

    async fn pack_in_store(
        &self,
        request: PackRequest,
        count: u32,
        cancel: Arc<AtomicBool>,
    ) -> Result<u64, Failure> {
        let shared = &self.shared;
        let (mut store, guest) = shared.enter("pack", cancel).await?;
        let state = store.data_mut();
        state.bulk(shared.calls.sandbox.timeout());
        let base = request.base.map(|base| state.streams.add_source(base));
        let target = state.streams.add_sink(request.target, request.target_limit);
        state.packer = Some(PackerCall::Pack(PackCall::new(request.sources, count)));
        let entries = request.entries.into_iter().map(pack_entry).collect();
        let options = wit::PackOptions {
            level: request.options.level,
            password: request.options.password,
        };
        let ended = unbounded(guest.call_pack(&mut store, target, base, entries, options)).await;
        close_target(&mut store, target, ended).await
    }

    /// Writes `base` without some of its entries; answers the bytes that reached the target.
    /// Needs the feature `delete`.
    pub async fn delete(
        &self,
        request: DeleteRequest,
        cancel: Arc<AtomicBool>,
    ) -> Result<u64, Failure> {
        if !self.has(PackerFeature::Delete) {
            return Err(missing(PackerFeature::Delete));
        }
        self.shared
            .calls
            .recorded("delete", self.delete_in_store(request, cancel))
            .await
    }

    async fn delete_in_store(
        &self,
        request: DeleteRequest,
        cancel: Arc<AtomicBool>,
    ) -> Result<u64, Failure> {
        let shared = &self.shared;
        let (mut store, guest) = shared.enter("delete", cancel).await?;
        let state = store.data_mut();
        state.bulk(shared.calls.sandbox.timeout());
        let base = state.streams.add_source(request.base);
        let target = state.streams.add_sink(request.target, request.target_limit);
        let ended = unbounded(guest.call_delete(&mut store, base, target, request.indices)).await;
        close_target(&mut store, target, ended).await
    }
}

/// Takes the new archive's sink back once the call ended: refused when a write broke a rule
/// (even if the plugin ignored the error it was given), made durable when the call succeeded.
/// Answers the host's count of the bytes written.
async fn close_target(
    store: &mut Store<PluginStoreState>,
    target: u32,
    ended: Ended<Result<(), types::Failure>>,
) -> Result<u64, Failure> {
    let state = store.data_mut();
    state.packer = None;
    let cancelled = state.cancelled();
    let slot = state.streams.take_sink(target);
    settle(ended, cancelled, &mut false)?;
    let Some(mut slot) = slot else {
        return Err(failure::host_failed("the new archive's sink is gone"));
    };
    if let Some(code) = slot.refused {
        return Err(failure::coded(FailureKind::Io, code));
    }
    slot.sync().await?;
    Ok(slot.committed)
}

fn pack_entry(entry: PackEntry) -> wit::PackEntry {
    wit::PackEntry {
        path: entry.path,
        kind: match entry.kind {
            EntryKind::File => types::EntryKind::File,
            EntryKind::Folder => types::EntryKind::Folder,
            EntryKind::Link => types::EntryKind::Link,
        },
        size: entry.size,
        modified: entry.modified,
        attributes: entry.attributes & rc_plugin_api::packer::ATTRIBUTE_MASK,
    }
}
