//! What the favorites column (`drive_bar::dock`) and the drive menu (Alt+F1, Alt+F2) list besides
//! the drives, each behind a setting that is off by default: `panels.favorites_places` adds the
//! standard folders above the drives (`places.rs`); `panels.favorites_sections` groups the column
//! as Favorites, Devices, Connections and Shares under plain names (`sections.rs`,
//! `sections_view.rs`). The column's rows are for the pointer, as the drive rows are; the drive
//! menu has the folders and the drives for the keyboard.
//!
//! The setting is read at the start and after it changed, and says what stands; the folders
//! themselves are looked up once, off the window's thread, at the first key or click after the
//! setting is on - the window reads no disk before then, as the preview column does not
//! (`viewer/dock.rs`). The lookup asks the system where the user's folders are and whether a
//! handful of paths exist.

use std::path::{Path, PathBuf};

use iced::Task;
use rc_db::Db;
use rc_engine::{
    PanelId,
    settings::{FAVORITES_PLACES_KEY, FAVORITES_SECTIONS_KEY, stored_bool},
};
use rc_vfs::BackendId;

use super::{
    DriveMessage,
    places::{self, Place},
};
use crate::{
    app::{App, Effect, Message},
    recover::LogPanic as _,
};

/// The switches of the content, as stored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Wanted {
    /// `panels.favorites_places`: the standard folders above the drives.
    pub places: bool,
    /// `panels.favorites_sections`: Favorites, Devices, Connections and Shares.
    pub sections: bool,
}

/// Where the lookup of the standard folders stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Folders {
    #[default]
    Unread,
    Reading,
    Read(Vec<Place>),
}

/// The content in this session.
#[derive(Debug, Clone, Default)]
pub struct Favorites {
    wanted: Wanted,
    /// A key or a click came since the start.
    armed: bool,
    folders: Folders,
}

impl Favorites {
    /// The standard folders listed now: none until they are read, or while the setting is off.
    pub fn places(&self) -> &[Place] {
        match &self.folders {
            Folders::Read(places) if self.wanted.places => places,
            _ => &[],
        }
    }

    /// Whether the column is in sections.
    pub fn sections(&self) -> bool {
        self.wanted.sections
    }
}

/// What the drive bar is told about the content.
#[derive(Debug, Clone)]
pub enum FavoritesMessage {
    /// The switches, read at the start and after one changed.
    Read(Wanted),
    /// The standard folders that exist.
    Places(Vec<Place>),
    /// A click on a standard folder of the column: the panel shows it.
    Go(PanelId, PathBuf),
}

/// Whether a changed setting is one of the switches.
pub fn concerns(key: &str) -> bool {
    key == FAVORITES_PLACES_KEY || key == FAVORITES_SECTIONS_KEY
}

/// The stored switches; off where nothing is stored.
pub async fn load(db: Db) -> Wanted {
    Wanted {
        places: stored_bool(&db, FAVORITES_PLACES_KEY).await,
        sections: stored_bool(&db, FAVORITES_SECTIONS_KEY).await,
    }
}

/// The standard folders of the user that exist, looked up off the window's thread.
async fn read_places() -> Vec<Place> {
    tokio::task::spawn_blocking(|| {
        let user = directories::UserDirs::new();
        let located = |name: &str| user.as_ref().and_then(|dirs| places::located(dirs, name));
        directories::BaseDirs::new()
            .map(|dirs| places::standard(dirs.home_dir(), located, |path| path.is_dir()))
            .unwrap_or_default()
    })
    .await
    .log_panic("app.favorites_places")
    .unwrap_or_default()
}

impl App {
    /// Reads the switches (the start, and after one changed).
    pub(in crate::app) fn favorites_task(&self) -> Task<Message> {
        let Some(db) = self.db.clone() else {
            return Task::none();
        };
        Task::perform(load(db), |wanted| {
            Message::Drive(DriveMessage::Favorites(FavoritesMessage::Read(wanted)))
        })
    }

    pub(super) fn on_favorites(&mut self, message: FavoritesMessage) -> Vec<Effect> {
        let favorites = &mut self.drive_bar.favorites;
        match message {
            FavoritesMessage::Read(wanted) => favorites.wanted = wanted,
            FavoritesMessage::Places(places) => favorites.folders = Folders::Read(places),
            FavoritesMessage::Go(panel, path) => return self.pick_place(panel, &path),
        }
        self.drive_menu_follows();
        Vec::new()
    }

    /// `panel` shows the standard folder `path`, as a pick of a drive shows the drive; the open
    /// drive menu closes.
    pub(super) fn pick_place(&mut self, panel: PanelId, path: &Path) -> Vec<Effect> {
        self.drive_bar.menu = None;
        let local = self.pane(panel).state.path.backend == BackendId::Local;
        let commands = places::show(panel, self.active, path, local, &self.drive_bar.drives);
        if commands.is_empty() {
            return Vec::new();
        }
        vec![Effect::Dispatch(panel, commands)]
    }

    /// Notes that a key or a click came (`input`), and starts the lookup of the standard folders
    /// the first time they are wanted: `true` then, once.
    pub(super) fn places_wanted(&mut self, input: bool) -> bool {
        let favorites = &mut self.drive_bar.favorites;
        favorites.armed |= input;
        let due =
            favorites.armed && favorites.wanted.places && favorites.folders == Folders::Unread;
        if due {
            favorites.folders = Folders::Reading;
        }
        due
    }

    /// [`App::places_wanted`] as the task that reads the folders, run after every message.
    pub(in crate::app) fn favorites_sync(&mut self, input: bool) -> Task<Message> {
        if !self.places_wanted(input) {
            return Task::none();
        }
        Task::perform(read_places(), |places| {
            Message::Drive(DriveMessage::Favorites(FavoritesMessage::Places(places)))
        })
    }
}

#[cfg(test)]
#[path = "favorites_tests.rs"]
mod tests;
