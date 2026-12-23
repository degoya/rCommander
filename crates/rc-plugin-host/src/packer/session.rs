//! One opened archive (RC-120-40): a store that lives as long as the archive is read, its limits
//! applied per call as a viewer's document has them (`viewer/session.rs`), `list` in batches and
//! `extract` of the entries asked for.
//!
//! The session keeps what the listing stated per index - whether it is a file and how large - so
//! `extract` hands every entry a sink held to exactly that size, and an index that was never
//! listed, or is no file, is refused before the plugin runs.

use std::{
    collections::BTreeMap,
    future::Future,
    sync::{Arc, atomic::AtomicBool},
};

use rc_plugin_api::packer::{ArchiveEntry, ArchiveInfo};
use rc_plugin_types::{Failure, FailureKind};
use wasmtime::Store;

use super::{
    Shared,
    call::{EntrySinks, ExtractCall, PackerCall},
    guest::PackerGuest,
    validate,
};
use crate::{
    CallSlot, Invocation,
    bindings::rcommander::plugin::types,
    failure::{self, codes},
    runtime::PluginStoreState,
    viewer::{Ended, bounded, from_wit_failure, settle},
};

/// An archive a packer plugin opened.
///
/// Every method is one call into the plugin; a call that traps, runs out or is cancelled closes
/// the session (`plugin_session_closed` afterwards), and the archive is opened again.
pub struct PackerSession {
    pub(super) shared: Arc<Shared>,
    pub(super) store: Store<PluginStoreState>,
    pub(super) guest: PackerGuest,
    pub(super) info: ArchiveInfo,
    /// The most entries the archive may list: `ArchiveLimits::max_entries`.
    pub(super) max_entries: u64,
    /// Per listed index: the size of a file that states one, `None` for everything else.
    pub(super) sizes: Vec<Option<u64>>,
    /// The listing ended: `list` answered an empty batch.
    pub(super) listed_all: bool,
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) closed: bool,
}

impl PackerSession {
    /// What `open` answered, checked.
    #[must_use]
    pub fn info(&self) -> ArchiveInfo {
        self.info
    }

