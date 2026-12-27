//! A panel leaves a drive that was unplugged (RC-130-93, #61). The drive bar reads the drives every
//! few seconds anyway; when a panel's drive is missing there, the engine is asked beside the job
//! queue whether it is gone ([`rc_engine::Engine::lost_panels`]), one question at a time. The panels
//! it names get `panel.leave_drive` through the queue, behind every command given before, which so
//! still meets the old folder and fails there.
//!
//! No panel moves under the person's hands ([`App::rests_on_folder`]): several dialogs and the
//! command line name their files by the panel's folder only when they are confirmed. An open dialog,
//! question or menu, a prompt, the rename editor, the quick search, a typed command line, a drag, a
//! paste or a job on its way to the queue keep the panel where it is; what they start names the old
//! folder. The next look moves it. One of them opened in the moment the panel moves closes instead
//! ([`App::drive_left`]).

use iced::Task;
use rc_engine::{Command, PanelId};

use super::DriveMessage;
use crate::{
    app::{App, Effect, Message, archive_ops::ArchiveDialog, checksum::ChecksumWindow},
    i18n::t,
};

impl App {
    /// Asks which panels stand on a drive that is gone, when the list just read misses one of
    /// theirs and no such question is open.
    pub(super) fn look_for_gone(&mut self) -> Vec<Effect> {
        if self.drive_bar.asking_gone || !self.engine.misses_drive() {
            return Vec::new();
        }
        self.drive_bar.asking_gone = true;
        let engine = self.engine.clone();
        vec![Effect::Task(Task::perform(
            async move { engine.lost_panels().await },
            |lost| Message::Drive(DriveMessage::Lost(lost)),
        ))]
    }

    /// The panels `lost` leave their drive; one the person works on is asked about again after the
    /// next list.
    pub(super) fn leave_gone(&mut self, lost: Vec<PanelId>) -> Vec<Effect> {
        self.drive_bar.asking_gone = false;
        lost.into_iter()
            .filter(|&panel| !self.rests_on_folder(panel))
            .map(|panel| Effect::Dispatch(panel, vec![Command::LeaveDrive { panel: Some(panel) }]))
            .collect()
    }

    /// Whether something open or on its way may still name a file by the folder of `panel`.
    fn rests_on_folder(&self, panel: PanelId) -> bool {
        let line = panel == self.active && !self.cmdline.text.trim().is_empty();
        self.dialog_open()
            || self.prompt.is_some()
            || self.file_ops.rename.is_some()
            || self.file_ops.submitting > 0
            || self.multi_rename.is_some()
            || self.checksum_form()
            || self.cmdline.search.is_some()
            || line
            || self.drag.under_way()
            // A command waits for a drive; those behind it are the person's.
            || self.engine.io_stalled()
    }

    /// A checksum, split or combine dialog is open, with the keyboard or without; the list of
    /// results names no file any more.
    fn checksum_form(&self) -> bool {
        let form = |window: &ChecksumWindow| !matches!(window, ChecksumWindow::Results(_));
        self.checksum.as_ref().is_some_and(form)
    }

    /// The engine moved `panel` off the drive `drive`: the status bar says so. A dialog or a
    /// command line begun while it moved was meant for the old folder and closes; F5's and F6's
    /// check their folder themselves.
    pub(in crate::app) fn drive_left(&mut self, panel: PanelId, drive: &str) {
        self.info = Some(t!("drives.gone", drive = drive));
        if !matches!(self.archive, Some(ArchiveDialog::Password(_))) {
            self.archive = None;
        }
        if self.checksum_form() {
            self.checksum = None;
        }
        if panel == self.active {
            self.cmdline.text.clear();
        }
    }
}

#[cfg(test)]
#[path = "gone_tests.rs"]
mod tests;
