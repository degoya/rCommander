//! The window's changes not saved (RC-130-52, `app/unsaved.rs`): the bar's name and all its items
//! are one draft, so going from button to button loses nothing; another bar, a new one, an import
//! - which shows the bar it made - and closing the window drop it.

use iced::widget::{Id, operation};
use rc_engine::BarItem;

use super::{BarWindow, Content, NAME_FIELD, WinMsg};
use crate::app::{
    App, Effect,
    dialog_windows::DialogWindow,
    unsaved::{Editing, Question},
};

impl BarWindow {
    /// What a save stores; a symbol without a file is none, as the engine reads it.
    pub(super) fn content(&self) -> Content {
        let mut items = self.items.clone();
        for item in &mut items {
            if let BarItem::Button(button) = item
                && button
                    .icon
                    .as_ref()
                    .is_some_and(|icon| icon.path.trim().is_empty())
            {
                button.icon = None;
            }
        }
        (self.name.clone(), items)
    }
}

impl Editing for BarWindow {
    type Msg = WinMsg;
    const KIND: DialogWindow = DialogWindow::ButtonBar;

    fn of(app: &App) -> Option<&Self> {
        app.button_bar.window.as_ref()
    }

    fn of_mut(app: &mut App) -> Option<&mut Self> {
        app.button_bar.window.as_mut()
    }

    fn question(&self) -> Option<&Question<WinMsg>> {
        self.unsaved.as_ref()
    }

    fn question_mut(&mut self) -> &mut Option<Question<WinMsg>> {
        &mut self.unsaved
    }

    fn loses(&self, step: Option<&WinMsg>) -> bool {
        let drops = match step {
            None | Some(WinMsg::Close | WinMsg::NewBar) => true,
            Some(WinMsg::Bar(id)) => self.bar != Some(*id),
            Some(WinMsg::ImportRun) => self
                .import
                .as_ref()
                .is_some_and(|import| import.preview.is_some()),
            Some(_) => false,
        };
        drops && self.changed()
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

    fn uncover(&mut self) {
        self.picker = None;
        self.asking = false;
    }

    /// The import page stays: the import may be what waits.
    fn discard(&mut self) {
        let (name, items) = self.stored.kept().clone();
        *self = Self {
            bar: self.bar,
            cursor: self.cursor.filter(|at| *at < items.len()),
            import: self.import.take(),
            stored: super::Stored::new((name.clone(), items.clone())),
            name,
            items,
            ..Self::default()
        };
    }

    fn back_to_form(&mut self) -> Vec<Effect> {
        vec![Effect::Task(operation::focus(Id::new(NAME_FIELD)))]
    }

    fn save(app: &mut App) -> Vec<Effect> {
        app.save_bar()
    }

    fn run(app: &mut App, step: WinMsg) -> Vec<Effect> {
        let bar = matches!(step, WinMsg::Bar(_) | WinMsg::NewBar);
        let mut effects = app.on_bar_window(step);
        if let Some(window) = app.button_bar.window.as_mut().filter(|_| bar) {
            effects.extend(window.back_to_form());
        }
        effects
    }
}

#[cfg(test)]
#[path = "unsaved_tests.rs"]
mod tests;