    /// The flag that stops this session's running call and every later one.
    #[must_use]
    pub fn cancellation(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel)
    }

    /// Whether an earlier call stopped the instance; the archive has to be opened again.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// How many entries the listing answered so far.
    #[must_use]
    pub fn listed(&self) -> u64 {
        self.sizes.len() as u64
    }

    /// The next batch of the listing, checked; empty once the listing ended. The first entry of
    /// the batch has the index [`Self::listed`] had before the call.
    ///
    /// A batch over the cap, a listing past the entry limit or a broken entry refuses the batch
    /// and closes the session: every later index would stand for another entry.
    pub async fn list(&mut self) -> Result<Vec<ArchiveEntry>, Failure> {
        if self.listed_all {
            return Ok(Vec::new());
        }
        let (invocation, _running) = self.start("list").await?;
        let wall = self.shared.calls.wall_clock();
        let ended = bounded(wall, self.guest.call_list(&mut self.store)).await;
        let listed = self.listed();
        let result = self
            .settle(ended)
            .and_then(|batch| validate::batch(batch, listed, self.max_entries));
        match &result {
            Ok(batch) if batch.is_empty() => self.listed_all = true,
            Ok(batch) => self
                .sizes
                .extend(batch.iter().map(|listed| listed.entry.size)),
            Err(_) => self.closed = true,
        }
        self.end(invocation, result)
    }

    /// Extracts the entries at `indices`, each into the sink `sinks` opens for it, in the
    /// plugin's order. Answers the entries that are not in place, with why: the plugin's own
    /// failure, a length other than the listing's, a sink asked for twice, an entry the plugin
    /// never finished. An archive-wide failure - a trap among them - is the error; every entry
    /// then still open is discarded.
    ///
    /// The call runs against the idle deadline: it ends after the plugin's time without a byte
    /// through the archive or a sink, not after that time in all.
    pub async fn extract(
        &mut self,
        indices: &[u64],
        sinks: Box<dyn EntrySinks>,
    ) -> Result<Vec<(u64, Failure)>, Failure> {
        let mut wanted = BTreeMap::new();
        for index in indices {
            let size = usize::try_from(*index)
                .ok()
                .and_then(|at| self.sizes.get(at).copied().flatten())
                .ok_or_else(|| {
                    failure::coded(FailureKind::NotFound, codes::PLUGIN_ENTRY_NOT_ASKED)
                })?;
            wanted.insert(*index, size);
        }
        let wanted: Vec<(u64, u64)> = wanted.into_iter().collect();
        let (invocation, _running) = self.start("extract").await?;
        let idle = self.shared.calls.sandbox.timeout();
        let state = self.store.data_mut();
        state.bulk(idle);
        state.packer = Some(PackerCall::Extract(ExtractCall::new(sinks, &wanted)));
        let asked = wanted.iter().map(|(index, _)| *index).collect();
        let ended = unbounded(self.guest.call_extract(&mut self.store, asked)).await;
        // Whatever ended the call: no entry stays open.
        let unfinished = self.store.data_mut().end_extract().await;
        let result = self
            .settle(ended)
            .map(|reported| merge(unfinished, reported, &wanted));
        self.end(invocation, result)
    }

    /// The checks before a call, a place among the plugin's `limits.max_concurrent` (held until
    /// the returned slot drops), then its budget. A refusal here runs nothing and is no record.
    async fn start(&mut self, operation: &'static str) -> Result<(Invocation, CallSlot), Failure> {
        if self.closed {
            return Err(failure::coded(
                FailureKind::Other,
                codes::PLUGIN_SESSION_CLOSED,
            ));
        }
        self.shared.calls.health.check()?;
        let running = self.shared.calls.enter().await;
        self.shared
            .calls
            .sandbox
            .begin_call(&mut self.store, operation)
            .map_err(failure::host_failed)?;
        Ok((self.shared.calls.log.begin(operation), running))
    }

    fn end<T>(&mut self, invocation: Invocation, result: Result<T, Failure>) -> Result<T, Failure> {
        self.shared.calls.finish(invocation, &result);
        result
    }

    fn settle<T>(&mut self, ended: Ended<Result<T, types::Failure>>) -> Result<T, Failure> {
        let cancelled = self.store.data().cancelled();
        let mut stopped = false;
        let result = settle(ended, cancelled, &mut stopped);
        self.closed |= stopped;
        result
    }
}

/// A bulk call: no wall clock of the caller's, since it may run as long as bytes move; the idle
/// deadline and the fuel end it.
pub(crate) async fn unbounded<T>(call: impl Future<Output = wasmtime::Result<T>>) -> Ended<T> {
    match call.await {
        Ok(value) => Ended::Returned(value),
        Err(error) => Ended::Trapped(error),
    }
}

/// The entries of one `extract` that are not in place: what the host saw (`unfinished`) and
/// what the plugin reported. The plugin's own reason stands for an entry the host only knows as
/// unfinished; an index the call never wanted is ignored.
fn merge(
    unfinished: Vec<(u64, Failure)>,
    reported: Vec<(u64, types::Failure)>,
    wanted: &[(u64, u64)],
) -> Vec<(u64, Failure)> {
    let mut failed: BTreeMap<u64, Failure> = unfinished.into_iter().collect();
    for (index, reason) in reported {
        if wanted
            .binary_search_by_key(&index, |(index, _)| *index)
            .is_err()
        {
            continue;
        }
        let known = failed.get(&index).and_then(Failure::code);
        if known.is_none_or(|code| code == codes::PLUGIN_ENTRY_UNFINISHED) {
            failed.insert(index, from_wit_failure(reason));
        }
    }
    failed.into_iter().collect()
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
