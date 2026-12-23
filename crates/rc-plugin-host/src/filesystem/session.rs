//! One store over a plugin's tree (RC-120-41): the calls of `interface filesystem`, one after
//! another, each under its own budget.
//!
//! `list`, `stat` and the small changes have the plugin's time for a call (15 s for the kind);
//! `read` and `write` run against the idle deadline: they end after that time without a byte
//! through their sink or source, not after that time in all.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use async_trait::async_trait;
use rc_plugin_api::{
    filesystem::{Entry, FilesystemFeature, Listing, WriteMode, is_version_changed},
    packer::ATTRIBUTE_MASK,
};
use rc_plugin_types::{Failure, FailureKind};
use wasmtime::Store;

use super::{
    Asker, Questions,
    guest::TreeGuest,
    questions::ASK_TIME_BUDGET,
    tree::Tree,
    validate::{self, MAX_SIZE},
};
use crate::{
    CallSlot, Invocation,
    bindings::{
        filesystem_world::exports::rcommander::plugin::filesystem as wit, rcommander::plugin::types,
    },
    failure::{self, codes},
    packer::unbounded,
    runtime::PluginStoreState,
    streams::{SinkSlot, SinkWriter, SourceReader},
    viewer::{Ended, bounded, settle},
};

/// A store over a plugin's tree.
///
/// Every method is one call into the plugin, and `asker` answers what the plugin asks during it:
/// [`super::NobodyAsks`] for MCP, a background check and a job without a window. Paths are absolute
/// in the plugin's tree, `/`-separated, and handed on as they are: the caller has checked them.
///
/// - A feature the manifest does not name is refused before the plugin is called
///   (`plugin_feature_missing`, `not-supported`). Whether a path is a folder is the caller's to
///   know: `rename` of one needs `RenameFolders`, which is not checked here.
/// - A call that traps, runs out, is cancelled by force or whose future is dropped closes the
///   session: `plugin_session_closed` afterwards, and what the store held in memory is gone. Drop
///   a closed session; it may still hold the last call's sink.
/// - The caller's flag stops the running call: the plugin sees `should-stop`, and after
///   [`crate::CANCEL_GRACE`] the call is ended by force; the time its requests still take, up to ten
///   seconds, comes on top. A call that stops by itself leaves the
///   session open. While the flag is up every further call is refused without running
///   (`plugin_cancelled`); lower it to go on.
pub struct FilesystemSession {
    tree: Arc<Tree>,
    store: Store<PluginStoreState>,
    guest: TreeGuest,
    cancel: Arc<AtomicBool>,
    closed: bool,
}

/// One small call: started, waited for, settled, its answer checked and, when it failed, filed. The
/// wall clock leaves room for the person's time; the plugin's own is the epoch deadline's.
macro_rules! small_call {
    ($session:ident, $asker:ident, $operation:literal,
     $call:ident($($argument:expr),*) $(, $check:expr)?) => {{
        let (invocation, _running) = $session.start($operation, $asker).await?;
        let wall = $session.tree.calls.wall_clock() + ASK_TIME_BUDGET;
        let ended = bounded(
            wall,
            $session.guest.$call(&mut $session.store, $($argument),*),
        )
        .await;
        let result = $session.settle(ended)$(.and_then($check))?;
        $session.end(invocation, result)
    }};
}

mod versions;

/// Which `read` a sink is opened for.
struct Reading {
    path: String,
    /// The one version to read (`read-version`), which always has a length.
    version: Option<String>,
    offset: u64,
    length: Option<u64>,
}

impl FilesystemSession {
    pub(super) fn new(
        tree: Arc<Tree>,
        store: Store<PluginStoreState>,
        guest: TreeGuest,
        cancel: Arc<AtomicBool>,
    ) -> Self {
        Self {
            tree,
            store,
            guest,
            cancel,
            closed: false,
        }
    }

