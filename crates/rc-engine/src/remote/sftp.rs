//! An SSH connection of the tree as an [`SftpVfs`] (RC-060-02): two channels of the
//! connection's pooled session, so SFTP shares the login with the terminal and commands.
//!
//! A location is written `sftp://<connection name>/<path>`; `sftp://<name>` alone is the
//! connection's start directory, or the home directory the server names. The backend is kept
//! and registered with the operations queue, so the file operations reach the server like any
//! other backend; one whose session is gone ([`SftpVfs::is_closed`]: a call found out, or the
//! session ended) is replaced on the next use, which opens the session again. One unused for the
//! session's idle time is dropped, so the session can close ([`kept`]). A locked vault is
//! announced only for the window, never for an MCP call (`announce`). Whether the server folds
//! case is probed when the backend opens, unless `sftp.case_sensitivity` says (RC-080-60). A
//! completed upload gets the rights `sftp.upload_rights` names (RC-080-67).

mod kept;
pub(crate) mod root;
pub(crate) mod root_agents;

use std::{path::Path, sync::Arc};

use rc_ops::Backend;
use rc_remote::{
    SftpVfs, SshError,
    sftp::{SftpCase, SftpLimits},
};
use rc_vfs::{BackendId, Vfs, VfsPath};

pub(crate) use self::kept::KeptSftp;
use self::kept::Opened;
pub(crate) use self::root::{RootAccess, root_backend};
use crate::{
    ConnectionId, ConnectionKind, Engine, EngineError, SessionError,
    remote::{fold, location, strip_scheme},
    sessions::{ChannelLease, Route, SessionChannel},
    settings::{SFTP_CASE_KEY, SFTP_UPLOAD_RIGHTS_KEY, stored_setting},
};

/// How often [`Engine::open_sftp`] opens again when the connection's session changed meanwhile.
const OPEN_TRIES: usize = 3;

/// The scheme of an SFTP location.
pub const SFTP_SCHEME: &str = "sftp://";

/// `sftp://<name>/<path>`, how an SFTP location is shown and written.
#[must_use]
pub fn sftp_location(name: &str, path: &Path) -> String {
    location(SFTP_SCHEME, name, path)
}

/// `target` without its `sftp://`, ignoring ASCII case; `None` when it is no SFTP location.
pub(crate) fn strip_sftp_scheme(target: &str) -> Option<&str> {
    strip_scheme(target, SFTP_SCHEME)
}

/// The rights of the setting `sftp.upload_rights`: its octal value, the default for anything
/// else.
fn upload_mode(value: Option<&str>) -> u32 {
    value
        .and_then(|value| u32::from_str_radix(value, 8).ok())
        .filter(|mode| *mode <= 0o777)
        .unwrap_or(rc_remote::sftp::DEFAULT_UPLOAD_MODE)
}

/// The case rule of the setting `sftp.case_sensitivity`: probed (`auto`, and anything else), or
/// as it says.
fn case_rule(value: Option<&str>) -> SftpCase {
    match value {
        Some("sensitive") => SftpCase::Sensitive,
        Some("insensitive") => SftpCase::Insensitive,
        _ => SftpCase::Detect,
    }
}

/// The backend of connection `id`.
pub(crate) fn backend(id: ConnectionId) -> BackendId {
    BackendId::sftp(id.0)
}

impl Engine {
    /// The SFTP backend of connection `id`: the kept one while its session lives, else a new
    /// one on two fresh channels, kept and registered with the operations queue.
    ///
    /// # Errors
    ///
    /// What keeps the session from coming about (the codes of `connections.connect`:
    /// `vault_locked`, `host_key_unknown`, `ssh_auth_failed`, ...), or the server's refusal of
    /// SFTP (`sftp_unavailable`, `sftp_timeout`, ...).
    pub(crate) async fn open_sftp(
        &self,
        id: ConnectionId,
        announce: bool,
    ) -> Result<Arc<SftpVfs>, EngineError> {
        // A quick connection's open backend is the person's alone: never an MCP call's.
        self.quick_for_call(id)?;
        if let Some(open) = self.kept_sftp(&backend(id)) {
            return Ok(open);
        }
        for _ in 0..OPEN_TRIES {
            let names = self.sftp_channel(id, announce).await?;
            let files = self.sftp_channel(id, announce).await?;
            if !Arc::ptr_eq(names.lease.live(), files.lease.live()) {
                // The session changed between the two: a backend is on one server only.
                continue;
            }
            tracing::debug!(connection = %id, "starting SFTP");
            // The backend closes with the pool's session: a loss announced before any call (the
            // keepalive, a server that ends the connection) is not answered once more.
            let gone = names.lease.session().closed_signal();
            let (limits, case) = self.sftp_rules().await;
            let opened = SftpVfs::connect_as(names.channel, files.channel, limits, case)
                .await?
                .ending_with(gone);
            let opened = Opened::new(opened, [names.lease, files.lease]);
            if let Some(kept) = self.keep_sftp(backend(id), opened) {
                return Ok(kept);
            }
        }
        Err(EngineError::Cancelled)
    }

