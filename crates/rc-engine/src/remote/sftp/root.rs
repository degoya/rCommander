//! The files of an SSH server as root (RC-120-78): a second backend of the same connection, over
//! `sudo` ([`rc_remote::sftp::start_as_root`]), beside the login's own.
//!
//! - **A person decides.** The backend opens only where the connection's option is on
//!   (`connections.set_root_files`) or a person opened it for this run (`panel.root_files`), both
//!   `GuiOnly`. An MCP call opens none: it finds the one a person's tab has open, or
//!   `root_files_off`; a person is asked before it reads there (`root_agents.rs`).
//! - **The password** is the connection's (RC-120-76): stored, typed for this, or asked for by the
//!   window - and only once `sudo -n` was refused. A wrong one is not tried again until a person
//!   acts, however often a panel or a job asks for the backend: servers lock accounts.
//! - **Never the login's files instead.** What fails here fails; nothing falls back.

use std::{
    collections::{HashMap, HashSet},
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};

use rc_db::RootFiles;
use rc_remote::{
    SftpVfs,
    sftp::{RootChannel, RootError, ServerPath as SftpServerPath, SftpLimits, start_as_root},
};
use rc_vault::SecretString;
use rc_vfs::{BackendId, VfsPath};
use serde::{Deserialize, Serialize};

use super::{Opened, backend};
use crate::recover::LockOrRecover as _;
use crate::{
    ConnectionId, Engine, EngineError, Outcome, PanelId, SecretKind, SecretRef, SessionError,
    read_guard, remote::fold, sessions::ChannelLease,
};

/// What a person allowed in this run, and where the password was refused.
#[derive(Default)]
pub(crate) struct RootAccess {
    /// Opened for this run only.
    granted: Mutex<HashSet<ConnectionId>>,
    /// `sudo` refused the password; not tried again before a person acts.
    refused: Mutex<HashSet<ConnectionId>>,
    /// One at a time, so a wrong password goes out once.
    opening: tokio::sync::Mutex<()>,
    /// When a person last did not let agents read (`root_agents.rs`); held while one is asked.
    pub(super) asked: tokio::sync::Mutex<HashMap<ConnectionId, Instant>>,
}

impl RootAccess {
    fn granted(&self) -> MutexGuard<'_, HashSet<ConnectionId>> {
        self.granted.lock_or_recover("root.granted")
    }

    fn refused(&self) -> MutexGuard<'_, HashSet<ConnectionId>> {
        self.refused.lock_or_recover("root.refused")
    }
}

/// The answer of `connections.root_files` and `connections.set_root_files`: whether `connection` shows its files as root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootFilesOf {
    pub connection: ConnectionId,
    pub files: RootFiles,
}

/// Whether `path` can name the server's `sftp-server`: absolute, plain letters only.
#[must_use]
pub fn root_server_path_valid(path: &str) -> bool {
    SftpServerPath::parse(path).is_some()
}

/// The backend of connection `id` as root.
pub(crate) fn root_backend(id: ConnectionId) -> BackendId {
    BackendId::Sftp {
        connection_id: id.0,
        root: true,
    }
}

impl Engine {
    /// The root backend of connection `id`, opened when it is not.
    ///
    /// # Errors
    ///
    /// `root_files_off` without a person's yes, `login_password_needed` for the window to ask, a
    /// [`RootError`]'s code, or what [`Engine::open_sftp`] fails with.
    pub(crate) async fn open_root(
        &self,
        id: ConnectionId,
        announce: bool,
    ) -> Result<Arc<SftpVfs>, EngineError> {
        self.quick_for_call(id)?;
        let key = root_backend(id);
        if let Some(open) = self.kept_sftp(&key) {
            self.root_for_call(&key)?;
            return Ok(open);
        }
        if read_guard::from_mcp() || !self.root_allowed(id).await? {
            return Err(EngineError::Session(SessionError::RootFilesOff));
        }
        let access = &self.inner.remotes.root;
        let _one = access.opening.lock().await;
        if let Some(open) = self.kept_sftp(&key) {
            return Ok(open);
        }
        if access.refused().contains(&id) {
            return Err(rc_remote::SftpError::from(RootError::WrongPassword).into());
        }
        let opened = self.start_root(id, announce).await;
        // A typed password served this one opening.
        self.drop_typed_password(id);
        if let Err(error) = &opened
            && error.code() == rc_remote::sftp::ROOT_WRONG_PASSWORD
        {
            access.refused().insert(id);
        }
        // The connection changed meanwhile: a password typed for it is not used again.
        self.keep_sftp(key, opened?).ok_or(EngineError::Cancelled)
    }

