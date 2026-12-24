//! A drive, share or server that does not answer (RC-080-04, RC-130-39): every call on this
//! machine's drives ends within its time limit (`rc_vfs::TimeoutFs`), a server's within the limits
//! of its protocol, and Escape ends either sooner. The window's commands run one after the other,
//! so `panel.cancel_io` is the one the window sends past them: it only flips a switch, and the
//! waiting command ends with `cancelled`.
//!
//! On a server that holds for what a panel or a shell waits for: the connection, the login, the
//! folder's first entries ([`Engine::server_wait`], [`Engine::panel_wait`]). A call of MCP is not
//! the person's to stop: it does not count as waiting here.

use std::{pin::Pin, sync::Arc, time::Duration};

use rc_vfs::{BackendId, Vfs, VfsPath};

use crate::{Engine, EngineError, Outcome, PanelId, read_guard::from_mcp};

/// How long a call waits before the window lets Escape stop it: a quick listing is never caught.
pub(crate) const IO_STALL: Duration = Duration::from_millis(500);

/// Whether `error` says that a wait was stopped: no reason to try the next folder.
pub(crate) fn is_cancelled(error: &EngineError) -> bool {
    error.code() == "cancelled"
}

/// Whether a call on `backend` may wait for a server: SFTP, FTP, a plugin's tree, an archive on
/// one of them. This machine's drives have their own watch (`rc_vfs::TimeoutFs`).
fn asks_a_server(backend: &BackendId) -> bool {
    match backend {
        BackendId::Archive { outer, .. } => asks_a_server(&outer.backend),
        other => other.is_server() || other.is_plugin(),
    }
}

impl Engine {
    /// `call`, which waits for a server, stopped by `panel.cancel_io`.
    ///
    /// # Errors
    ///
    /// The call's own; `cancelled` when it was stopped.
    pub(crate) async fn server_wait<T>(
        &self,
        call: impl Future<Output = Result<T, EngineError>> + Send,
    ) -> Result<T, EngineError> {
        // On the heap and without its type, as the futures around it nest deep (`dispatch.rs`).
        let call: Pin<Box<dyn Future<Output = Result<T, EngineError>> + Send + '_>> =
            Box::pin(call);
        if from_mcp() {
            return call.await;
        }
        let answer = self.inner.io_cancel.stoppable(call).await;
        answer.unwrap_or(Err(EngineError::Cancelled))
    }

    /// `call` on `path`: [`Engine::server_wait`] where it asks a server, as it is elsewhere.
    ///
    /// # Errors
    ///
    /// As [`Engine::server_wait`].
    pub(crate) async fn panel_wait<T>(
        &self,
        path: &VfsPath,
        call: impl Future<Output = Result<T, EngineError>> + Send,
    ) -> Result<T, EngineError> {
        let call: Pin<Box<dyn Future<Output = Result<T, EngineError>> + Send + '_>> =
            Box::pin(call);
        if asks_a_server(&path.backend) {
            self.server_wait(call).await
        } else {
            call.await
        }
    }

    /// [`Engine::open_vfs`] for a panel: Escape stops the connection and the login.
    ///
    /// # Errors
    ///
    /// As [`Engine::open_vfs`] and [`Engine::server_wait`].
    pub(crate) async fn open_waiting(&self, path: &VfsPath) -> Result<Arc<dyn Vfs>, EngineError> {
        self.panel_wait(path, self.open_vfs(path, self.announces_locked_vault()))
            .await
    }

    /// `panel.cancel_io`: the calls on this machine's drives and the waits for a server end with
    /// `cancelled`; the panel stays where it was. The queue's copies are not touched.
    pub(crate) fn cancel_io(&self, panel: Option<PanelId>) -> Outcome {
        let stopped = self.inner.io_cancel.cancel();
        tracing::debug!(stopped, "waiting calls cancelled");
        Outcome::Panel(self.snapshot(panel))
    }

    /// Whether a call on a drive or a wait for a server has lasted half a second or longer: Escape
    /// then stops it (`panel.cancel_io`). A read-out for the window, no command.
    #[must_use]
    pub fn io_stalled(&self) -> bool {
        self.inner.io_cancel.stalled(IO_STALL)
    }
}

#[cfg(test)]
#[path = "io_cancel_tests.rs"]
mod tests;
