//! The delete question names what the ignore list hides below the entries it deletes
//! (RC-100-92): a delete takes the hidden entries along, so F8 on a folder that holds some does
//! not remove them unseen. The engine counts them (`Engine::ignored_below`) off the window's
//! thread once the question is open; the line appears when the count is in and not 0.

use iced::Task;
use rc_engine::{Engine, FileDialog, PanelId};

use super::{Dialog, FileOpsMsg, wrap};
use crate::app::{App, Effect};

/// How many entries the ignore list in force hides below `names` of `panel`, as the message that
/// brings the count to the question.
pub async fn count(engine: Engine, panel: PanelId, names: Vec<String>) -> FileOpsMsg {
    let count = engine.ignored_below(panel, &names).await;
    FileOpsMsg::Ignored { names, count }
}

/// The count for `dialog` when it is a delete question; `None` for every other dialog.
pub(super) fn counting(engine: Engine, dialog: &Dialog) -> Option<Effect> {
    if !matches!(
        dialog.kind,
        FileDialog::Delete | FileDialog::DeletePermanent
    ) {
        return None;
    }
    let names = dialog.names().to_vec();
    let task = Task::perform(count(engine, dialog.panel, names), wrap);
    Some(Effect::Task(task))
}

impl App {
    /// The count arrived: the delete question still open on the same names shows it. One that
    /// closed meanwhile, or opened again on others, keeps its own.
    pub(super) fn ignored_counted(&mut self, names: &[String], count: u64) {
        if let Some(dialog) = self.file_ops.dialog.as_mut().filter(|dialog| {
            matches!(
                dialog.kind,
                FileDialog::Delete | FileDialog::DeletePermanent
            ) && dialog.names() == names
        }) {
            dialog.ignored = count;
        }
    }
}

#[cfg(test)]
#[path = "ignored_tests.rs"]
mod tests;