    async fn start_root(&self, id: ConnectionId, announce: bool) -> Result<Opened, EngineError> {
        let login = self.open_sftp(id, announce).await?;
        let own = self.root_choice(id).await?.server_path;
        let server = SftpServerPath::find(&login, own.as_deref()).await?;
        let (limits, case) = self.sftp_rules().await;
        let mut password = None;
        let names = match self
            .root_channel(id, &server, None, &limits, announce)
            .await
        {
            Err(error) if error.code() == rc_remote::sftp::ROOT_PASSWORD_NEEDED => {
                password = Some(self.root_password(id, error).await?);
                self.root_channel(id, &server, password.as_ref(), &limits, announce)
                    .await?
            }
            started => started?,
        };
        let files = self
            .root_channel(id, &server, password.as_ref(), &limits, announce)
            .await?;
        if !Arc::ptr_eq(names.1.live(), files.1.live()) {
            return Err(EngineError::Cancelled);
        }
        let gone = names.1.session().closed_signal();
        let vfs = SftpVfs::connect_root(names.0, files.0, limits, case)
            .await?
            .ending_with(gone);
        Ok(Opened::new(vfs, [names.1, files.1]))
    }

    async fn root_channel(
        &self,
        id: ConnectionId,
        server: &SftpServerPath,
        password: Option<&SecretString>,
        limits: &SftpLimits,
        announce: bool,
    ) -> Result<(RootChannel, ChannelLease), EngineError> {
        let opened = self.sftp_channel(id, announce).await?;
        let channel = start_as_root(opened.channel, server, password, limits).await?;
        Ok((channel, opened.lease))
    }

    /// The connection's password for `sudo`; `needed`, the server's wish for one, where nobody
    /// can be asked.
    async fn root_password(
        &self,
        id: ConnectionId,
        needed: EngineError,
    ) -> Result<SecretString, EngineError> {
        if let Some(quick) = self.quick_connection(id) {
            return quick.typed_password().ok_or(needed);
        }
        let stored = self
            .resolve_secret(SecretRef {
                connection: id,
                kind: SecretKind::Password,
            })
            .await?;
        if let Some(password) = stored.or_else(|| self.typed_password(id)) {
            return Ok(password);
        }
        let connection = self.db()?.connection(id).await?;
        Err(EngineError::LoginPasswordNeeded {
            connection: id,
            name: connection.name,
        })
    }

    async fn root_choice(&self, id: ConnectionId) -> Result<RootFiles, EngineError> {
        if self.quick_connection(id).is_some() {
            return Ok(RootFiles::default());
        }
        Ok(self.db()?.root_files(id).await?)
    }

    /// Whether a person allowed the files of `id` as root: for good or for this run.
    async fn root_allowed(&self, id: ConnectionId) -> Result<bool, EngineError> {
        if self.inner.remotes.root.granted().contains(&id) {
            return Ok(true);
        }
        Ok(self.root_choice(id).await?.enabled)
    }

    /// The backend a person's way to the files of `id` leads to now: root's where allowed. An MCP
    /// call always gets the login's. The person acts, so a refused password may be tried again.
    pub(crate) async fn chosen_backend(&self, id: ConnectionId) -> Result<BackendId, EngineError> {
        if read_guard::from_mcp() || !self.root_allowed(id).await? {
            return Ok(backend(id));
        }
        self.inner.remotes.root.refused().remove(&id);
        Ok(root_backend(id))
    }

    /// `connections.root_files`.
    pub(crate) async fn get_root_files(&self, id: ConnectionId) -> Result<Outcome, EngineError> {
        self.db()?.connection(id).await?;
        let files = self.db()?.root_files(id).await?;
        Ok(Outcome::RootFiles(RootFilesOf {
            connection: id,
            files,
        }))
    }

    /// `connections.set_root_files`: off also ends what was allowed for this run.
    pub(crate) async fn set_root_files(
        &self,
        id: ConnectionId,
        mut files: RootFiles,
    ) -> Result<Outcome, EngineError> {
        let connection = self.db()?.connection(id).await?;
        if connection.kind != crate::ConnectionKind::Ssh {
            return Err(EngineError::Session(SessionError::ConnectionNotSsh { id }));
        }
        files.server_path = files
            .server_path
            .map(|path| path.trim().to_owned())
            .filter(|path| !path.is_empty());
        if let Some(path) = &files.server_path
            && SftpServerPath::parse(path).is_none()
        {
            return Err(EngineError::Session(SessionError::RootServerPathInvalid));
        }
        let before = self.db()?.root_files(id).await?;
        self.db()?.set_root_files(id, &files).await?;
        self.inner.remotes.root.refused().remove(&id);
        if !files.enabled {
            self.inner.remotes.root.granted().remove(&id);
            self.revoke_mcp_connection_grants(id);
        }
        if before != files {
            self.forget_backend(&root_backend(id));
        }
        Ok(Outcome::RootFiles(RootFilesOf {
            connection: id,
            files,
        }))
    }

