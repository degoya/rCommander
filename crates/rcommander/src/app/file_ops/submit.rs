//! A job command handed to the engine, and what became of it: its jobs, or the refusal the
//! panel's status line shows - a rename mask's (RC-110-04) with the names it is about.

use rc_engine::{
    Command, Engine, EngineError, FileDialog, JobSnapshot, McpPin, Outcome, PanelId, RenameError,
    with_mcp_pins,
};

use super::{FollowUp, RENAME_ID, focus, last_copies::LastCopies};
use crate::{
    app::{App, Effect, scan, trust},
    i18n::{error_text, said::shown, t},
};

/// A job command for the engine, with what the window does with its job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submit {
    pub panel: PanelId,
    pub command: Command,
    pub follow: FollowUp,
    pub background: bool,
    /// The folders the command's names came from: the engine refuses it with `panel_changed`
    /// where a panel shows another one by then (`folders.rs`). Empty for a command that says its
    /// own.
    pub folders: Vec<McpPin>,
}

/// What became of a [`Submit`]: its job, or its jobs in their order - one per source
/// (RC-010-14).
#[derive(Debug, Clone)]
pub struct Submitted {
    pub panel: PanelId,
    pub follow: FollowUp,
    pub background: bool,
    /// Those of the [`Submit`], for a command submitted again.
    pub folders: Vec<McpPin>,
    pub result: Result<Vec<JobSnapshot>, &'static str>,
    /// The refusal's message with the names it is about, where the code's own text does not
    /// name them (a rename mask's collision or chain).
    pub detail: Option<String>,
    /// The command, when a locked vault refused it: the unlock prompt submits it again
    /// (RC-050-03).
    pub refused: Option<Command>,
    /// The open certificate, plain FTP or host-key question that stopped its connection, and the
    /// command: a yes submits it again (RC-110-37, RC-130-101).
    pub asked: Option<(trust::Asked, Command)>,
    /// The question a delete out of a duplicate result comes back with (RC-130-53).
    pub last_copies: Option<Box<LastCopies>>,
}

impl Submit {
    /// Hands the command to `engine`; the job it accepted.
    pub async fn run(self, engine: Engine) -> Submitted {
        // Kept for a refusal; a command is a few words.
        let again = self.command.clone();
        let mut refused = None;
        let mut asked = None;
        let mut detail = None;
        let mut last_copies = None;
        let folder = engine.panel(self.panel).path;
        let result = match with_mcp_pins(self.folders.clone(), engine.dispatch(self.command)).await
        {
            Ok(Outcome::Job(job)) => Ok(vec![*job]),
            Ok(Outcome::Jobs { jobs }) if !jobs.is_empty() => Ok(jobs),
            // The ops commands answer with their jobs; anything else is no job to follow.
            Ok(_) => Err("io"),
            Err(error) => {
                if let EngineError::LastCopies { groups, names } = &error {
                    let submit = Submit {
                        panel: self.panel,
                        command: again,
                        follow: self.follow.clone(),
                        background: self.background,
                        folders: self.folders.clone(),
                    };
                    let question = LastCopies::new(folder, *groups, names.clone(), submit);
                    last_copies = question.map(Box::new);
                } else if error.code() == "vault_locked" {
                    refused = Some(again);
                } else if let Some(question) = trust::asked(&engine, &error) {
                    asked = Some((question, again));
                }
                detail = named(&error);
                Err(shown(&error))
            }
        };
        Submitted {
            panel: self.panel,
            follow: self.follow,
            background: self.background,
            folders: self.folders,
            result,
            detail,
            refused,
            asked,
            last_copies,
        }
    }
}

impl App {
    /// OK in the dialog: its command, or the reason it has none shown in the dialog. "Queue"
    /// (F2) puts a copy or move into the chosen queue list and remembers it (RC-010-15).
    pub(super) fn start(&mut self, background: bool) -> Vec<Effect> {
        let Some(dialog) = self.file_ops.dialog.as_mut() else {
            return Vec::new();
        };
        if self.panes[dialog.panel.index()].state.path != dialog.folder {
            dialog.error = Some("folder_changed");
            return Vec::new();
        }
        // An OK of the dialog that stood here before is no answer to this question.
        if dialog.last_copies.is_some() {
            return Vec::new();
        }
        let submitted = if background && dialog.queues() {
            self.file_ops.queue_target = dialog.queue;
            dialog.submit_queued()
        } else {
            dialog.submit()
        };
        let (command, follow) = match submitted {
            Ok(submitted) => submitted,
            Err(code) => {
                dialog.error = Some(code);
                return Vec::new();
            }
        };
        let (panel, kind) = (dialog.panel, dialog.kind);
        self.file_ops.dialog = None;
        // The names and a relative target are read against this folder only; what the other panel
        // shows has no part in it (RC-130-95).
        let folders = self.folders(panel, false);
        if kind == FileDialog::NewText {
            // No job: the file is made and handed to the editor at once.
            let mut commands = vec![command];
            commands.extend(self.follow_up(panel, &follow, true));
            return vec![Effect::Dispatch(panel, commands)];
        }
        vec![Effect::Ops(Submit {
            panel,
            command,
            follow,
            background,
            folders,
        })]
    }

    /// "Delete anyway": what was asked about, and nothing else.
    pub(super) fn delete_anyway(&mut self) -> Vec<Effect> {
        let Some(dialog) = self.file_ops.dialog.as_mut() else {
            return Vec::new();
        };
        if self.panes[dialog.panel.index()].state.path != dialog.folder {
            dialog.error = Some("folder_changed");
            return Vec::new();
        }
        let Some(question) = dialog.last_copies.take() else {
            return Vec::new();
        };
        self.file_ops.dialog = None;
        vec![Effect::Ops(question.submit)]
    }

    /// Enter in the rename editor: the rename as a background job; a name that will not do
    /// keeps the editor open with the reason in the panel's status line.
    pub(super) fn rename_submit(&mut self) -> Vec<Effect> {
        let Some(rename) = self.file_ops.rename.take() else {
            return Vec::new();
        };
        // The panel went to another folder under the editor (a click on `..`, the watcher, an
        // MCP `cd`): its name would rename a namesake there, so the editor just closes.
        if self.pane(rename.panel).state.path != rename.folder {
            return Vec::new();
        }
        match rename.submit() {
            Ok(None) => Vec::new(),
            Ok(Some((command, follow))) => vec![Effect::Ops(Submit {
                panel: rename.panel,
                command,
                follow,
                background: true,
                folders: self.folders(rename.panel, false),
            })],
            Err(code) => {
                let panel = rename.panel;
                self.pane_mut(panel).error = Some(error_text(code));
                self.file_ops.rename = Some(rename);
                vec![focus(RENAME_ID, None)]
            }
        }
    }
}

/// The message of a refusal that says more than its code: the entries of a rename mask, and why the
/// virus scanner could not be asked.
pub(super) fn named(error: &EngineError) -> Option<String> {
    match error {
        EngineError::Rename(RenameError::MaskCollision {
            first,
            second,
            name,
        }) => Some(t!(
            "error.mask_collision",
            first = first,
            second = second,
            name = name
        )),
        EngineError::Rename(RenameError::MaskChain { entry, name }) => {
            Some(t!("error.mask_chain", entry = entry, name = name))
        }
        error => error.scan_reason().map(scan::texts::not_started),
    }
}

#[cfg(test)]
#[path = "submit_tests.rs"]
mod tests;
