//! The box "Also folders" of the Num+ and Num- prompt (RC-130-92). It is the setting
//! `selection.include_folders`: it shows the stored value, read as the prompt opens and again when
//! it changes elsewhere, and what the person chose is stored with the Enter that selects by it.
//! Escape and an empty mask store nothing, and a box nobody touched never writes. Until the value
//! is read, or without a database, the box is greyed out, so it never shows a guess.

use iced::Task;
use rc_engine::{
    Command,
    settings::{SELECT_FOLDERS_KEY, stored_bool},
};

use crate::app::{App, Effect, Message};

/// The box of an open mask prompt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FoldersBox {
    /// The setting; `None` until it is read.
    stored: Option<bool>,
    /// What the person chose in this prompt.
    chosen: Option<bool>,
}

/// What happens to the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoldersMsg {
    /// The setting as stored now.
    Stored(bool),
    /// The person ticked it, or took the tick away.
    Set(bool),
}

impl FoldersBox {
    /// Whether the box is ticked.
    pub fn on(self) -> bool {
        self.chosen.or(self.stored).unwrap_or(false)
    }

    /// Whether the setting is read, so the box can be changed.
    pub fn known(self) -> bool {
        self.stored.is_some()
    }

    /// The command that stores the person's choice, when it differs from the setting.
    pub(super) fn store(self) -> Option<Command> {
        let on = self.chosen.filter(|on| self.stored != Some(*on))?;
        Some(Command::SetSetting {
            key: SELECT_FOLDERS_KEY.to_owned(),
            value: on.into(),
        })
    }
}

impl App {
    /// Reads the setting for the open prompt's box and the open settings dialog.
    pub(in crate::app) fn select_folders_task(&self) -> Task<Message> {
        let Some(db) = self.db.clone() else {
            return Task::none();
        };
        Task::perform(
            async move { stored_bool(&db, SELECT_FOLDERS_KEY).await },
            |on| Message::PromptFolders(FoldersMsg::Stored(on)),
        )
    }

    /// A message of the box.
    pub(in crate::app) fn prompt_folders(&mut self, message: FoldersMsg) -> Vec<Effect> {
        let folders = self.prompt.as_mut().map(|prompt| &mut prompt.folders);
        match message {
            FoldersMsg::Stored(on) => {
                if let Some(folders) = folders {
                    folders.stored = Some(on);
                }
                self.setting_stored_elsewhere(SELECT_FOLDERS_KEY, &on.into());
            }
            FoldersMsg::Set(on) => {
                if let Some(folders) = folders.filter(|folders| folders.known()) {
                    folders.chosen = Some(on);
                }
            }
        }
        Vec::new()
    }
}

#[cfg(test)]
#[path = "folders_tests.rs"]
mod tests;
