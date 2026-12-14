//! The headings of the favorites column in sections: a short press folds the section under it, a
//! press held for [`HOLD`] lifts the heading, and it is dropped at the heading the pointer is
//! released over. The folds and the order are stored (`arrangement.rs`), so they come back with
//! the next start. `view.favorites_fold` and `view.favorites_move` make the same changes for a
//! section named, and `panels.favorites_sections` off leaves the column as the drive menu lists
//! it, whatever they say.
//!
//! The stored folds and order are read once, off the window's thread, after the first key or
//! click, when the sections are on and the column is shown, or when a fold/move command first
//! needs them. A change made before it has come is shown at once and replayed on the stored one
//! when it arrives, a drop as the section it landed after (downward) or before (upward) the
//! target; a read that failed is not taken for an empty arrangement, nothing is written over what
//! could not be read, and the next change reads it again.

use std::time::Duration;

use iced::{Event, Subscription, Task, event, mouse, window};
use rc_db::Db;
use rc_engine::FavoritesSection;

use super::{
    DriveMessage,
    arrangement::{self, Arrangement, Change, SectionId, save},
    favorites::{Favorites, FavoritesMessage},
};
use crate::app::{App, Effect, Message};

/// How long a heading is held before it can be dragged; a click is shorter.
pub const HOLD: Duration = Duration::from_millis(400);

/// What the pointer is doing to a heading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Grab {
    #[default]
    Idle,
    /// Pressed; `turn` tells the press from an older one whose timer is still running.
    Pressed { id: SectionId, turn: u64 },
    /// Held long enough to move.
    Dragging { id: SectionId },
}

/// How a heading draws while one is dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Plain,
    /// The heading being dragged.
    Lifted,
    /// The heading under the pointer, whose place the dragged one takes.
    Target,
}

/// Where the read of the stored arrangement stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Memory {
    #[default]
    Unread,
    Reading,
    Read,
    /// The read failed: nothing is written until a later read succeeds.
    Failed,
}

fn message(message: FavoritesMessage) -> Message {
    Message::Drive(DriveMessage::Favorites(message))
}

/// Writes `arrangement`; a failure is logged, the column stays as it is.
async fn store(db: Db, arrangement: Arrangement) {
    if let Err(error) = save(&db, &arrangement).await {
        tracing::warn!(%error, "the favorites column's sections were not stored");
    }
}

/// The events that end a hold: the release, the pointer leaving or the window losing focus.
fn head_event(event: Event, _status: event::Status, _window: window::Id) -> Option<Message> {
    match event {
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
            Some(message(FavoritesMessage::HeadReleased))
        }
        Event::Mouse(mouse::Event::CursorLeft) | Event::Window(window::Event::Unfocused) => {
            Some(message(FavoritesMessage::HeadCancel))
        }
        _ => None,
    }
}

impl Favorites {
    /// How the heading of `id` draws.
    pub fn mark(&self, id: SectionId) -> Mark {
        match self.grab {
            Grab::Dragging { id: lifted } if lifted == id => Mark::Lifted,
            Grab::Dragging { .. } if self.over == Some(id) => Mark::Target,
            _ => Mark::Plain,
        }
    }
}

impl App {
    /// A heading pressed: it folds on release, or lifts when held.
    pub(super) fn head_press(&mut self, id: SectionId) -> Vec<Effect> {
        let favorites = &mut self.drive_bar.favorites;
        favorites.turns += 1;
        let turn = favorites.turns;
        favorites.over = Some(id);
        favorites.grab = Grab::Pressed { id, turn };
        let held = Task::perform(tokio::time::sleep(HOLD), move |()| {
            message(FavoritesMessage::HeadHeld(id, turn))
        });
        vec![Effect::Task(held)]
    }

    /// The hold of a press ran out: the heading lifts if it is still held.
    pub(super) fn head_held(&mut self, id: SectionId, turn: u64) {
        let favorites = &mut self.drive_bar.favorites;
        if favorites.grab == (Grab::Pressed { id, turn }) {
            favorites.grab = Grab::Dragging { id };
        }
    }

    /// The button came up: a click on its own heading folds it, a drag drops it.
    pub(super) fn head_released(&mut self) -> Vec<Effect> {
        let favorites = &mut self.drive_bar.favorites;
        let change = match std::mem::take(&mut favorites.grab) {
            Grab::Pressed { id, .. } if favorites.over == Some(id) => Some(Change::Fold(id, None)),
            Grab::Dragging { id } => favorites.over.map(|target| Change::Drop(id, target)),
            Grab::Idle | Grab::Pressed { .. } => None,
        };
        change.map_or_else(Vec::new, |change| self.arrange(change))
    }

