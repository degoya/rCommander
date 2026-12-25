//! The Saved searches tab of the find-files dialog (RC-130-75), Total Commander's Load/Save: the
//! list of the searches kept under names, and the name with Save and Delete.
//!
//! A click or the arrows take a saved search into the fields of the other two tabs; it never
//! starts by itself. Without start folders of its own it starts in the panel's folder. One the
//! dialog cannot show whole (`restore.rs`) is not taken, and Start does nothing until the person
//! turns to something else, which lets go of its mark and its name too: the fields still hold
//! another search. Save keeps what the fields say;
//! a name in use is asked about first, in the place of the button row. Delete removes the search
//! chosen.
//!
//! The saved searches are the engine's (`searches.list|save|delete`, a settings value); each call
//! runs off the window's thread and answers with the list as it is then.

use iced::Task;
use rc_engine::{Chord, Command, Engine, Outcome, search::SavedSearch};

use super::{Form, PluginOffer, SearchDialog, SearchMsg, Tab};
use crate::{
    app::{App, Effect, Message, cmdline, field_walk::KeyAction, scroll},
    i18n::{error_text, t},
};

/// The list of saved searches as one stop of the focus ring.
pub const LIST_STOP_ID: &str = "rcommander.search.saved";

/// The part of the list that scrolls.
pub const SCROLL_ID: &str = "rcommander.search.saved.scroll";

/// The refusal that is a question here.
const TAKEN: &str = "saved_search_exists";

/// What the line under the tab says about the saved searches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// In the fields.
    Taken(String),
    /// Kept under this name.
    Kept(String),
    /// In the fields, but no plugin offers the field it asks for.
    PluginMissing,
    /// Not in the fields: the dialog cannot show one of its conditions.
    Unshown,
    /// The code of a call's failure.
    Failed(&'static str),
}

impl Note {
    pub fn text(&self) -> String {
        match self {
            Self::Taken(name) => t!("search.saved_taken", name = name),
            Self::Kept(name) => t!("search.saved_kept", name = name),
            Self::PluginMissing => error_text("search_field_unknown"),
            Self::Unshown => t!("search.saved_unshown").to_owned(),
            Self::Failed(code) => error_text(code),
        }
    }

    pub fn is_error(&self) -> bool {
        !matches!(self, Self::Taken(_) | Self::Kept(_))
    }
}

/// What the tab holds.
#[derive(Debug, Default)]
pub struct SavedTab {
    /// Sorted by name, as the engine last answered.
    pub list: Vec<SavedSearch>,
    /// The one with the cursor, by its place in the list.
    pub chosen: Option<usize>,
    pub name: String,
    /// "Save the start folders too".
    pub folders: bool,
    pub note: Option<Note>,
    /// The search whose name is in use, while the person is asked.
    pub ask: Option<Box<SavedSearch>>,
}

impl SavedTab {
    /// Whether the search chosen is one the fields do not show.
    pub fn unshown(&self) -> bool {
        self.note == Some(Note::Unshown)
    }

    /// No search is chosen: the fields are the person's own.
    pub(super) fn forget(&mut self) {
        self.chosen = None;
        self.name.clear();
        self.folders = false;
        self.note = None;
    }

    /// `note` in place of the one before. A search the fields do not show is chosen only as long
    /// as its note says so: with the note its mark and its name go, so that neither Start nor
    /// Save takes the fields for it.
    fn say(&mut self, note: Option<Note>) {
        if self.unshown() {
            self.forget();
        }
        self.note = note;
    }

    /// The saved searches before and after the chosen one, for the arrows on the list.
    pub fn neighbours(&self) -> (Option<usize>, Option<usize>) {
        match self.chosen {
            Some(at) => (
                at.checked_sub(1),
                Some(at + 1).filter(|next| *next < self.list.len()),
            ),
            None => (None, (!self.list.is_empty()).then_some(0)),
        }
    }

    /// A new list from the engine: the cursor goes to the search `kept`, just saved, or stays on
    /// the one it was on, if that is still there.
    fn listed(&mut self, list: Vec<SavedSearch>, kept: Option<&str>) {
        let on = self.chosen.and_then(|at| self.list.get(at));
        let name = kept
            .or(on.map(|search| search.name.as_str()))
            .map(str::to_lowercase);
        self.chosen = name.and_then(|name| {
            list.iter()
                .position(|search| search.name.to_lowercase() == name)
        });
        self.list = list;
        // A note about the search chosen ends with it.
        if self.chosen.is_none() && matches!(self.note, Some(Note::Taken(_) | Note::Unshown)) {
            self.say(None);
        }
    }
}

