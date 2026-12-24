//! The window's changes not saved (RC-130-52, `app/unsaved.rs`): the form of each tab is a draft
//! of its own. Turning the tabs loses nothing; another row or a new one drops the form of the tab
//! shown, closing the window - also for "Add key..." - drops both, asked about one after the
//! other.

use super::{
    CommandsWindow, Tab, UcMsg, focus,
    form::{OwnForm, StartForm},
    keys::Focus,
    known,
    view::{LIST_STOP_ID, NAME_FIELD, TITLE_FIELD, TREE_STOP_ID},
};
use crate::app::{
    App, Effect,
    dialog_windows::DialogWindow,
    unsaved::{Editing, Question},
};

impl CommandsWindow {
    fn changed_on(&self, tab: Tab) -> bool {
        match tab {
            Tab::Own => self.own.as_ref().is_some_and(OwnForm::changed),
            Tab::Start => self.start.as_ref().is_some_and(StartForm::changed),
        }
    }

    /// The row whose form the tab shown has; `None` for a new one.
    pub(super) fn form_id(&self) -> Option<i64> {
        match self.tab {
            Tab::Own => self.own.as_ref()?.id,
            Tab::Start => self.start.as_ref()?.id,
        }
    }
}

impl Editing for CommandsWindow {
    type Msg = UcMsg;
    const KIND: DialogWindow = DialogWindow::Commands;

    fn of(app: &App) -> Option<&Self> {
        app.user_commands.window.as_ref()
    }

    fn of_mut(app: &mut App) -> Option<&mut Self> {
        app.user_commands.window.as_mut()
    }

    fn question(&self) -> Option<&Question<UcMsg>> {
        self.unsaved.as_ref()
    }

    fn question_mut(&mut self) -> &mut Option<Question<UcMsg>> {
        &mut self.unsaved
    }

    fn loses(&self, step: Option<&UcMsg>) -> bool {
        match step {
            None | Some(UcMsg::Close | UcMsg::KeyFor(_)) => {
                self.changed_on(Tab::Own) || self.changed_on(Tab::Start)
            }
            Some(UcMsg::Select(id)) => self.changed() && self.form_id() != Some(*id),
            Some(UcMsg::New) => self.changed(),
            Some(_) => false,
        }
    }

    fn changed(&self) -> bool {
        self.changed_on(self.tab)
    }

    fn saving(&self) -> bool {
        match self.tab {
            Tab::Own => self.own.as_ref().is_some_and(|form| form.stored.saving()),
            Tab::Start => self.start.as_ref().is_some_and(|form| form.stored.saving()),
        }
    }

    fn on_its_way(&self) -> bool {
        match self.tab {
            Tab::Own => self
                .own
                .as_ref()
                .is_some_and(|form| form.stored.on_its_way(&form.draft())),
            Tab::Start => self
                .start
                .as_ref()
                .is_some_and(|form| form.stored.on_its_way(&form.draft())),
        }
    }

    fn uncover(&mut self) {
        self.picker = None;
        self.pending = None;
        if !self.changed() {
            self.tab = match self.tab {
                Tab::Own => Tab::Start,
                Tab::Start => Tab::Own,
            };
            self.note = None;
        }
    }

    fn discard(&mut self) {
        match self.tab {
            Tab::Own => self.select_command(self.cursor, &known::commands()),
            Tab::Start => self.select_item(self.start_cursor, &known::start_menu()),
        }
    }

    fn back_to_form(&mut self) -> Vec<Effect> {
        self.focus = Focus::Ring;
        vec![focus(match self.tab {
            Tab::Own => NAME_FIELD,
            Tab::Start => TITLE_FIELD,
        })]
    }

    fn save(app: &mut App) -> Vec<Effect> {
        app.save_user_command()
    }

    fn run(app: &mut App, step: UcMsg) -> Vec<Effect> {
        let row = matches!(step, UcMsg::Select(_));
        let mut effects = app.on_user_commands(step);
        if let Some(window) = app.user_commands.window.as_ref().filter(|_| row) {
            // The list has the keys again: the question's buttons had them.
            effects.push(focus(match window.tab {
                Tab::Own => LIST_STOP_ID,
                Tab::Start => TREE_STOP_ID,
            }));
        }
        effects
    }
}

#[cfg(test)]
#[path = "unsaved_tests.rs"]
mod tests;
