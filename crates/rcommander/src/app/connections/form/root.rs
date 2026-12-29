//! The connection's option to show its files as root (RC-120-78) and the path of the server's
//! `sftp-server`. Neither is part of `connections.save`, which an MCP client may call: a person's
//! form sends them in `connections.set_root_files` after it.

use rc_engine::{ConnectionKind, RootFiles, root_server_path_valid};

use super::{Field, Form};

/// The option as typed, and as stored.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RootChoice {
    pub enabled: bool,
    pub server: String,
    stored: RootFiles,
    /// Changed since it was read; what is stored no longer replaces it.
    edited: bool,
}

impl RootChoice {
    /// What is stored was read, or read again.
    pub fn take_stored(&mut self, stored: &RootFiles) {
        self.stored = stored.clone();
        if !self.edited {
            self.enabled = stored.enabled;
            self.server = stored.server_path.clone().unwrap_or_default();
        }
    }

    pub(super) fn toggle(&mut self) {
        self.enabled = !self.enabled;
        self.edited = true;
    }

    /// The path's text and what was typed into it, as [`Form::edit`] takes them.
    pub(super) fn server_slot(&mut self, path: String) -> (&mut String, String) {
        self.edited = true;
        (&mut self.server, path)
    }

    /// What was typed is stored now.
    pub(super) fn saved(&mut self) {
        self.stored = self.typed();
        self.edited = false;
    }

    /// Whether the option is stored as on.
    pub(super) fn stored_on(&self) -> bool {
        self.stored.enabled
    }

    fn typed(&self) -> RootFiles {
        let path = self.server.trim();
        RootFiles {
            enabled: self.enabled,
            server_path: (!path.is_empty()).then(|| path.to_owned()),
        }
    }
}

impl Form {
    /// Whether it has the option: an SSH connection's form.
    pub(super) fn offers_root(&self) -> bool {
        self.is_connection() && self.kind == ConnectionKind::Ssh
    }

    /// The switch, and the path while it is on.
    pub(super) fn root_fields(&self) -> impl Iterator<Item = Field> + use<> {
        let offers = self.offers_root();
        let path = offers && self.root.enabled;
        offers
            .then_some(Field::RootFiles)
            .into_iter()
            .chain(path.then_some(Field::RootServer))
    }

    /// The error of the path as typed.
    pub(super) fn root_error(&self) -> Option<(Field, &'static str)> {
        let typed = self.root.typed();
        let bad = typed
            .server_path
            .is_some_and(|path| !root_server_path_valid(&path));
        (self.offers_root() && typed.enabled && bad)
            .then_some((Field::RootServer, "root_server_path_invalid"))
    }

    /// What saving sends beside the connection; `None` when nothing changed.
    pub fn root_change(&self) -> Option<RootFiles> {
        let mut typed = self.root.typed();
        if !typed.enabled && self.root_path_invalid() {
            // Hidden with the switch off, so it cannot hold up a save.
            typed.server_path = None;
        }
        (self.offers_root() && typed != self.root.stored).then_some(typed)
    }

    fn root_path_invalid(&self) -> bool {
        let path = self.root.server.trim();
        !path.is_empty() && !root_server_path_valid(path)
    }
}

#[cfg(test)]
#[path = "root_tests.rs"]
mod tests;