/// The saved searches as the engine answers them, or the code of a failure.
type Answer = Result<Vec<SavedSearch>, &'static str>;

/// What the tab's controls and its question say.
#[derive(Debug, Clone, PartialEq)]
pub enum SavedMsg {
    Name(String),
    Folders(bool),
    /// A saved search clicked: into the fields.
    Choose(usize),
    /// One reached by the arrows: the same, and the list scrolls to it.
    Walk(usize),
    Save,
    Delete,
    /// The saved searches after a call, or the code of its failure.
    Listed(Answer),
    /// The same after a Save of this search.
    Stored(Box<SavedSearch>, Answer),
    /// The answer to the question: replace the search of that name, or not.
    Replace(bool),
}

pub(super) fn wrap(message: SavedMsg) -> Message {
    Message::Search(SearchMsg::Saved(message))
}

/// `command` - `searches.list`, `.save` or `.delete` - on `engine`, and its answer: the saved
/// searches as they are then.
pub async fn call(engine: Engine, command: Command) -> SavedMsg {
    let kept = match &command {
        Command::SaveSearch { search, .. } => Some(Box::new(search.clone())),
        _ => None,
    };
    let answer = match engine.dispatch(command).await {
        Ok(Outcome::SavedSearches { saved }) => Ok(saved),
        Ok(_) => Err("io"),
        Err(error) => Err(error.code()),
    };
    match kept {
        Some(search) => SavedMsg::Stored(search, answer),
        None => SavedMsg::Listed(answer),
    }
}

impl SearchDialog {
    /// Whether `message` is for the dialog now: while the question is open only its answer and
    /// what arrives by itself. What changes the fields ends the note about them.
    pub(super) fn takes(&mut self, message: &SearchMsg) -> bool {
        let arrives = matches!(
            message,
            SearchMsg::Saved(SavedMsg::Listed(_) | SavedMsg::Stored(..) | SavedMsg::Replace(_))
                | SearchMsg::Updates(..)
                | SearchMsg::Fields(_)
                | SearchMsg::History(_)
                | SearchMsg::Setup(_)
                | SearchMsg::Viewport(_)
        );
        if self.saved.ask.is_some() {
            return arrives;
        }
        if matches!(
            message,
            SearchMsg::Tab(_)
                | SearchMsg::Text(..)
                | SearchMsg::Flag(..)
                | SearchMsg::Attribute(..)
                | SearchMsg::Kind(_)
                | SearchMsg::PluginField(_)
                | SearchMsg::PluginCompare(_)
                | SearchMsg::Recall(_)
        ) {
            self.saved.say(None);
        }
        true
    }

    /// The plugins' fields came: a saved search's condition is shown as the plugin names it.
    pub(super) fn read_fields(&mut self, offers: Vec<PluginOffer>) {
        self.form.read_plugin(&offers);
        self.fields = Some(offers);
        if matches!(self.saved.note, Some(Note::Taken(_))) && self.plugin_missing() {
            self.saved.note = Some(Note::PluginMissing);
        }
    }

    /// Whether the plugins' fields are read and the one asked for is none of them.
    pub fn plugin_missing(&self) -> bool {
        match (&self.form.plugin, &self.fields) {
            (Some(chosen), Some(offers)) => !offers.iter().any(|offer| offer.name == chosen.name),
            _ => false,
        }
    }

    /// The saved search at `at` into the fields, in `folder` when it names no start folders.
    fn choose(&mut self, at: usize, folder: String) {
        let Some(search) = self.saved.list.get(at) else {
            return;
        };
        let name = search.name.clone();
        let form = Form::restored(search, folder, self.fields.as_deref());
        self.saved.folders = !search.paths.is_empty();
        self.saved.chosen = Some(at);
        self.saved.name.clone_from(&name);
        let Some(form) = form else {
            self.saved.note = Some(Note::Unshown);
            return;
        };
        self.form = form;
        self.invalid = None;
        // The settings' defaults are for a form nobody filled.
        self.configured = true;
        self.saved.note = Some(if self.plugin_missing() {
            Note::PluginMissing
        } else {
            Note::Taken(name)
        });
    }

    /// The command of Save, or of Delete on the search chosen; `None` with nothing to work on. A
    /// field that does not read is named as Start names it, and fields that do not show the search
    /// chosen are not saved under its name.
    fn saved_command(&mut self, message: &SavedMsg) -> Option<Command> {
        match message {
            SavedMsg::Save if self.saved.unshown() => None,
            SavedMsg::Save => match self.form.to_saved(&self.saved.name, self.saved.folders) {
                Ok(search) => {
                    self.invalid = None;
                    Some(Command::SaveSearch {
                        search,
                        replace: false,
                    })
                }
                Err(field) => {
                    self.invalid = Some(field);
                    None
                }
            },
            SavedMsg::Delete => {
                let search = self.saved.list.get(self.saved.chosen?)?;
                Some(Command::DeleteSavedSearch {
                    name: search.name.clone(),
                })
            }
            _ => None,
        }
    }
}

