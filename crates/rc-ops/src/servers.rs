//! The servers a transfer began with (RC-130-23). A connection keeps its id when its address
//! changes, so a job that has its backend opened again - after a lost connection, or after a
//! restart - may be handed another server's. It goes on only where it began.
//!
//! The caller names the server a backend reaches when it registers it ([`Backend::on_server`]);
//! the queue only compares the names. A backend without one is not compared. An archive on a server
//! is opened again with it (RC-130-79) and named after it.

use std::{io, sync::Arc};

use rc_vfs::{BackendId, Vfs, VfsError, VfsPath};
use serde::{Deserialize, Serialize};

use crate::{
    Failure, OpsError, Reconnect,
    queue::Backend,
    runner::{Runner, Stop},
    staging::is_remote,
};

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

/// A server's backend after it was opened again.
pub(crate) enum Opened {
    Again(Arc<dyn Vfs>),
    /// Not now; it may come back.
    Later,
    /// The way there refused (`refuses`).
    Refused,
}

/// What opening a job's servers again came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Again {
    /// The next attempt shows whether they are back.
    Tried,
    /// One of them refused: another try changes nothing.
    Refused,
}

/// The backend `id` as `hook` opens it again, for a job that began on the server `began`;
/// [`Opened::Later`] when it cannot be had, or is gone again already: the next attempt fails and
/// counts.
///
/// # Errors
///
/// It reaches another server now: the job ends (`server_moved`).
pub(crate) async fn reopened(
    hook: &dyn Reconnect,
    id: &BackendId,
    began: Option<&str>,
) -> Result<Opened, Stop> {
    let vfs = match hook.reconnect(id).await {
        Ok(vfs) => vfs,
        Err(error) if refuses(&error) => return Ok(Opened::Refused),
        Err(_) => return Ok(Opened::Later),
    };
    if began.is_none() {
        return Ok(Opened::Again(vfs));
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
    Ok(now.map_or(Opened::Later, |_| Opened::Again(vfs)))
}

/// Whether the way to a server refused, so that another try changes nothing.
fn refuses(error: &OpsError) -> bool {
    matches!(error, OpsError::Vfs(VfsError::Io { source, .. })
        if source.kind() == io::ErrorKind::PermissionDenied)
}

/// Whether what is read from `id` comes from a server, an archive on one included.
fn reads_a_server(id: &BackendId) -> bool {
    match id {
        BackendId::Archive { outer, .. } => reads_a_server(&outer.backend),
        other => is_remote(other),
    }
}

impl Runner {
    /// The job's server backends as the [`Reconnect`] hook has them now; one that cannot be had
    /// stays, and the next attempt fails and counts. One on another server ends the job.
    pub(crate) async fn reconnect(&mut self) -> Result<Again, Stop> {
        let Some(hook) = self.reconnect.clone() else {
            return Ok(Again::Tried);
        };
        let began = self.servers.clone();
        let src_id = self.src_id.clone();
        let mut again = Again::Tried;
        let mut opened = None;
        if reads_a_server(&src_id) {
            match reopened(hook.as_ref(), &src_id, began.source.as_deref()).await? {
                Opened::Again(vfs) => {
                    self.src = self.way.source(Arc::clone(&vfs));
                    opened = Some(vfs);
                }
                Opened::Refused => again = Again::Refused,
                Opened::Later => {}
            }
        }
        match self.dst_id.clone() {
            Some(dst_id) if dst_id == src_id => {
                if let Some(vfs) = opened {
                    self.dst = self.way.target(vfs);
                }
            }
            Some(dst_id) if is_remote(&dst_id) => {
                match reopened(hook.as_ref(), &dst_id, began.target.as_deref()).await? {
                    Opened::Again(vfs) => self.dst = self.way.target(vfs),
                    Opened::Refused => again = Again::Refused,
                    Opened::Later => {}
                }
            }
            _ => {}
        }
        Ok(again)
    }
}

#[cfg(test)]
#[path = "servers_tests.rs"]
mod tests;
