//! "Delete the last copy?" (RC-130-53): the engine refused a delete out of a duplicate result
//! because a group would keep no unchanged copy. The question names what would be lost; Cancel is
//! its default, and "Delete anyway" sends the same command once more - the same sources, mode and
//! queue - with `delete_last_copies`. It stands in the place of the delete question
//! ([`Dialog::last_copies`]) and lasts for this one command.

use iced::widget::{button, column};
use rc_engine::{Command, DEFAULT_LIST, DeleteMode, FileDialog, VfsPath};

use super::{Dialog, FileOpsMsg, Preset, Submit, question::Card, wrap};
use crate::{
    i18n::{error_text, t},
    theme::{self, Tokens, fit, icon::Icon, layout, settle},
};

/// What the question is about, and what a yes sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastCopies {
    /// The folder the panel showed when the delete was sent: its names mean files there.
    folder: VfsPath,
    /// How many groups would keep no unchanged copy.
    pub groups: usize,
    /// The first files that would be lost.
    pub names: Vec<String>,
    /// The refused command, `delete_last_copies` set.
    pub submit: Submit,
}

impl LastCopies {
    /// The question for the refused `submit`; `None` for a command that deletes nothing.
    pub fn new(
        folder: VfsPath,
        groups: usize,
        names: Vec<String>,
        mut submit: Submit,
    ) -> Option<Self> {
        match &mut submit.command {
            Command::OpsDelete(request) => request.delete_last_copies = true,
            Command::ArchiveDelete {
                delete_last_copies, ..
            } => *delete_last_copies = true,
            _ => return None,
        }
        Some(Self {
            folder,
            groups,
            names,
            submit,
        })
    }

    /// The dialog that asks it, in place of the delete question.
    pub fn dialog(self: Box<Self>) -> Dialog {
        let kind = match &self.submit.command {
            Command::OpsDelete(request) if request.mode == DeleteMode::Trash => FileDialog::Delete,
            _ => FileDialog::DeletePermanent,
        };
        Dialog {
            panel: self.submit.panel,
            kind,
            text: String::new(),
            sources: Vec::new(),
            folder: self.folder.clone(),
            count: 0,
            single: None,
            preset: Preset::default(),
            verify: false,
            keep_attributes: true,
            error: None,
            queue: DEFAULT_LIST,
            lists: Vec::new(),
            ignored: 0,
            no_bin: false,
            last_copies: Some(self),
        }
    }

    /// The question as `dialog` draws it.
    pub(super) fn card<'a>(&'a self, dialog: &'a Dialog, tokens: &'static Tokens) -> Card<'a> {
        let title = fit::prose(t!("ops.last_copies.title")).font(theme::UI_FONT_STRONG);
        let mut body =
            column![fit::prose(t!("ops.last_copies.text", count = self.groups))].spacing(10);
        for name in &self.names {
            body = body.push(fit::path_line(name.as_str(), tokens.text, tokens));
        }
        body = body.push(fit::prose(t!("ops.last_copies.reasons")).color(tokens.text_secondary));
        if dialog.kind == FileDialog::DeletePermanent {
            body = body
                .push(fit::prose(t!("ops.delete_permanent_warning")).color(tokens.status.danger));
        }
        if let Some(code) = dialog.error {
            body = body.push(fit::prose(error_text(code)).color(tokens.status.danger));
        }
        // As in every question where Enter must lose nothing: Cancel is the primary button.
        let buttons = layout::button_row(
            Some(layout::safe_button(
                Icon::Close,
                t!("ops.cancel"),
                button::primary,
                Some(wrap(FileOpsMsg::Close)),
            )),
            [layout::secondary_icon_button(
                Icon::Delete,
                t!("ops.last_copies.delete_anyway"),
                Some(wrap(FileOpsMsg::DeleteAnyway)),
            )],
            [],
        );
        let body = settle::question(("last copies", self.groups), body.push(buttons));
        (title.into(), body)
    }
}

#[cfg(test)]
#[path = "last_copies_tests.rs"]
mod tests;
