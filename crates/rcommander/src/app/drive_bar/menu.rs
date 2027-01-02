//! What the drive menu lists; `menu_view.rs` makes rCubes' menu of it, which has the keyboard.
//!
//! What the menu lists depends on where it was opened (RC-100-62, [`Scope`]): from the drive line
//! and the keys every entry and the actions; from `»` the bar's items it had no room for; from a
//! folder's button that folder's servers; as an open connection's context menu (a right click on
//! its button, Shift+F10 on its row, RC-110-38) the connection and "Disconnect".
//!
//! With `panels.favorites_places` the full menu starts with the standard folders (`places.rs`),
//! entries like the drives.

use rc_engine::{Drive, DriveGroup, PanelId};

use super::{
    actions::DriveAction,
    overflow::{BarItem, bar_items},
    places::Place,
};

/// What the menu lists, by where it was opened.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Scope {
    /// Every entry, then the network drive actions: the drive line, Alt+F1 and Alt+F2.
    #[default]
    All,
    /// `»`: the bar's items from this one on ([`bar_items`]), which the bar had no room for; a
    /// folder there is a heading with its servers.
    Overflow(usize),
    /// A folder's button: the servers of the folder with this path from the root, its
    /// subfolders' under their headings (RC-100-63: any marked folder, not only a top-level one).
    Folder(Vec<String>),
    /// The context menu of the open connection with this drive id (RC-110-38): its entry, then
    /// "Disconnect".
    Connection(String),
}

/// The open menu: whose it is, what it lists and the drive its panel shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveMenu {
    pub panel: PanelId,
    /// The drive the panel showed when the menu opened: the keyboard begins there when it is
    /// listed.
    pub current: Option<String>,
    /// The actions under the drives; listed under [`Scope::All`] only.
    pub actions: Vec<DriveAction>,
    /// The standard folders above the drives; listed under [`Scope::All`] only.
    pub places: Vec<Place>,
    pub scope: Scope,
}

impl DriveMenu {
    /// The menu of `panel` listing `scope`, the keyboard on the drive `current` when it is listed,
    /// else on the first entry.
    pub fn scoped(panel: PanelId, scope: Scope, current: Option<&str>) -> Self {
        Self {
            panel,
            current: current.map(str::to_owned),
            actions: Vec::new(),
            places: Vec::new(),
            scope,
        }
    }
}

/// One line of the menu as it is drawn: a group's heading, a folder's heading (its path from the
/// level shown), an entry, the actions' heading, an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuLine<'a> {
    /// The heading of the standard folders.
    Favorites,
    /// The standard folder at index `place` of the menu's places.
    Place(usize),
    Group(DriveGroup),
    Folder(&'a [String]),
    /// The drive at index `drive` of the entries; `indent` under a folder's heading.
    Entry {
        drive: usize,
        indent: bool,
    },
    Actions,
    Action(DriveAction),
    /// "Disconnect" for the open connection at index `drive` of the entries.
    Disconnect(usize),
}

/// The menu's lines as built.
#[derive(Default)]
struct Lines<'a> {
    lines: Vec<MenuLine<'a>>,
}

impl<'a> Lines<'a> {
    /// The drive at `index` with the folder path `path` shown for it: under a new heading when
    /// the path is not `last`'s, indented under a heading.
    fn entry(&mut self, index: usize, path: &'a [String], last: &mut &'a [String]) {
        if path != *last {
            *last = path;
            if !path.is_empty() {
                self.lines.push(MenuLine::Folder(path));
            }
        }
        self.push(index, !path.is_empty());
    }

    /// The drive at `index` on a line of its own, under no heading.
    fn plain(&mut self, index: usize) {
        self.push(index, false);
    }

    fn push(&mut self, drive: usize, indent: bool) {
        self.lines.push(MenuLine::Entry { drive, indent });
    }

    /// The servers of the folder at `path` and below, their paths shown from level `skip`.
    fn folder(&mut self, drives: &'a [Drive], path: &[String], skip: usize) {
        let mut last: &[String] = &[];
        for (index, drive) in drives.iter().enumerate() {
            if !path.is_empty() && drive.folder.starts_with(path) {
                self.entry(
                    index,
                    drive.folder.get(skip..).unwrap_or_default(),
                    &mut last,
                );
            }
        }
    }
}

/// The lines of `menu` over `drives`. Every entry ([`Scope::All`]): each group and each folder of
/// servers under a heading, then the actions under theirs. `»`: the hidden items in the bar's
/// order, a folder as a heading over its servers. A folder's button: its servers, those of a
/// subfolder under the subfolder's heading.
pub fn lines<'a>(drives: &'a [Drive], menu: &DriveMenu) -> Vec<MenuLine<'a>> {
    let mut built = Lines::default();
    match &menu.scope {
        Scope::All => {
            if !menu.places.is_empty() {
                built.lines.push(MenuLine::Favorites);
            }
            for place in 0..menu.places.len() {
                built.lines.push(MenuLine::Place(place));
            }
            let mut group = None;
            let mut last: &[String] = &[];
            for (index, drive) in drives.iter().enumerate() {
                if group != Some(drive.group) {
                    group = Some(drive.group);
                    built.lines.push(MenuLine::Group(drive.group));
                }
                built.entry(index, &drive.folder, &mut last);
            }
            if !menu.actions.is_empty() {
                built.lines.push(MenuLine::Actions);
            }
            for action in &menu.actions {
                built.lines.push(MenuLine::Action(*action));
            }
        }
        Scope::Overflow(shown) => {
            for item in bar_items(drives).into_iter().skip(*shown) {
                match item {
                    BarItem::Gap => {}
                    // Headed by its own name: the levels above it are left out.
                    BarItem::Folder(path) => {
                        built.folder(drives, path, path.len().saturating_sub(1))
                    }
                    BarItem::Drive(index) => built.plain(index),
                }
            }
        }
        Scope::Folder(path) => built.folder(drives, path, path.len()),
        Scope::Connection(id) => {
            if let Some(index) = drives.iter().position(|drive| drive.id == *id) {
                built.plain(index);
                built.lines.push(MenuLine::Disconnect(index));
            }
        }
    }
    built.lines
}

#[cfg(test)]
#[path = "menu_tests.rs"]
mod tests;