impl App {
    /// What a tab reads each time it is shown: the plugins' fields, the saved searches.
    pub(super) fn tab_shown(&self, tab: Tab) -> Vec<Effect> {
        match tab {
            Tab::General => Vec::new(),
            Tab::Advanced => self.search_fields(),
            Tab::Saved => {
                let mut effects = self.search_fields();
                effects.push(self.saved_call(Command::ListSavedSearches));
                effects
            }
        }
    }

    /// `command` off the window's thread; the list it answers with comes back to the dialog.
    fn saved_call(&self, command: Command) -> Effect {
        Effect::Task(Task::perform(call(self.engine.clone(), command), wrap))
    }

    pub(super) fn on_saved_search(&mut self, message: SavedMsg) -> Vec<Effect> {
        let Some(dialog) = self.search.as_mut() else {
            return Vec::new();
        };
        match message {
            SavedMsg::Name(name) => dialog.saved.name = name,
            SavedMsg::Folders(on) => dialog.saved.folders = on,
            SavedMsg::Choose(at) => {
                let location = &self.panes[dialog.panel.index()].state.path;
                dialog.choose(at, location.path.display().to_string());
            }
            SavedMsg::Walk(at) => {
                let mut effects = self.on_saved_search(SavedMsg::Choose(at));
                effects.extend(self.saved_in_view());
                return effects;
            }
            SavedMsg::Save | SavedMsg::Delete => {
                return dialog
                    .saved_command(&message)
                    .map(|command| self.saved_call(command))
                    .into_iter()
                    .collect();
            }
            SavedMsg::Listed(Ok(list)) => dialog.saved.listed(list, None),
            SavedMsg::Stored(search, Ok(list)) => {
                // The person may have turned to another search or name since.
                let named = dialog.saved.name.trim().to_lowercase() == search.name.to_lowercase();
                dialog
                    .saved
                    .listed(list, named.then_some(search.name.as_str()));
                if named {
                    dialog.saved.note = Some(Note::Kept(search.name));
                    return self.saved_in_view();
                }
            }
            SavedMsg::Stored(search, Err(TAKEN)) if dialog.open => {
                dialog.saved.ask = Some(search);
                // The keys are the question's from now on, not the name field's.
                return vec![cmdline::unfocus_field()];
            }
            SavedMsg::Listed(Err(code)) | SavedMsg::Stored(_, Err(code)) => {
                dialog.saved.say(Some(Note::Failed(code)));
            }
            SavedMsg::Replace(yes) => {
                if let Some(search) = dialog.saved.ask.take().filter(|_| yes) {
                    return vec![self.saved_call(Command::SaveSearch {
                        search: *search,
                        replace: true,
                    })];
                }
            }
        }
        Vec::new()
    }

    /// The list scrolled to the search chosen.
    fn saved_in_view(&self) -> Vec<Effect> {
        let saved = self.search.as_ref().map(|dialog| &dialog.saved);
        saved
            .and_then(|saved| Some((saved.chosen?, saved.list.len())))
            .map(|(at, count)| scroll::keep_in_view(SCROLL_ID, at, count))
            .into_iter()
            .collect()
    }

    /// The dialog's keys and clicks while the question is open; `None` for any other message.
    pub(super) fn replace_keys(&mut self, message: &Message) -> Option<Vec<Effect>> {
        Some(match KeyAction::of(message, replace_key)? {
            KeyAction::Run(yes) => self.on_saved_search(SavedMsg::Replace(yes)),
            KeyAction::Walk(back) => vec![Effect::WalkFields { back, then: None }],
            KeyAction::Nothing | KeyAction::Follow => Vec::new(),
        })
    }
}

/// Escape cancels - F10 and the X send it too -, Tab walks the two buttons, and Enter is the
/// button's that has the ring: a search is replaced only by its button.
fn replace_key(chord: &Chord, captured: bool) -> KeyAction<bool> {
    if chord.key == "Escape" && chord.is_plain() {
        return KeyAction::Run(false);
    }
    KeyAction::ring(chord, captured).unwrap_or(KeyAction::Nothing)
}

#[cfg(test)]
#[path = "saved_tests.rs"]
mod tests;
