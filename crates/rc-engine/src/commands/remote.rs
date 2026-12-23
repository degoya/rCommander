//! `files.stat`, the FTP test `connections.test` calls, and how a written location becomes a [`VfsPath`]: a
//! path of the panel's backend, `ftp://<connection name>/<path>` on an FTP connection,
//! `sftp://<connection name>/<path>` on an SSH one (`crate::remote`) or
//! `device://<device name>/<path>` on a portable device (`commands/devices.rs`),
//! `<scheme>:///<path>` in a plugin's tree (RC-120-41), `<scheme>://<connection>/<path>` in the
//! one of a plugin's connection (RC-130-09), or
//! `file:///<absolute path>` on this machine (`crate::file_url`, RC-120-51).

use rc_vfs::{BackendId, VfsPath};

use super::panel::resolve_path;
use crate::{
    ConnectionId, Engine, EngineError, FtpTestReport, Outcome, PanelId, SessionError,
    drives::devices::DEVICE_SCHEME,
    remote::{sftp::strip_sftp_scheme, split_location, strip_ftp_scheme, strip_scheme},
};

impl Engine {
    /// `target` as a location: `ftp://<name>/<path>` (or `ftps://`) on that FTP connection,
    /// `sftp://<name>/<path>` on that SSH connection ([`Engine::locate_sftp`]),
    /// `device://<name>/<path>` on that portable device ([`Engine::locate_device`]),
    /// `<scheme>:///<path>` in the tree of an enabled plugin or `<scheme>://<connection>/<path>`
    /// in a connection's ([`Engine::locate_tree`]),
    /// `file:///<absolute path>` on this machine wherever `current` is
    /// ([`crate::file_url::place`]), anything else resolved against `current`
    /// ([`resolve_path`]). `ftp://<name>` alone is the connection's start directory, or where
    /// its login starts ([`Engine::ftp_start`]).
    ///
    /// # Errors
    ///
    /// No FTP connection has the name (`ftp_connection_not_found`), several have it
    /// (`ftp_connection_ambiguous`), a connection plugin's scheme names none
    /// (`plugin_connection_needed`, `plugin_connection_not_found`), a `file://` location that is not read (`invalid_params`),
    /// `current` is not connected yet (`not_connected`),
    /// or the database fails.
    pub(crate) async fn locate(
        &self,
        current: &VfsPath,
        target: &str,
    ) -> Result<VfsPath, EngineError> {
        if let Some(read) = crate::file_url::place(target) {
            return read.map_err(|reason| EngineError::LocationInvalid { reason });
        }
        if let Some(rest) = strip_sftp_scheme(target) {
            return self.locate_sftp(current, rest).await;
        }
        if let Some(rest) = strip_scheme(target, DEVICE_SCHEME) {
            return self.locate_device(rest).await;
        }
        let Some(rest) = strip_ftp_scheme(target) else {
            if let Some(place) = self.place_in_tree(target).await {
                return place;
            }
            let path = resolve_path(current, target);
            // Read against a panel that is not connected yet, it connects nothing (RC-130-14).
            self.refuse_asleep(&path)?;
            return Ok(path);
        };
        let (name, path) = split_location(rest);
        let mut found = self.db()?.connections_named(name).await?;
        found.retain(|connection| connection.kind.is_ftp());
        let connection = match found.len() {
            1 => found.remove(0),
            0 => {
                return Err(EngineError::Session(SessionError::FtpConnectionNotFound {
                    connection: name.to_owned(),
                }));
            }
            count => {
                return Err(EngineError::Session(SessionError::FtpConnectionAmbiguous {
                    connection: name.to_owned(),
                    count,
                }));
            }
        };
        match path {
            Some(path) => Ok(VfsPath {
                backend: BackendId::Ftp {
                    connection_id: connection.id.0,
                },
                path,
            }),
            None => {
                self.ftp_start(connection.id, self.announces_locked_vault())
                    .await
            }
        }
    }

    /// `target` resolved against `panel`'s directory, or the location it writes out; inside
    /// [`Engine::pin_mcp_panels`] against the folder pinned (RC-080-42).
    pub(crate) async fn locate_from(
        &self,
        panel: Option<PanelId>,
        target: &str,
    ) -> Result<VfsPath, EngineError> {
        let id = self.resolve(panel);
        let current = self.mcp_folder(id);
        self.locate(&current, target).await
    }

    /// The FTP part of `connections.test` (RC-060-01, `Engine::test_session` calls it for a
    /// kind that is not SSH): connects and logs in once with what is stored, then disconnects.
    /// A kept session of the connection is neither used nor changed. `announce` as in
    /// `test_session`: false for a call over MCP, which then opens no unlock dialog.
    ///
    /// # Errors
    ///
    /// Not an FTP connection (`ftp_connection_not_found`), or what `Engine::open_vfs` fails
    /// with for one: `vault_locked`, `password_not_stored`, the FTP codes.
    pub async fn test_ftp_connection(
        &self,
        id: ConnectionId,
        announce: bool,
    ) -> Result<Outcome, EngineError> {
        let connection = self.db()?.connection(id).await?;
        if !connection.kind.is_ftp() {
            return Err(crate::remote::ftp::not_ftp(&connection));
        }
        // It borrows for itself: what a kept session holds may be good once only.
        let leases = self.lone_claim();
        let (vfs, _) = self.connect_ftp(id, announce, &leases).await?;
        let report = FtpTestReport {
            connection: id,
            protocol: connection.kind,
            key_exchange: vfs.key_exchange().map(str::to_owned),
        };
        drop(vfs);
        self.end_claim(&leases).await;
        Ok(Outcome::ConnectionTested(report))
    }

    /// `files.stat`: one entry, by its location.
    pub(crate) async fn stat_entry(
        &self,
        panel: Option<PanelId>,
        target: &str,
    ) -> Result<Outcome, EngineError> {
        let path = self.locate_from(panel, target).await?;
        let entry = self
            .open_vfs(&path, self.announces_locked_vault())
            .await?
            .stat(&path.path)
            .await?;
        Ok(Outcome::Stat { path, entry })
    }
}

#[cfg(test)]
#[path = "remote_tests.rs"]
mod tests;
