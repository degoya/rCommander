//! The editor's changes not saved (RC-130-52, `app/unsaved.rs`): the script in the form is a draft;
//! another script, a new one, a template and closing the editor drop it. Its secrets are stored on
//! their own (`login_scripts.set_secret`), so a label or a value typed beside them is no change of
//! the script, and none of them is in the question.

use super::{Draft, Editor, Message};
use crate::app::{
    App, Effect,
    dialog_windows::DialogWindow,
    unsaved::{Editing, Question},
};

impl Editing for Editor {
    type Msg = Message;
    const KIND: DialogWindow = DialogWindow::LoginScripts;

    fn of(app: &App) -> Option<&Self> {
        app.login_scripts.as_ref()
    }

    fn of_mut(app: &mut App) -> Option<&mut Self> {
        app.login_scripts.as_mut()
    }

    fn question(&self) -> Option<&Question<Message>> {
        self.unsaved.as_ref()
    }

    fn question_mut(&mut self) -> &mut Option<Question<Message>> {
        &mut self.unsaved
    }

    fn loses(&self, step: Option<&Message>) -> bool {
        let drops = match step {
            None | Some(Message::Close | Message::New | Message::Template(_)) => true,
            Some(Message::Select(id)) => self.draft.id != Some(*id),
            Some(_) => false,
        };
        drops && self.changed()
    }

    fn changed(&self) -> bool {
        self.stored.differs(&self.draft.content())
    }

    fn saving(&self) -> bool {
        self.stored.saving()
    }

    fn on_its_way(&self) -> bool {
        self.stored.on_its_way(&self.draft.content())
    }

    fn uncover(&mut self) {
        self.asking = false;
        self.vault = None;
    }

    fn discard(&mut self) {
        let draft = Draft {
            id: self.draft.id,
            secrets: std::mem::take(&mut self.draft.secrets),
            ..self.stored.kept().clone()
        };
        self.start(draft);
    }

    /// No field of the form has an id of its own; Tab starts at the first.
    fn back_to_form(&mut self) -> Vec<Effect> {
        Vec::new()
    }

    fn save(app: &mut App) -> Vec<Effect> {
        app.save_login_script()
    }

    fn run(app: &mut App, step: Message) -> Vec<Effect> {
        app.on_login_scripts(step)
    }
}

#[cfg(test)]
#[path = "unsaved_tests.rs"]
mod tests;
