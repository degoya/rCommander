//! The window's changes not saved (RC-130-52, `app/unsaved.rs`): all the rules are one draft, so
//! only closing the window drops it.

use super::{AssocMsg, AssocWindow, focus, keys::Focus, view::MASK_FIELD};
use crate::app::{
    App, Effect,
    dialog_windows::DialogWindow,
    unsaved::{Editing, Question},
};

impl Editing for AssocWindow {
    type Msg = AssocMsg;
    const KIND: DialogWindow = DialogWindow::Associations;

    fn of(app: &App) -> Option<&Self> {
        app.associations.as_ref()
    }

    fn of_mut(app: &mut App) -> Option<&mut Self> {
        app.associations.as_mut()
    }

    fn question(&self) -> Option<&Question<AssocMsg>> {
        self.unsaved.as_ref()
    }

    fn question_mut(&mut self) -> &mut Option<Question<AssocMsg>> {
        &mut self.unsaved
    }

    fn loses(&self, step: Option<&AssocMsg>) -> bool {
        matches!(step, None | Some(AssocMsg::Close)) && self.changed()
    }

    fn changed(&self) -> bool {
        self.stored.differs(&self.content())
    }

    fn saving(&self) -> bool {
        self.stored.saving()
    }

    fn on_its_way(&self) -> bool {
        self.stored.on_its_way(&self.content())
    }

    fn uncover(&mut self) {}

    fn discard(&mut self) {
        *self = Self::new(self.stored.kept().clone());
    }

    fn back_to_form(&mut self) -> Vec<Effect> {
        self.focus = Focus::Ring;
        vec![focus(MASK_FIELD)]
    }

    fn save(app: &mut App) -> Vec<Effect> {
        app.save_associations()
    }

    fn run(app: &mut App, step: AssocMsg) -> Vec<Effect> {
        app.on_associations(step)
    }
}

#[cfg(test)]
#[path = "unsaved_tests.rs"]
mod tests;
