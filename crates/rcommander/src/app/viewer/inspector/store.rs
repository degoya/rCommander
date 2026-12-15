//! The inspector's folds in the settings database, under one value ([`KEY`]), as the favorites
//! column keeps its sections: they come back with the next start. The value is read once, with
//! the columns' switches; a fold made before it has come waits for it. A value that could not be
//! read is never written over, and one that does not decode counts as no folds, with one warning
//! in the log. Writes never overlap, so the last folds are the ones that stay.

use iced::Task;
use rc_db::{Db, DbError};
use rc_engine::InspectorSection;
use serde::{Deserialize, Serialize};

use super::{Folds, SECTIONS};
use crate::app::viewer::{ViewerMessage, wrap};
use crate::app::{App, Effect, Message};

/// The key the folds are stored under.
pub const KEY: &str = "dock.preview_inspector";

/// What happens to the inspector from the window's side: a click, the stored folds read, a write
/// done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorMsg {
    /// A click on a section's heading.
    Fold(InspectorSection),
    /// The stored folds read; `None` where the database could not be read.
    Read(Option<Folds>),
    /// A write of the folds ended.
    Stored,
}

/// Where the read of the stored folds stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Memory {
    #[default]
    Unread,
    Read,
    /// The read failed: nothing is written until a later read succeeds.
    Failed,
}

/// What the window knows about the stored folds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Store {
    memory: Memory,
    /// A fold was made on the screen, so it is what the next write stores.
    changed: bool,
    writing: bool,
    dirty: bool,
}

/// The stored text: the names of the folded sections.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    folded: Vec<String>,
}

fn name(section: InspectorSection) -> &'static str {
    match section {
        InspectorSection::General => "general",
        InspectorSection::Permissions => "permissions",
    }
}

impl Folds {
    fn stored(self) -> Stored {
        Stored {
            folded: SECTIONS
                .into_iter()
                .filter(|section| self.folded(*section))
                .map(|section| name(section).to_owned())
                .collect(),
        }
    }

    /// The folds a stored value names; a name that is none of the sections is passed over.
    fn parse(stored: &Stored) -> Self {
        let mut folds = Self::default();
        for section in SECTIONS {
            let folded = stored.folded.iter().any(|one| one == name(section));
            folds.set(Some(section), Some(folded), &[]);
        }
        folds
    }
}

/// The stored folds; none folded where nothing usable is stored, and `None` where the database
/// could not be read: that is not an empty value.
pub async fn load(db: &Db) -> Option<Folds> {
    match db.get::<Stored>(KEY).await {
        Ok(stored) => Some(stored.as_ref().map_or_else(Folds::default, Folds::parse)),
        Err(error @ DbError::Json { .. }) => {
            tracing::warn!(%error, "the stored inspector folds are unusable and will be replaced");
            Some(Folds::default())
        }
        Err(error) => {
            tracing::warn!(%error, "the stored inspector folds could not be read");
            None
        }
    }
}

/// Stores `folds`.
///
/// # Errors
///
/// The database write fails.
pub async fn save(db: &Db, folds: Folds) -> rc_db::Result<()> {
    db.set(KEY, &folds.stored()).await
}

fn message(message: InspectorMsg) -> Message {
    wrap(ViewerMessage::Inspector(message))
}

impl App {
    /// The read of the stored folds.
    pub(in crate::app) fn folds_task(&self) -> Task<Message> {
        let Some(db) = self.db.clone() else {
            return Task::none();
        };
        Task::perform(async move { load(&db).await }, |read| {
            message(InspectorMsg::Read(read))
        })
    }

    /// A message of the inspector.
    pub(in crate::app) fn inspector_message(&mut self, msg: InspectorMsg) -> Vec<Effect> {
        match msg {
            InspectorMsg::Fold(section) => self.fold_click(section),
            InspectorMsg::Read(read) => self.folds_read(read),
            InspectorMsg::Stored => {
                let store = &mut self.viewers.dock.store;
                store.writing = false;
                if std::mem::take(&mut store.dirty) {
                    return self.write_folds();
                }
                Vec::new()
            }
        }
    }

    /// The folds on the screen changed: stored at once where the stored value has been read, or
    /// once it has; read again first where the last read failed.
    pub(super) fn folds_changed(&mut self) -> Vec<Effect> {
        let store = &mut self.viewers.dock.store;
        store.changed = true;
        match store.memory {
            Memory::Read => self.write_folds(),
            Memory::Unread => Vec::new(),
            Memory::Failed => {
                store.memory = Memory::Unread;
                vec![Effect::Task(self.folds_task())]
            }
        }
    }

    /// The stored folds have been read (`None`: they could not be): they are the folds on the
    /// screen, unless one was made meanwhile - that one is stored.
    fn folds_read(&mut self, read: Option<Folds>) -> Vec<Effect> {
        let dock = &mut self.viewers.dock;
        let Some(stored) = read else {
            dock.store.memory = Memory::Failed;
            return Vec::new();
        };
        dock.store.memory = Memory::Read;
        if !dock.store.changed {
            dock.folds = stored;
            return Vec::new();
        }
        self.write_folds()
    }

    /// Writes the folds on the screen now, or after the write under way.
    fn write_folds(&mut self) -> Vec<Effect> {
        let Some(db) = self.db.clone() else {
            return Vec::new();
        };
        let dock = &mut self.viewers.dock;
        if dock.store.writing {
            dock.store.dirty = true;
            return Vec::new();
        }
        dock.store.writing = true;
        let folds = dock.folds;
        let write = async move {
            if let Err(error) = save(&db, folds).await {
                tracing::warn!(%error, "the inspector's folds were not stored");
            }
        };
        let stored = Task::perform(write, |()| message(InspectorMsg::Stored));
        vec![Effect::Task(stored)]
    }
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
