//! The servers a transfer began with (RC-130-23). A connection keeps its id when its address
//! changes, so a job that has its backend opened again - after a lost connection, or after a
//! restart - may be handed another server's. It goes on only where it began.
//!
//! The caller names the server a backend reaches when it registers it ([`Backend::on_server`]);
//! the queue only compares the names. A backend without one is not compared.

use std::sync::Arc;

use rc_vfs::{BackendId, Vfs, VfsPath};
use serde::{Deserialize, Serialize};

use crate::{Failure, OpsError, Reconnect, queue::Backend, runner::Stop};

/// The names of the servers a job reads from and writes to; `None` for a disk, and for a server
/// nobody named.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobServers {
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub target: Option<String>,
}

impl JobServers {
    pub(crate) fn of(source: &Backend, target: &Backend) -> Self {
        Self {
            source: source.server.clone(),
            target: target.server.clone(),
        }
    }

    /// Fails when `now` names another server on either side.
    pub(crate) fn still(&self, now: &Self) -> Result<(), OpsError> {
        if moved(self.source.as_deref(), now.source.as_deref())
            || moved(self.target.as_deref(), now.target.as_deref())
        {
            return Err(OpsError::ServerMoved);
        }
        Ok(())
    }
}

/// Whether `now` is known to be another server than `began`.
pub(crate) fn moved(began: Option<&str>, now: Option<&str>) -> bool {
    matches!((began, now), (Some(began), Some(now)) if began != now)
}

/// The backend `id` as `hook` opens it again, for a job that began on the server `began`;
/// `None` when it cannot be had, or is gone again already: the next attempt fails and counts.
///
/// # Errors
///
/// It reaches another server now: the job ends (`server_moved`).
pub(crate) async fn reopened(
    hook: &dyn Reconnect,
    id: &BackendId,
    began: Option<&str>,
) -> Result<Option<Arc<dyn Vfs>>, Stop> {
    let Ok(vfs) = hook.reconnect(id).await else {
        return Ok(None);
    };
    if began.is_none() {
        return Ok(Some(vfs));
    }
    let now = hook.server(id);
    if moved(began, now.as_deref()) {
        let root = VfsPath {
            backend: id.clone(),
            path: "/".into(),
        };
        let failure = Failure::new(&root, &OpsError::ServerMoved);
        return Err(Stop::Failed(Box::new(failure)));
    }
    Ok(now.map(|_| vfs))
}

#[cfg(test)]
#[path = "servers_tests.rs"]
mod tests;
