//! The form's option to show files as root (RC-120-78) follows the connection it shows: read with
//! `connections.root_files`, as the connection itself does not carry it.

use rc_engine::{Command, ConnectionId, ConnectionKind, Outcome, RootFiles};

use super::{ConnectionManager, jobs::Then, run};
use crate::{app::Effect, i18n::error_text};

/// The option as stored, of the connection it was read for.
#[derive(Debug, Clone, Default)]
pub struct StoredRoot {
    pub(super) connection: Option<ConnectionId>,
    files: RootFiles,
}

impl ConnectionManager {
    /// A stored SSH connection the form shows now has its option read; the form has what was.
    pub(super) fn root_follow(&mut self) -> Vec<Effect> {
        let Some(form) = self.form.as_mut() else {
            self.root = StoredRoot::default();
            return Vec::new();
        };
        let shown = form
            .id()
            .filter(|_| form.kind == ConnectionKind::Ssh && !form.is_credential());
        if shown == self.root.connection {
            if shown.is_some() {
                form.root.take_stored(&self.root.files);
            }
            return Vec::new();
        }
        self.root = StoredRoot {
            connection: shown,
            files: RootFiles::default(),
        };
        shown
            .map(|id| run(Then::RootFiles(id), Command::GetRootFiles { id }))
            .into_iter()
            .collect()
    }

    pub(super) fn root_answer(
        &mut self,
        id: ConnectionId,
        result: Result<Outcome, &'static str>,
    ) -> Vec<Effect> {
        match result {
            Ok(Outcome::RootFiles(of)) if self.root.connection == Some(id) => {
                self.root.files = of.files;
            }
            Ok(_) => {}
            Err(code) => self.note = Some((error_text(code), true)),
        }
        Vec::new()
    }
}
