//! Ctrl+F12, the user-defined file filter (RC-100-92): a dialog with the mask - the newest kept
//! masks come back with ArrowUp and ArrowDown (`mru::MASKS`) - and the list of saved filters
//! under their names. A click or the arrows take a saved filter into the fields, a double click
//! shows its files at once; Save keeps the mask under the name typed (in place of a filter of
//! that name), Rename gives the chosen filter that name, Delete removes it. OK shows the panel's
//! files through the mask, folders always (`panel.file_filter`).
//!
//! The saved filters are the engine's (`filters.list|save|rename|delete`, a settings value);
//! each call runs off the window's thread and answers with the list as it is then.

use iced::{
    Task,
    widget::{Id, operation},
};
use rc_engine::{Chord, Command, Engine, FileFilter, Outcome, PanelId, SavedFilter};

use super::ToolsMsg;
use crate::app::{App, Effect, Message, dialog_windows::DialogWindow, field_walk, mru};

/// The mask's field: the keyboard starts here, its text selected.
pub const MASK_FIELD: &str = "rcommander.file_filter.mask";
/// The name a filter is saved or renamed under.
pub const NAME_FIELD: &str = "rcommander.file_filter.name";
/// The list of saved filters as one stop of the focus ring.
pub const LIST_STOP_ID: &str = "rcommander.file_filter.list";

/// The open dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFilterDialog {
    /// The panel whose files it filters.
    pub panel: PanelId,
    pub mask: String,
    /// The kept mask shown, by its place in the history; `None` while typed.
    recalled: Option<usize>,
    /// The saved filters, sorted by name, as the engine last answered.
    pub saved: Vec<SavedFilter>,
    /// The saved filter taken into the fields, by its place in [`FileFilterDialog::saved`].
    pub chosen: Option<usize>,
    pub name: String,
    /// The code of the last call's failure, shown below the list.
    pub note: Option<&'static str>,
}

impl FileFilterDialog {
    fn new(panel: PanelId, mask: String, recalled: Option<usize>) -> Self {
        Self {
            panel,
            mask,
            recalled,
            saved: Vec::new(),
            chosen: None,
            name: String::new(),
            note: None,
        }
    }

    /// The saved filter at `at` into the fields.
    fn choose(&mut self, at: usize) {
        if let Some(filter) = self.saved.get(at) {
            self.mask.clone_from(&filter.mask);
            self.name.clone_from(&filter.name);
            self.chosen = Some(at);
            self.recalled = None;
        }
    }

    /// A new list from the engine: the cursor stays on the filter of the name in the field.
    fn listed(&mut self, saved: Vec<SavedFilter>) {
        let name = self.name.trim().to_lowercase();
        self.chosen = saved
            .iter()
            .position(|filter| !name.is_empty() && filter.name.to_lowercase() == name);
        self.saved = saved;
        self.note = None;
    }

    /// The chosen saved filter's name.
    fn chosen_name(&self) -> Option<String> {
        let at = self.chosen?;
        self.saved.get(at).map(|filter| filter.name.clone())
    }

    /// The command of Save, Rename or Delete; `None` while it has nothing to work on - the engine
    /// checks the name and the mask.
    pub fn command(&self, message: &FilterMsg) -> Option<Command> {
        let name = self.name.trim().to_owned();
        match message {
            FilterMsg::Save => Some(Command::SaveFileFilter {
                name,
                mask: self.mask.clone(),
            }),
            FilterMsg::Rename => Some(Command::RenameFileFilter {
                name: self.chosen_name()?,
                new_name: name,
            }),
            FilterMsg::Delete => Some(Command::DeleteFileFilter {
                name: self.chosen_name()?,
            }),
            _ => None,
        }
    }

    /// The saved filters before and after the chosen one, for the arrows on the list.
    pub fn neighbours(&self) -> (Option<usize>, Option<usize>) {
        match self.chosen {
            Some(at) => (
                at.checked_sub(1),
                Some(at + 1).filter(|next| *next < self.saved.len()),
            ),
            None => (None, (!self.saved.is_empty()).then_some(0)),
        }
    }
}

/// What the dialog's controls say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterMsg {
    Mask(String),
    Name(String),
    /// A saved filter clicked, or reached by the arrows: into the fields.
    Choose(usize),
    /// A saved filter double-clicked: its files shown at once.
    Take(usize),
    Save,
    Rename,
    Delete,
    /// The saved filters after a call, or the code of its failure.
    Listed(Result<Vec<SavedFilter>, &'static str>),
    Ok,
    Cancel,
}

pub(super) fn wrap(message: FilterMsg) -> Message {
    Message::Tools(ToolsMsg::Filter(message))
}

/// `command` - `filters.list`, `.save`, `.rename` or `.delete` - on `engine`, and its answer: the
/// saved filters as they are then.
pub async fn call(engine: Engine, command: Command) -> FilterMsg {
    let listed = match engine.dispatch(command).await {
        Ok(Outcome::FileFilters { saved }) => Ok(saved),
        Ok(_) => Err("io"),
        Err(error) => Err(error.code()),
    };
    FilterMsg::Listed(listed)
}

