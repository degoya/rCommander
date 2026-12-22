//! One panel folder of a content plugin (RC-120-42): a store that lives as long as the folder is
//! shown, its limits applied per call as an opened archive has them (`packer/session.rs`), and
//! `get` for one file at a time.

use std::sync::{Arc, atomic::AtomicBool};

use rc_plugin_api::content::{Answer, Field, MAX_FIELDS, MAX_UNITS};
use rc_plugin_types::{Failure, FailureKind};
use wasmtime::Store;

use super::{Shared, guest::ContentGuest, validate};
use crate::{
    calls::WALL_CLOCK_FACTOR,
    failure::{self, codes},
    runtime::PluginStoreState,
    streams::SourceReader,
    viewer::{bounded, infallible, settle},
};

/// The most (field, unit) pairs one `get` asks for: every one a plugin can announce.
const MAX_WANTED: usize = MAX_FIELDS * MAX_UNITS;

/// A content plugin's store for one panel folder.
///
/// A call that traps, runs out of time or fuel, is cancelled past its grace or is dropped before
/// it answered closes the session: every later call is refused with `plugin_session_closed`, and
/// the caller asks [`super::ContentPlugin::session`] for a new one.
pub struct ContentSession {
    shared: Arc<Shared>,
    store: Store<PluginStoreState>,
    guest: ContentGuest,
    closed: bool,
}

impl ContentSession {
    pub(super) fn new(
        shared: Arc<Shared>,
        store: Store<PluginStoreState>,
        guest: ContentGuest,
    ) -> Self {
        Self {
            shared,
            store,
            guest,
            closed: false,
        }
    }

    /// Whether an earlier call stopped the instance; the folder needs a new session.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// The values of `source` for the `wanted` (field, unit) pairs - indices into `fields` (what
    /// [`super::ContentPlugin::fields`] answered) and into the field's units, 0 for a field
    /// without units - one checked answer per pair, in their order.
    ///
    /// With `slow_allowed` false the plugin answers [`Answer::Delayed`] for what takes long, and
    /// the call has at most 2 s; with it true the manifest's `timeout_milliseconds`. `stop`
    /// raised asks the plugin to stop (`should-stop`) and ends the call [`crate::CANCEL_GRACE`]
    /// later.
    ///
    /// A value that breaks a rule is [`Answer::Failed`] with the kind `bad-data`, the others
    /// stand; a list of another length than `wanted` is refused as a whole.
    ///
    /// Only a call that failed is filed in the execution log: a folder asks once per file, and
    /// its successes would push every other plugin's records out of the bounded table.
    pub async fn get(
        &mut self,
        source: Arc<dyn SourceReader>,
        fields: &[Field],
        wanted: &[(u32, u32)],
        slow_allowed: bool,
        stop: Arc<AtomicBool>,
    ) -> Result<Vec<Answer>, Failure> {
        if self.closed {
            return Err(failure::coded(
                FailureKind::Other,
                codes::PLUGIN_SESSION_CLOSED,
            ));
        }
        let asked = asked_fields(fields, wanted)?;
        if asked.is_empty() {
            return Ok(Vec::new());
        }
        let shared = Arc::clone(&self.shared);
        shared.calls.health.check()?;
        let _running = shared.calls.enter().await;
        let timeout = shared.get_timeout(slow_allowed);
        shared
            .calls
            .sandbox
            .begin_call_within(&mut self.store, "get", timeout)
            .map_err(failure::host_failed)?;
        let invocation = shared.calls.log.begin("get");
        let state = self.store.data_mut();
        state.cancelled_by(stop);
        let src = state.streams.add_source(source);
        // Until the call answered: a caller that drops it leaves the instance half-way through a
        // call, and it cannot be entered again.
        self.closed = true;
        let ended = bounded(
            timeout * WALL_CLOCK_FACTOR,
            self.guest
                .call_get(&mut self.store, src, wanted.to_vec(), slow_allowed),
        )
        .await;
        let cancelled = self.store.data().cancelled();
        let mut stopped = false;
        let raw = settle(infallible(ended), cancelled, &mut stopped);
        self.closed = stopped;
        // The handle was this call's: the next file's `get` cannot read this one.
        self.store.data_mut().streams.remove_source(src);
        let result = raw.and_then(|raw| validate::answers(raw, &asked, slow_allowed));
        if result.is_err() {
            shared.calls.finish(invocation, &result);
        }
        result
    }
}

/// The field of every wanted pair; refused before the plugin runs when a pair names a field or a
/// unit `fields` does not have.
fn asked_fields<'a>(fields: &'a [Field], wanted: &[(u32, u32)]) -> Result<Vec<&'a Field>, Failure> {
    if wanted.len() > MAX_WANTED {
        return Err(failure::coded(
            FailureKind::Other,
            codes::PLUGIN_REQUEST_TOO_LARGE,
        ));
    }
    wanted
        .iter()
        .map(|(field, unit)| {
            usize::try_from(*field)
                .ok()
                .and_then(|index| fields.get(index))
                .filter(|field| {
                    usize::try_from(*unit).is_ok_and(|unit| unit < field.units.len().max(1))
                })
                .ok_or_else(|| {
                    failure::coded(FailureKind::NotFound, codes::PLUGIN_OUTPUT_NOT_OFFERED)
                })
        })
        .collect()
}