    /// The flag that stops this session's running call.
    #[must_use]
    pub fn cancellation(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel)
    }

    /// Whether an earlier call stopped the instance; the tree has to be opened again.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// One batch of the folder `path`; `cursor` is the batch before's `next`.
    ///
    /// Checked: at most 4096 entries (`plugin_listing_too_large`), a cursor of at most 1 KiB that
    /// is not the one handed in, names of at most 1 KiB; sizes over 2^63 and times outside
    /// 1601-9999 are unknown, attribute bits beyond the contract's cleared. Not checked: what a
    /// name means, names listed twice, and how many batches follow - a plugin may answer empty
    /// batches with ever new cursors, so the caller counts batches as well as entries.
    pub async fn list(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        cursor: Option<&str>,
    ) -> Result<Listing, Failure> {
        small_call!(
            self,
            asker,
            "list",
            call_list(path.to_owned(), cursor.map(str::to_owned)),
            |raw| validate::listing(raw, cursor)
        )
    }

    /// The entry at `path`, held to the rules of [`Self::list`]; its name may be any.
    pub async fn stat(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Result<Entry, Failure> {
        small_call!(
            self,
            asker,
            "stat",
            call_stat(path.to_owned()),
            validate::entry
        )
    }

    /// `length` bytes of `path` from `offset` into `out`; answers how many arrived, which is fewer
    /// when the file ends before. Without a `length` the file is `stat`ed first and read to the
    /// size that answers.
    ///
    /// A plugin that writes past `length` or that size, more than 1 MiB at once or anywhere but
    /// where its last write ended fails the read, whatever it answers itself. What reached `out`
    /// before stays there. While `out` takes no byte the plugin waits with it, so a caller that
    /// gives up on `out` fails its write or drops this future.
    pub async fn read(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        offset: u64,
        length: Option<u64>,
        out: Box<dyn SinkWriter>,
    ) -> Result<u64, Failure> {
        let limit = match length {
            Some(length) => length,
            None => self
                .stat(asker, path)
                .await?
                .size
                .map_or(MAX_SIZE, |size| size.saturating_sub(offset)),
        };
        let reading = Reading {
            path: path.to_owned(),
            version: None,
            offset,
            length,
        };
        self.read_into(asker, "read", reading, limit, out).await
    }

    /// The call of [`Self::read`] and [`Self::read_version`]: at most `limit` bytes into `out`.
    async fn read_into(
        &mut self,
        asker: &Arc<dyn Asker>,
        operation: &'static str,
        reading: Reading,
        limit: u64,
        out: Box<dyn SinkWriter>,
    ) -> Result<u64, Failure> {
        let (invocation, _running) = self.start(operation, asker).await?;
        let idle = self.tree.calls.sandbox.timeout();
        let out_of_order = Arc::new(AtomicBool::new(false));
        let writer = InOrder {
            out,
            at: 0,
            broken: Arc::clone(&out_of_order),
        };
        let state = self.store.data_mut();
        state.bulk(idle);
        let sink = state.streams.add_sink(Box::new(writer), limit);
        let Reading {
            path,
            version,
            offset,
            length,
        } = reading;
        let (guest, store) = (&self.guest, &mut self.store);
        let ended = unbounded(async move {
            match (&guest.versions, version) {
                (Some(versions), Some(version)) => {
                    let length = length.unwrap_or(limit);
                    versions
                        .call_read(store, path, version, offset, length, sink)
                        .await
                }
                _ => guest.call_read(store, path, offset, length, sink).await,
            }
        })
        .await;
        let slot = self.store.data_mut().streams.take_sink(sink);
        let result = match self.settle(ended) {
            Ok(()) if out_of_order.load(Ordering::Relaxed) => {
                Err(failure::bad_output("read_order"))
            }
            Ok(()) => close_sink(slot).await,
            Err(failed) => Err(failed),
        };
        self.end(invocation, result)
    }

    /// Writes `src` to `path`. In the mode `Append` byte 0 of `src` is the first one after the
    /// file's current end. Needs the feature `Write`, for `Append` that one. A failed or cancelled
    /// call may leave a part of the file.
    pub async fn write(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        mode: WriteMode,
        src: Arc<dyn SourceReader>,
    ) -> Result<(), Failure> {
        let (needed, mode) = match mode {
            WriteMode::CreateNew => (FilesystemFeature::Write, wit::WriteMode::CreateNew),
            WriteMode::Truncate => (FilesystemFeature::Write, wit::WriteMode::Truncate),
            WriteMode::Append => (FilesystemFeature::Append, wit::WriteMode::Append),
        };
        self.needs(needed)?;
        let (invocation, _running) = self.start("write", asker).await?;
        let idle = self.tree.calls.sandbox.timeout();
        let state = self.store.data_mut();
        state.bulk(idle);
        let handle = state.streams.add_source(src);
        let ended =
            unbounded(
                self.guest
                    .call_write(&mut self.store, path.to_owned(), mode, handle),
            )
            .await;
        // The handle was this call's: the next one cannot read this file.
        self.store.data_mut().streams.remove_source(handle);
        let result = self.settle(ended);
        self.end(invocation, result)
    }

    /// Renames within the tree; `exists` for a taken `new` unless `replace`. Needs `Rename`.
    pub async fn rename(
        &mut self,
        asker: &Arc<dyn Asker>,
        old: &str,
        new: &str,
        replace: bool,
    ) -> Result<(), Failure> {
        self.needs(FilesystemFeature::Rename)?;
        small_call!(
            self,
            asker,
            "rename",
            call_rename(old.to_owned(), new.to_owned(), replace)
        )
    }

    /// Creates one level. Needs `Mkdir`.
    pub async fn mkdir(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Result<(), Failure> {
        self.needs(FilesystemFeature::Mkdir)?;
        small_call!(self, asker, "mkdir", call_mkdir(path.to_owned()))
    }

    /// Needs `Delete`.
    pub async fn remove_file(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Result<(), Failure> {
        self.needs(FilesystemFeature::Delete)?;
        small_call!(
            self,
            asker,
            "remove-file",
            call_remove_file(path.to_owned())
        )
    }

    /// Removes an empty folder. Needs `Delete`.
    pub async fn remove_dir(&mut self, asker: &Arc<dyn Asker>, path: &str) -> Result<(), Failure> {
        self.needs(FilesystemFeature::Delete)?;
        small_call!(self, asker, "remove-dir", call_remove_dir(path.to_owned()))
    }

    /// `modified` as the contract writes a time: RFC 3339 in UTC, `2025-11-19T10:00:00+00:00`.
    /// Needs `SetMtime`.
    pub async fn set_mtime(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        modified: &str,
    ) -> Result<(), Failure> {
        self.needs(FilesystemFeature::SetMtime)?;
        small_call!(
            self,
            asker,
            "set-mtime",
            call_set_mtime(path.to_owned(), modified.to_owned())
        )
    }

    /// The contract's bits alone are handed on. Needs `SetAttributes`.
    pub async fn set_attributes(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
        attributes: u32,
    ) -> Result<(), Failure> {
        self.needs(FilesystemFeature::SetAttributes)?;
        small_call!(
            self,
            asker,
            "set-attributes",
            call_set_attributes(path.to_owned(), attributes & ATTRIBUTE_MASK)
        )
    }

    /// The free bytes where `path` lies; `None` when the plugin does not know, or says 2^63 or
    /// more. Needs `FreeSpace`.
    pub async fn free_space(
        &mut self,
        asker: &Arc<dyn Asker>,
        path: &str,
    ) -> Result<Option<u64>, Failure> {
        self.needs(FilesystemFeature::FreeSpace)?;
        small_call!(self, asker, "free-space", call_free_space(path.to_owned())).map(validate::size)
    }

    /// Refuses what the manifest does not name; nothing ran, so it is no record.
    fn needs(&self, feature: FilesystemFeature) -> Result<(), Failure> {
        if self.tree.section.has(feature) {
            return Ok(());
        }
        Err(
            failure::coded(FailureKind::NotSupported, codes::PLUGIN_FEATURE_MISSING)
                .with_param("feature", feature.as_str()),
        )
    }

    /// The checks before a call, a place among the plugin's `limits.max_concurrent` (held until
    /// the returned slot drops), then its budget and who answers its questions. A refusal here
    /// runs nothing and is no record.
    async fn start(
        &mut self,
        operation: &'static str,
        asker: &Arc<dyn Asker>,
    ) -> Result<(Invocation, CallSlot), Failure> {
        if self.closed {
            return Err(failure::coded(
                FailureKind::Other,
                codes::PLUGIN_SESSION_CLOSED,
            ));
        }
        self.tree.calls.health.check()?;
        let running = self.tree.calls.enter().await;
        if self.cancel.load(Ordering::Relaxed) {
            return Err(failure::stopped(None, true));
        }
        self.tree
            .calls
            .sandbox
            .begin_call(&mut self.store, operation)
            .map_err(failure::host_failed)?;
        let state = self.store.data_mut();
        state.questions = Some(Questions::new(Arc::clone(asker)));
        state.handed_codes.clear();
        // Until the call answered: a caller that drops it leaves the instance half-way through a
        // call, and it cannot be entered again.
        self.closed = true;
        Ok((self.tree.calls.log.begin(operation), running))
    }

    fn settle<T>(&mut self, ended: Ended<Result<T, types::Failure>>) -> Result<T, Failure> {
        let state = self.store.data_mut();
        state.questions = None;
        let cancelled = state.cancelled();
        // What the host's network answered during this call may come back as it was: "the clock is
        // wrong" is more use to the person than its kind. Any other code of the host's is dropped.
        let handed_on = match &ended {
            Ended::Returned(Err(failure)) => failure
                .code
                .clone()
                .filter(|code| state.handed_codes.contains(code)),
            _ => None,
        };
        let ended = match (ended, &state.http) {
            // Masked before the host reads and cuts it, so a cut leaves no half of a secret.
            (Ended::Returned(Err(mut failure)), Some(grant)) => {
                failure.code = failure.code.map(|code| grant.mask(&code).into_owned());
                for (_, value) in &mut failure.params {
                    *value = grant.mask(value).into_owned();
                }
                Ended::Returned(Err(failure))
            }
            (ended, _) => ended,
        };
        let mut stopped = false;
        let result = settle(ended, cancelled, &mut stopped);
        self.closed = stopped;
        result.map_err(|mut failure| {
            if handed_on.is_some() {
                failure.code = handed_on;
            }
            failure
        })
    }

    /// Files a call that failed. What went well is not filed, and neither is `not-found`: a copy
    /// asks once per file and once per window, which would push every other plugin's records out
    /// of the bounded table. That a file is another version now is an answer like it.
    fn end<T>(&mut self, invocation: Invocation, result: Result<T, Failure>) -> Result<T, Failure> {
        if let Err(failed) = &result
            && failed.kind != FailureKind::NotFound
            && !is_version_changed(failed)
        {
            self.tree.calls.finish(invocation, &result);
        }
        result
    }
}

/// The sink of a finished `read`: refused when a write broke a rule, even if the plugin ignored
/// the error it was given. Answers the host's count of the bytes written.
async fn close_sink(slot: Option<SinkSlot>) -> Result<u64, Failure> {
    let Some(mut slot) = slot else {
        return Err(failure::host_failed("a read's sink is gone"));
    };
    if let Some(code) = slot.refused {
        return Err(failure::coded(FailureKind::Io, code));
    }
    slot.sync().await?;
    Ok(slot.committed)
}

/// The sink of a `read`, taken front to back: a gap would be counted as bytes that arrived, and
/// the same window over and over would keep the idle deadline moving for ever.
struct InOrder {
    out: Box<dyn SinkWriter>,
    at: u64,
    broken: Arc<AtomicBool>,
}

#[async_trait]
impl SinkWriter for InOrder {
    async fn write_at(&mut self, offset: u64, bytes: &[u8]) -> std::io::Result<()> {
        if offset != self.at {
            self.broken.store(true, Ordering::Relaxed);
            return Err(std::io::Error::other("a read is written front to back"));
        }
        self.out.write_at(offset, bytes).await?;
        self.at += bytes.len() as u64;
        Ok(())
    }

    async fn sync(&mut self) -> std::io::Result<()> {
        self.out.sync().await
    }
}