    /// What the settings say about a backend's uploads and the case of its names.
    async fn sftp_rules(&self) -> (SftpLimits, SftpCase) {
        let (case, rights) = match self.db() {
            Ok(db) => (
                stored_setting(db, SFTP_CASE_KEY).await,
                stored_setting(db, SFTP_UPLOAD_RIGHTS_KEY).await,
            ),
            Err(_) => (None, None),
        };
        let limits = SftpLimits {
            upload_mode: upload_mode(rights.as_ref().and_then(serde_json::Value::as_str)),
            ..SftpLimits::default()
        };
        let case = case_rule(case.as_ref().and_then(serde_json::Value::as_str));
        (limits, case)
    }

    /// Keeps `opened` as `key` and registers it with the operations queue; another one a call
    /// opened meanwhile stays while it lives, and `opened` closes. `None` when its session was
    /// retired meanwhile (RC-130-23): the connection leads elsewhere now.
    fn keep_sftp(&self, key: BackendId, opened: Opened) -> Option<Arc<SftpVfs>> {
        let Opened {
            vfs,
            used,
            idle,
            live,
        } = opened;
        let (kept, ours) = {
            // Looked at and registered under one lock: a session retired after the look finds
            // the backend here and drops all of it (`retire_session`).
            let mut open = self.inner.remotes.sftp();
            if live.retired() {
                return None;
            }
            let (kept, ours) = match open.get(&key) {
                Some(other) if !other.vfs.is_closed() => {
                    other.used.touch();
                    (Arc::clone(&other.vfs), false)
                }
                _ => {
                    let entry = KeptSftp {
                        vfs: Arc::clone(&vfs),
                        used: Arc::clone(&used),
                    };
                    open.insert(key.clone(), entry);
                    (vfs, true)
                }
            };
            if ours {
                let as_vfs: Arc<dyn Vfs> = Arc::<SftpVfs>::clone(&kept);
                self.inner
                    .remotes
                    .open()
                    .insert(key.clone(), Arc::clone(&as_vfs));
                let server = live.route().map(Route::name);
                let backend = Backend::new(as_vfs).on_server(server);
                self.inner.ops.register(key.clone(), backend);
            }
            (kept, ours)
        };
        if let Some(idle) = idle.filter(|_| ours) {
            tokio::spawn(kept::release_when_unused(
                Arc::downgrade(&self.inner),
                key,
                Arc::downgrade(&kept),
                used,
                idle,
            ));
        }
        Some(kept)
    }

    /// The kept backend `key` while its session lives, its use noted.
    fn kept_sftp(&self, key: &BackendId) -> Option<Arc<SftpVfs>> {
        let open = self.inner.remotes.sftp();
        let kept = open.get(key).filter(|open| !open.vfs.is_closed())?;
        kept.used.touch();
        Some(Arc::clone(&kept.vfs))
    }

    /// Where a panel starts on connection `id`: its start directory, else the server's home (a
    /// quick connection has none); as root where a person allowed it (RC-120-78), which opens
    /// first, so its failure is the answer and is not met once per folder tried.
    ///
    /// # Errors
    ///
    /// As [`Engine::open_sftp`].
    pub(crate) async fn sftp_start(
        &self,
        id: ConnectionId,
        announce: bool,
    ) -> Result<VfsPath, EngineError> {
        let start = match self.quick_connection(id) {
            Some(_) => None,
            None => self.db()?.connection(id).await?.start_directory,
        };
        let backend = self.chosen_backend(id).await?;
        let open = if backend.is_root() {
            Some(self.open_sftp_backend(&backend, announce).await?)
        } else {
            None
        };
        let path = match (start.as_deref(), open) {
            (Some(start), _) if start.starts_with('/') => fold(start),
            (_, Some(open)) => open.home().to_path_buf(),
            (_, None) => self.open_sftp(id, announce).await?.home().to_path_buf(),
        };
        Ok(VfsPath { backend, path })
    }