/// Gives the field `id` the keyboard with its text selected, so typing replaces it.
fn focus(id: &'static str) -> Effect {
    let id = Id::new(id);
    Effect::Task(Task::batch([
        operation::focus(id.clone()),
        operation::select_all(id),
    ]))
}

impl App {
    /// Ctrl+F12: the dialog for `panel`, on the panel's mask in force, else the newest kept one.
    pub(in crate::app) fn open_file_filter(&mut self, panel: PanelId) -> Vec<Effect> {
        let (mask, recalled) = match &self.pane(panel).state.filter.files {
            FileFilter::Mask(mask) => (mask.clone(), None),
            FileFilter::All | FileFilter::Programs => match self.mask_history.first() {
                Some(mask) => (mask.clone(), Some(0)),
                None => ("*.*".to_owned(), None),
            },
        };
        self.tools.filter = Some(FileFilterDialog::new(panel, mask, recalled));
        let mut effects = self.dialog_window_front(DialogWindow::FileFilter);
        effects.push(focus(MASK_FIELD));
        effects.push(self.filter_call(Command::ListFileFilters));
        effects
    }

    /// `command` off the window's thread; the list it answers with comes back to the dialog.
    fn filter_call(&self, command: Command) -> Effect {
        Effect::Task(Task::perform(call(self.engine.clone(), command), wrap))
    }

    pub(super) fn on_file_filter(&mut self, message: FilterMsg) -> Vec<Effect> {
        if matches!(
            message,
            FilterMsg::Save | FilterMsg::Rename | FilterMsg::Delete
        ) {
            let filter = self.tools.filter.as_ref();
            let command = filter.and_then(|dialog| dialog.command(&message));
            return command
                .map(|command| self.filter_call(command))
                .into_iter()
                .collect();
        }
        let Some(dialog) = self.tools.filter.as_mut() else {
            return Vec::new();
        };
        match message {
            FilterMsg::Mask(mask) => {
                dialog.mask = mask;
                dialog.recalled = None;
            }
            FilterMsg::Name(name) => dialog.name = name,
            FilterMsg::Choose(at) => dialog.choose(at),
            FilterMsg::Take(at) => {
                dialog.choose(at);
                return self.apply_file_filter();
            }
            // Taken above.
            FilterMsg::Save | FilterMsg::Rename | FilterMsg::Delete => {}
            FilterMsg::Listed(Ok(saved)) => dialog.listed(saved),
            FilterMsg::Listed(Err(code)) => dialog.note = Some(code),
            FilterMsg::Ok => return self.apply_file_filter(),
            FilterMsg::Cancel => self.tools.filter = None,
        }
        Vec::new()
    }

    /// OK: the panel shows its files through the mask, which is kept among the last masks; the
    /// dialog closes. A blank mask only closes it.
    fn apply_file_filter(&mut self) -> Vec<Effect> {
        let Some(dialog) = self.tools.filter.take() else {
            return Vec::new();
        };
        let mask = dialog.mask.trim().to_owned();
        if mask.is_empty() {
            return Vec::new();
        }
        mru::MASKS.remember(&mut self.mask_history, &mask);
        let panel = dialog.panel;
        let filter = Command::SetFileFilter {
            panel: Some(panel),
            filter: Some(FileFilter::Mask(mask)),
        };
        let mut effects = vec![Effect::Dispatch(panel, vec![filter])];
        if let Some(db) = self.db.clone() {
            effects.push(Effect::Task(
                mru::MASKS.save_task(db, self.mask_history.clone()),
            ));
        }
        effects
    }

    /// ArrowUp (`by` 1, older) or ArrowDown (-1, newer): the next kept mask into the field.
    fn recall_filter_mask(&mut self, by: isize) -> Vec<Effect> {
        let Some(dialog) = self.tools.filter.as_mut() else {
            return Vec::new();
        };
        let next = match dialog.recalled {
            None if by > 0 => Some(0),
            None => None,
            Some(at) => at.checked_add_signed(by),
        };
        match next.and_then(|at| self.mask_history.get(at).map(|mask| (at, mask))) {
            Some((at, mask)) => {
                dialog.recalled = Some(at);
                dialog.mask.clone_from(mask);
                vec![focus(MASK_FIELD)]
            }
            None => Vec::new(),
        }
    }

    /// A key while the dialog is open: Tab walks its ring, Enter is OK, Escape Cancel, ArrowUp
    /// and ArrowDown bring back the kept masks.
    pub(in crate::app) fn file_filter_key(&mut self, chord: &Chord) -> Vec<Effect> {
        if let Some(effects) = field_walk::walk_key(chord) {
            return effects;
        }
        if !chord.is_plain() {
            return Vec::new();
        }
        match chord.key.as_str() {
            "Escape" => self.on_file_filter(FilterMsg::Cancel),
            "Enter" => self.on_file_filter(FilterMsg::Ok),
            "ArrowUp" => self.recall_filter_mask(1),
            "ArrowDown" => self.recall_filter_mask(-1),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
#[path = "file_filter_tests.rs"]
mod tests;