    /// `view.favorites_fold`: `section` folded, unfolded or turned over as a click does, while
    /// the column is in sections.
    pub(in crate::app) fn fold_section(
        &mut self,
        section: FavoritesSection,
        folded: Option<bool>,
    ) -> Vec<Effect> {
        self.arrange(Change::Fold(section.into(), folded))
    }

    /// `view.favorites_move`: `section` put before `before`, or last, while the column is in
    /// sections.
    pub(in crate::app) fn move_section(
        &mut self,
        section: FavoritesSection,
        before: Option<FavoritesSection>,
    ) -> Vec<Effect> {
        let id = section.into();
        self.arrange(match before {
            Some(target) => Change::Before(id, target.into()),
            None => Change::End(id),
        })
    }

    /// `change` made to the arrangement on screen while the column is in sections, and stored;
    /// before the stored one has come it waits to be made again on it, and asks for it.
    fn arrange(&mut self, change: Change) -> Vec<Effect> {
        let favorites = &mut self.drive_bar.favorites;
        if !favorites.sections() {
            return Vec::new();
        }
        // A turn-over is what the screen shows being turned over, whatever is stored.
        let change = match change {
            Change::Fold(id, None) => Change::Fold(id, Some(favorites.arrangement.is_open(id))),
            other => other,
        };
        let change = favorites.arrangement.located(change);
        let changed = favorites.arrangement.apply(change);
        let Some(db) = self.db.clone() else {
            return Vec::new();
        };
        match favorites.memory {
            Memory::Read if changed => self.store_now(),
            Memory::Read | Memory::Reading => {
                if favorites.memory == Memory::Reading {
                    favorites.pending.push(change);
                }
                Vec::new()
            }
            Memory::Unread | Memory::Failed => {
                favorites.pending.push(change);
                favorites.memory = Memory::Reading;
                vec![Effect::Task(Self::read_task(db))]
            }
        }
    }

    /// Writes the arrangement now, or after the write under way: writes never overlap, so the
    /// last arrangement is the one that stays.
    fn store_now(&mut self) -> Vec<Effect> {
        let Some(write) = self.write_now() else {
            return Vec::new();
        };
        let stored = Task::perform(write, |()| message(FavoritesMessage::Stored));
        vec![Effect::Task(stored)]
    }

    /// The write of the arrangement on screen; `None` where there is no database, or while a
    /// write is under way (the next one follows it).
    fn write_now(&mut self) -> Option<impl Future<Output = ()> + use<>> {
        let (Some(db), favorites) = (self.db.clone(), &mut self.drive_bar.favorites) else {
            return None;
        };
        if favorites.writing {
            favorites.dirty = true;
            return None;
        }
        favorites.writing = true;
        Some(store(db, favorites.arrangement.clone()))
    }

    /// A write ended; the arrangement changed meanwhile is written next.
    pub(super) fn on_stored(&mut self) -> Vec<Effect> {
        let favorites = &mut self.drive_bar.favorites;
        favorites.writing = false;
        if std::mem::take(&mut favorites.dirty) {
            return self.store_now();
        }
        Vec::new()
    }

    /// The stored arrangement has been read (`None`: it could not be); the changes made since
    /// the read began are made again on it.
    pub(super) fn on_arranged(&mut self, read: Option<Arrangement>) -> Vec<Effect> {
        let favorites = &mut self.drive_bar.favorites;
        let Some(mut arrangement) = read else {
            favorites.memory = Memory::Failed;
            return Vec::new();
        };
        let pending = std::mem::take(&mut favorites.pending);
        for change in &pending {
            arrangement.apply(*change);
        }
        favorites.arrangement = arrangement;
        favorites.memory = Memory::Read;
        if pending.is_empty() {
            return Vec::new();
        }
        self.store_now()
    }

    /// The read of the stored arrangement.
    pub(super) fn read_task(db: Db) -> Task<Message> {
        Task::perform(async move { arrangement::load(&db).await }, |read| {
            message(FavoritesMessage::Arranged(read))
        })
    }

    /// The button's release, the pointer leaving the window or the window losing focus, listened
    /// for only while a heading is held.
    pub(in crate::app) fn head_release(&self) -> Subscription<Message> {
        if self.drive_bar.favorites.grab == Grab::Idle {
            return Subscription::none();
        }
        event::listen_with(head_event)
    }
}

#[cfg(test)]
#[path = "reorder_tests.rs"]
mod tests;
