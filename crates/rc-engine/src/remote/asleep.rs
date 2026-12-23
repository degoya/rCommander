//! Tabs that came back at the start and wait for the person (RC-130-14).
//!
//! The start speaks to no server and asks for no vault password, so a tab of a connection - SFTP,
//! FTP or a connection plugin's - comes back unread: its backend is put to sleep here. So is a
//! file-system plugin's tree that did not answer the start in time. While a backend sleeps,
//! [`Engine::vfs`] refuses its locations with `not_connected`, whoever asks: a tree beside the
//! panel, a refresh after a copy, an MCP call that reads. What a person or an agent opens by name -
//! the tab, a written location, the drive bar - goes through [`Engine::open_vfs`], which wakes it.

use rc_vfs::{BackendId, VfsPath};

use crate::recover::LockOrRecover as _;
use crate::{Engine, EngineError};

/// `path`, or the place of the archive file it lies in, on a backend that is no archive.
pub(crate) fn ground(path: &VfsPath) -> &VfsPath {
    let mut place = path;
    while let BackendId::Archive { outer, .. } = &place.backend {
        place = outer;
    }
    place
}

impl Engine {
    /// Nothing but opening it reaches the backend of `path` from here on.
    pub(crate) fn put_to_sleep(&self, path: &VfsPath) {
        self.inner
            .remotes
            .asleep
            .lock_or_recover("remote.asleep")
            .insert(ground(path).backend.clone());
    }

    /// The backend of `path` was opened.
    pub(super) fn wake(&self, path: &VfsPath) {
        self.inner
            .remotes
            .asleep
            .lock_or_recover("remote.asleep")
            .remove(&ground(path).backend);
    }

    /// Whether the backend of `path` came back with a tab and nobody opened it yet.
    pub(crate) fn asleep(&self, path: &VfsPath) -> bool {
        let backend = &ground(path).backend;
        let sleeps = self
            .inner
            .remotes
            .asleep
            .lock_or_recover("remote.asleep")
            .contains(backend);
        // A session another way in opened serves its panels too.
        sleeps && !self.inner.remotes.open().contains_key(backend)
    }

    /// Refuses a location of a backend that sleeps.
    ///
    /// # Errors
    ///
    /// `not_connected`.
    pub(crate) fn refuse_asleep(&self, path: &VfsPath) -> Result<(), EngineError> {
        if self.asleep(path) {
            Err(EngineError::NotConnected)
        } else {
            Ok(())
        }
    }
}