    /// `sftp://<name>/<path>` (the part after the scheme) as a location; `<name>` alone is the
    /// connection's start directory. A name no saved connection has may be a quick connection's
    /// (`user@host`), as the F5 dialog writes one.
    ///
    /// Read in a folder as root (`current`), the same connection's locations are root's too: the
    /// path bar and the F5 dialog write one, and neither may change whose files are meant.
    ///
    /// # Errors
    ///
    /// No SSH or quick connection has the name (`sftp_connection_not_found`), several have it
    /// (`sftp_connection_ambiguous`), or the start directory cannot be had.
    pub(crate) async fn locate_sftp(
        &self,
        current: &VfsPath,
        rest: &str,
    ) -> Result<VfsPath, EngineError> {
        let (name, path) = super::split_location(rest);
        let mut found = self.db()?.connections_named(name).await?;
        found.retain(|connection| connection.kind == ConnectionKind::Ssh);
        let id = match found.len() {
            1 => found.remove(0).id,
            0 => self.quick_named(name).ok_or_else(|| {
                EngineError::Session(SessionError::SftpConnectionNotFound {
                    connection: name.to_owned(),
                })
            })?,
            count => {
                return Err(EngineError::Session(
                    SessionError::SftpConnectionAmbiguous {
                        connection: name.to_owned(),
                        count,
                    },
                ));
            }
        };
        match path {
            Some(path) => Ok(VfsPath {
                backend: if current.backend.is_root()
                    && current.backend.connection_id() == Some(id.0)
                {
                    root_backend(id)
                } else {
                    backend(id)
                },
                path,
            }),
            None => self.sftp_start(id, self.announces_locked_vault()).await,
        }
    }

    /// A channel on the session of `id` for SFTP; as `Engine::ssh_channel`, with `announce`
    /// passed on, so an MCP call opens no unlock dialog.
    async fn sftp_channel(
        &self,
        id: ConnectionId,
        announce: bool,
    ) -> Result<SessionChannel, EngineError> {
        let live = self.session(id, announce).await?;
        let lease = ChannelLease::new(Arc::clone(&live));
        match live.session.open_channel().await {
            Ok(channel) => Ok(SessionChannel { channel, lease }),
            // Lost between the look and the channel: once more, on a new session.
            Err(SshError::ConnectionLost) => {
                drop(lease);
                let live = self.session(id, announce).await?;
                let lease = ChannelLease::new(Arc::clone(&live));
                let channel = live.session.open_channel().await?;
                Ok(SessionChannel { channel, lease })
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Drops the kept SFTP backends of `id`, the login's and root's.
    pub(crate) fn forget_sftp(&self, id: ConnectionId) {
        self.forget_backend(&backend(id));
        self.forget_backend(&root_backend(id));
    }

    /// Drops the kept SFTP backend `key` and takes it from the operations queue.
    fn forget_backend(&self, key: &BackendId) {
        self.inner.remotes.sftp().remove(key);
        self.inner.remotes.open().remove(key);
        self.inner.ops.unregister(key);
    }

    /// Drops every kept SFTP backend.
    pub(crate) fn forget_all_sftp(&self) {
        let keys: Vec<BackendId> = self
            .inner
            .remotes
            .sftp()
            .drain()
            .map(|(key, _)| key)
            .collect();
        for key in keys {
            self.inner.ops.unregister(&key);
        }
    }
}

#[cfg(test)]
#[path = "sftp_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "sftp_pair_tests.rs"]
mod pair_tests;

#[cfg(test)]
#[path = "sftp_paths_tests.rs"]
mod paths_tests;

#[cfg(test)]
#[path = "sftp_archive_tests.rs"]
pub(crate) mod archive_tests;

#[cfg(test)]
#[path = "sftp_case_tests.rs"]
mod case_tests;

// Unix modes: a Windows directory served knows only read-only.
#[cfg(all(test, unix))]
#[path = "sftp_rights_tests.rs"]
mod rights_tests;
