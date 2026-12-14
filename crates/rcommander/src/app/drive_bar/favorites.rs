//! What the favorites column (`drive_bar::dock`) and the drive menu (Alt+F1, Alt+F2) list besides
//! the drives, each behind a setting that is off by default: `panels.favorites_places` adds the
//! standard folders above the drives (`places.rs`); `panels.favorites_sections` groups the column
//! as Favorites, Devices, Connections and Shares under plain names (`sections.rs`,
//! `sections_view.rs`). The column's rows are for the pointer, as the drive rows are; the drive
//! menu has the folders and the drives for the keyboard. A share there has a disconnect button:
//! the drive menu's disconnect dialog on Windows, the command without the dialog elsewhere
//! (`share_button.rs`).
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
    Command, PanelId,
    settings::{FAVORITES_PLACES_KEY, FAVORITES_SECTIONS_KEY, stored_bool},
};
use rc_vfs::BackendId;

use super::{
    DriveMessage,
    arrangement::{Arrangement, SectionId},
    places::{self, Place},
    reorder::{Grab, Memory},
    share_button::Press,
};
use crate::{
    app::{App, Effect, Message},
    i18n,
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
    /// The shares whose eject runs, until it answers.
    ejecting: Vec<String>,
    /// The folded sections and the order of the sections.
    pub(super) arrangement: Arrangement,
    /// Where the read of the stored arrangement stands, and the changes made meanwhile.
    pub(super) memory: Memory,
    pub(super) pending: Vec<super::arrangement::Change>,
    /// A write of the arrangement is under way, and the arrangement changed during it.
    pub(super) writing: bool,
    pub(super) dirty: bool,
    /// A heading held down, and the heading the pointer is over.
    pub(super) grab: Grab,
    pub(super) over: Option<SectionId>,
    /// The presses so far, for telling one's hold timer from an older one's.
    pub(super) turns: u64,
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
    /// The disconnect button of a share, the network drive with this id: on Windows its dialog
    /// opens, elsewhere the drive is disconnected (`share_button.rs`).
    Eject(String),
    /// The eject of share `id`, run for `panel`, is over; `Err` is the code of its failure.
    Ejected {
        id: String,
        panel: PanelId,
        result: Result<(), &'static str>,
    },
    /// The stored folds and order of the sections; `None` when they could not be read.
    Arranged(Option<Arrangement>),
    /// A heading pressed: it folds on release, or lifts when held.
    HeadPress(SectionId),
    /// A heading held for [`HOLD`](super::reorder::HOLD); the second is the press' turn.
    HeadHeld(SectionId, u64),
    /// The pointer came over or left a heading.
    HeadOver(SectionId),
    HeadLeft(SectionId),
    /// The button came up while a heading was held.
    HeadReleased,
    /// The pointer left the window, or the window lost focus, with a heading held: the move is
    /// dropped.
    HeadCancel,
    /// The folds and the order were written.
    Stored,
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

/// The answer of the eject of share `id`, pressed while `panel` was active, as a message.
fn ejected_as(
    id: String,
    panel: PanelId,
) -> impl FnOnce(Result<(), &'static str>) -> Message + Send + 'static {
    move |result| {
        Message::Drive(DriveMessage::Favorites(FavoritesMessage::Ejected {
            id,
            panel,
            result,
        }))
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
            FavoritesMessage::Eject(id) => return self.share_pressed(id, Press::here()),
            FavoritesMessage::Ejected { id, panel, result } => {
                favorites.ejecting.retain(|ejecting| *ejecting != id);
                if let Err(code) = result {
                    self.pane_mut(panel).error = Some(i18n::error_text(code));
                }
                return Vec::new();
            }
            FavoritesMessage::Arranged(read) => return self.on_arranged(read),
            FavoritesMessage::HeadPress(id) => return self.head_press(id),
            FavoritesMessage::HeadHeld(id, turn) => self.head_held(id, turn),
            FavoritesMessage::HeadOver(id) => favorites.over = Some(id),
            FavoritesMessage::HeadLeft(id) => {
                if favorites.over == Some(id) {
                    favorites.over = None;
                }
            }
            FavoritesMessage::HeadReleased => return self.head_released(),
            FavoritesMessage::HeadCancel => {
                favorites.grab = Grab::Idle;
                favorites.over = None;
            }
            FavoritesMessage::Stored => return self.on_stored(),
        }
        self.drive_menu_follows();
        Vec::new()
    }

    /// Disconnects the network drive `id` without a dialog, off the window's job queue so a
    /// slow share stalls nothing; a failure, such as a drive in use, lands in the status line of
    /// the active panel. A press on the same share does nothing until the eject has answered.
    pub(super) fn eject_drive(&mut self, id: String) -> Vec<Effect> {
        let Some((command, panel)) = self.eject_pressed(&id) else {
            return Vec::new();
        };
        let engine = self.engine.clone();
        let eject = Task::perform(
            async move {
                engine
                    .dispatch(command)
                    .await
                    .map(|_| ())
                    .map_err(|error| error.code())
            },
            ejected_as(id, panel),
        );
        vec![Effect::Task(eject)]
    }

    /// Notes that the eject of `id` runs and returns its command and the panel active now, the
    /// one its failure is shown in; `None` while an eject of `id` still runs.
    fn eject_pressed(&mut self, id: &str) -> Option<(Command, PanelId)> {
        let ejecting = &mut self.drive_bar.favorites.ejecting;
        if ejecting.iter().any(|ejecting| ejecting == id) {
            return None;
        }
        ejecting.push(id.to_owned());
        let command = Command::UnmapNetworkDrive {
            drive: id.to_owned(),
            force: false,
        };
        Some((command, self.active))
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
        let mut tasks = Vec::new();
        if self.places_wanted(input) {
            tasks.push(Task::perform(read_places(), |places| {
                Message::Drive(DriveMessage::Favorites(FavoritesMessage::Places(places)))
            }));
        }
        if let Some(read) = self.arrangement_wanted() {
            tasks.push(read);
        }
        Task::batch(tasks)
    }

    /// The read of the stored arrangement: the stored folds and order are read once, after the
    /// first key or click, when the sections are on and the column is shown, or when a fold or
    /// move command first needs them.
    pub(super) fn arrangement_wanted(&mut self) -> Option<Task<Message>> {
        let shown = self.dock_shown().favorites;
        let favorites = &mut self.drive_bar.favorites;
        let due = favorites.armed
            && shown
            && favorites.wanted.sections
            && favorites.memory == Memory::Unread;
        if !due {
            return None;
        }
        let db = self.db.clone()?;
        favorites.memory = Memory::Reading;
        Some(Self::read_task(db))
    }
}

#[cfg(test)]
#[path = "favorites_tests.rs"]
mod tests;
