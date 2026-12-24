//! The window's changes not saved (RC-130-52, `app/unsaved.rs`): the form is a draft of the
//! workspace at the cursor. Another row, a new workspace, taking the panels as they are and closing
//! the window - also for "Add key..." - drop it, so they ask first; Apply saves it itself.

use rc_engine::WorkspaceId;

use super::{
    NameFor, Pending, WorkspaceWindow, WsMsg, focus,
    form::{self, Form},
    keys::Focus,
    known,
    view::{FORM_NAME_FIELD, LIST_STOP_ID, NAME_FIELD},
};
use crate::app::{
    App, Effect,
    dialog_windows::DialogWindow,
    unsaved::{Editing, Next, Question},
};

impl WorkspaceWindow {
    /// Whether the form is the workspace `id`'s and has changes.
    pub(super) fn shows_changes_of(&self, id: WorkspaceId) -> bool {
        self.form
            .as_ref()
            .is_some_and(|form| form.id == id && form.changed())
    }

    /// The second click of a double click on the row the question is asked for: the workspace is
    /// applied after the answer, not only chosen. Whether it was that.
    pub(super) fn activate_instead(&mut self, id: WorkspaceId) -> bool {
        let Some(Question { next, .. }) = &mut self.unsaved else {
            return false;
        };
        let waits = matches!(next, Next::Step(WsMsg::Select(chosen)) if *chosen == id);
        if waits {
            *next = Next::Step(WsMsg::Activate(id));
        }
        waits
    }

    /// Whether the name typed makes a new workspace, which takes the cursor.
    fn makes_new(&self) -> bool {
        matches!(
            &self.pending,
            Some(Pending::Name { target: NameFor::New, text }) if form::name_fits(text.trim())
        )
    }
}

impl Editing for WorkspaceWindow {
    type Msg = WsMsg;
    const KIND: DialogWindow = DialogWindow::Workspaces;

    fn of(app: &App) -> Option<&Self> {
        app.workspaces.as_ref()
    }

    fn of_mut(app: &mut App) -> Option<&mut Self> {
        app.workspaces.as_mut()
    }

    fn question(&self) -> Option<&Question<WsMsg>> {
        self.unsaved.as_ref()
    }

    fn question_mut(&mut self) -> &mut Option<Question<WsMsg>> {
        &mut self.unsaved
    }

    fn loses(&self, step: Option<&WsMsg>) -> bool {
        let drops = match step {
            None | Some(WsMsg::Close | WsMsg::AddKey | WsMsg::Capture) => true,
            Some(WsMsg::Select(id) | WsMsg::Activate(id)) => {
                self.form.as_ref().is_some_and(|form| form.id != *id)
            }
            Some(WsMsg::NameSubmit) => self.makes_new(),
            Some(_) => false,
        };
        drops && self.changed()
    }

    fn changed(&self) -> bool {
        self.form.as_ref().is_some_and(Form::changed)
    }

    fn saving(&self) -> bool {
        self.form.as_ref().is_some_and(|form| form.stored.saving())
    }

    fn on_its_way(&self) -> bool {
        self.form
            .as_ref()
            .is_some_and(|form| form.stored.on_its_way(&form.content()))
    }

    /// A name being typed stays: the question may be about it.
    fn uncover(&mut self) {
        if matches!(self.pending, Some(Pending::Delete(_))) {
            self.pending = None;
        }
    }

    fn discard(&mut self) {
        let id = self.form.as_ref().map(|form| form.id);
        self.select(id, &known::all());
    }

    fn back_to_form(&mut self) -> Vec<Effect> {
        if matches!(self.pending, Some(Pending::Name { .. })) {
            return vec![focus(NAME_FIELD)];
        }
        self.focus = Focus::Ring;
        vec![focus(FORM_NAME_FIELD)]
    }

    fn save(app: &mut App) -> Vec<Effect> {
        app.save_workspace(false)
    }

    fn run(app: &mut App, step: WsMsg) -> Vec<Effect> {
        let row = matches!(step, WsMsg::Select(_));
        let mut effects = app.on_workspaces(step);
        if row {
            // The list has the keys again: the question's buttons had them.
            effects.push(focus(LIST_STOP_ID));
        }
        effects
    }
}

#[cfg(test)]
#[path = "unsaved_tests.rs"]
mod tests;
