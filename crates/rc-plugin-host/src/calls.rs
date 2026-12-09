//! What the calls of every plugin world share (RC-120-32): who the plugin is, the sandbox it runs
//! in, where its calls are filed and its health. A viewer, a secret source, an inventory and a
//! compare plugin each keep one [`Calls`] and run every call through [`Calls::recorded`], so a
//! suspended plugin is refused, a call waits for one of its places, its record is filed and a
//! malfunction counts towards suspension in one place. Building a store and entering the
//! component stays each world's: what goes into the store differs.

use std::{future::Future, sync::Arc, time::Duration};

use rc_plugin_types::Failure;

use crate::{
    CallSlot, ExecutionLog, Invocation, PluginHealth, PluginIdentity, runtime::SandboxEngine,
};

/// How many times its compute budget a call may take on the caller's clock. The epoch deadline
/// ends a busy plugin; this ends one parked in a host call past the time credited back to it
/// (a backend that stopped answering), so the caller never waits without bound.
pub(crate) const WALL_CLOCK_FACTOR: u32 = 3;

/// One plugin as its calls see it.
pub(crate) struct Calls {
    pub(crate) identity: PluginIdentity,
    pub(crate) sandbox: SandboxEngine,
    pub(crate) log: Arc<ExecutionLog>,
    /// Shared by every version of the plugin, so a suspension holds across them.
    pub(crate) health: Arc<PluginHealth>,
}

impl Calls {
    /// The longest the caller waits for one call.
    pub(crate) fn wall_clock(&self) -> Duration {
        self.sandbox.timeout() * WALL_CLOCK_FACTOR
    }

    /// Waits for one of the plugin's `limits.max_concurrent` places; the call runs while the slot
    /// is held (RC-080-43).
    pub(crate) async fn enter(&self) -> CallSlot {
        self.health.enter(self.sandbox.max_concurrent()).await
    }

    /// Files a finished call and counts a malfunction towards suspension.
    pub(crate) fn finish<T>(&self, invocation: Invocation, result: &Result<T, Failure>) {
        let outcome = self.log.finish(&self.identity, invocation, result);
        if outcome.counts_as_failure() && self.health.record_failure() {
            tracing::warn!(
                code = "plugin_suspended",
                plugin_id = self.identity.id.as_str(),
                plugin_version = self.identity.version.as_str(),
                "a plugin failed repeatedly and is suspended until it is resumed"
            );
        }
    }

    /// Runs one call unless the plugin is suspended, files its record and counts a malfunction
    /// towards suspension. The call's store is made and its budget begun only once a place is
    /// free (RC-080-43): `call` does nothing before it is awaited.
    pub(crate) async fn recorded<T>(
        &self,
        operation: &'static str,
        call: impl Future<Output = Result<T, Failure>>,
    ) -> Result<T, Failure> {
        self.health.check()?;
        let _running = self.enter().await;
        let invocation = self.log.begin(operation);
        let result = call.await;
        self.finish(invocation, &result);
        result
    }
}

#[cfg(test)]
#[path = "calls_tests.rs"]
mod tests;