    /// `panel.root_files`: the panel's tab turns to root's files of its server or back, in
    /// `folder` when given (the one a hint offered), else where it is. `None` for `root` is the
    /// other one. `remember` switches the connection's option on once the files opened.
    ///
    /// # Errors
    ///
    /// The panel shows no SSH server, or the files do not open; the panel then stays as it is.
    pub(crate) async fn panel_root_files(
        &self,
        panel: Option<PanelId>,
        root: Option<bool>,
        folder: Option<&str>,
        remember: bool,
    ) -> Result<Outcome, EngineError> {
        let panel = self.resolve(panel);
        let current = self.state().panel(panel).path.clone();
        let shell = self.server_shell(panel).map(|shell| shell.connection);
        let BackendId::Sftp {
            connection_id,
            root: now,
        } = (match shell {
            Some(id) if current.backend.connection_id() != Some(id.0) => backend(id),
            _ => current.backend.clone(),
        })
        else {
            return Err(EngineError::Session(SessionError::RootFilesNoServer));
        };
        let id = ConnectionId(connection_id);
        let to_root = root.unwrap_or(!now);
        let access = &self.inner.remotes.root;
        let new = to_root && access.granted().insert(id);
        access.refused().remove(&id);
        let shown = self
            .show_identity(panel, id, to_root, folder, &current)
            .await;
        if let Err(error) = shown {
            // Asked again with the password: the yes stays with the question.
            if new && !matches!(error, EngineError::LoginPasswordNeeded { .. }) {
                access.granted().remove(&id);
            }
            return Err(error);
        }
        if to_root && remember && self.quick_connection(id).is_none() {
            let files = RootFiles {
                enabled: true,
                ..self.db()?.root_files(id).await?
            };
            self.db()?.set_root_files(id, &files).await?;
        }
        if !to_root {
            self.revoke_mcp_connection_grants(id);
        }
        self.set_view(panel, crate::PanelView::Files, None);
        Ok(Outcome::Panel(self.snapshot(Some(panel))))
    }

    async fn show_identity(
        &self,
        panel: PanelId,
        id: ConnectionId,
        root: bool,
        folder: Option<&str>,
        current: &VfsPath,
    ) -> Result<(), EngineError> {
        let to = if root { root_backend(id) } else { backend(id) };
        let vfs = self
            .server_wait(self.open_sftp_backend(&to, self.announces_locked_vault()))
            .await?;
        let path = match folder {
            Some(folder) if folder.starts_with('/') => fold(folder),
            _ if current.backend.connection_id() == Some(id.0) => current.path.clone(),
            _ => vfs.home().to_path_buf(),
        };
        let wanted = VfsPath { backend: to, path };
        self.show_nearest(panel, &wanted).await?;
        Ok(())
    }

    /// The open server backend `backend` is: root's or the login's.
    pub(crate) async fn open_sftp_backend(
        &self,
        backend: &BackendId,
        announce: bool,
    ) -> Result<Arc<SftpVfs>, EngineError> {
        match backend {
            BackendId::Sftp {
                connection_id,
                root: true,
            } => {
                // Its type ends here: it goes through the login's own way in, and the futures of
                // the MCP server around both nest too deep for the compiler.
                let opening: Pin<Box<dyn Future<Output = _> + Send + '_>> =
                    Box::pin(self.open_root(ConnectionId(*connection_id), announce));
                opening.await
            }
            BackendId::Sftp { connection_id, .. } => {
                self.open_sftp(ConnectionId(*connection_id), announce).await
            }
            _ => Err(EngineError::BackendUnavailable),
        }
    }

    /// Whether a panel shows files as root: an MCP call that writes is then asked about as a
    /// destructive one, every time.
    #[must_use]
    pub fn shows_root(&self) -> bool {
        let state = self.state();
        PanelId::BOTH
            .into_iter()
            .any(|panel| state.panel(panel).path.backend.is_root())
    }
}

#[cfg(test)]
#[path = "root_tests.rs"]
pub(super) mod tests;
