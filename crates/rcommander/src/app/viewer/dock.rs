//! The columns beside the panels (RC-120-39, from public pull request degoya/rCommander#27 by
//! jheaton141): the drive menu's entries as a column left of the panels (`drive_bar::dock`) and
//! Quick View docked in a column right of them, following the active panel. Total Commander has
//! neither, so neither changes its keys: Ctrl+Q stays Quick View in the other panel, and while it
//! shows there the preview column says so.
//!
//! `panels.favorites_column` and `panels.preview_column` say which columns stand at the start;
//! `view.toggle_favorites_column` and `view.toggle_preview_column` show or hide one for the
//! session ([`Dock::wanted`]). The preview column reads nothing at the start: it begins to
//! follow the cursor at the first key or click in the window, or with its command, so a start on
//! a server's panel asks the server for nothing. A panel showing its terminal or its tree gives
//! it nothing to show. With `panels.preview_inspector` on, the facts the panel lists about the
//! entry stand under the preview (`inspector.rs`).
//!
//! Shift+Tab (`tree_focus`) gives the preview column the keyboard while it shows a file - after
//! the separate tree, where the panel has one ([`next_keys`]) - and its keys are Quick View's:
//! scrolling, the modes, the search, the text size, Ctrl+wheel. Escape (after the search bar),
//! Tab, Shift+Tab and a click in a panel give the keyboard back.
//!
//! The columns stand only while the panels keep their least width beside them ([`fitting`]): in
//! a narrow window the preview column goes first, then the favorites column.

use iced::{
    Element, Length, Size, Task,
    widget::{Space, column, container, responsive, row, sensor},
};
use rc_db::Db;
use rc_engine::{
    DockColumn, EngineEvent,
    settings::{
        EASY_VIEW_KEY, FAVORITES_COLUMN_KEY, PREVIEW_COLUMN_KEY, PREVIEW_INSPECTOR_KEY, stored_bool,
    },
    tree::SeparateTree,
};

use super::{
    ViewerMessage,
    inspector::{self, Folds, Store},
    quick::{Quick, QuickShown},
    wrap,
};
use crate::{
    app::{
        App, Effect, Message, drive_bar,
        resize::{DIVIDER_WIDTH, MIN_PANEL},
    },
    theme::{self, Tokens},
};

/// The favorites column's width.
pub const FAVORITES_WIDTH: f32 = 240.0;
/// The preview column's width.
pub const PREVIEW_WIDTH: f32 = 380.0;
/// The gap between a column and the panels: the divider's, as between the panels.
const GAP: f32 = DIVIDER_WIDTH;
/// The room the two panels keep beside the columns: each its least width, and the divider
/// (`docs/design.md`, Resizing).
pub const PANELS_MIN: f32 = 2.0 * MIN_PANEL + DIVIDER_WIDTH;

/// The columns, wanted or standing, and whether the preview column holds the inspector.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Columns {
    pub favorites: bool,
    pub preview: bool,
    /// `panels.preview_inspector`: the sections under the preview (`inspector.rs`).
    pub inspector: bool,
}

impl Columns {
    /// What the columns take from the panels' row, each with its gap.
    fn width(self) -> f32 {
        let favorites = if self.favorites {
            FAVORITES_WIDTH + GAP
        } else {
            0.0
        };
        let preview = if self.preview {
            PREVIEW_WIDTH + GAP
        } else {
            0.0
        };
        favorites + preview
    }
}

/// The columns of this session.
#[derive(Debug, Clone, Copy, Default)]
pub struct Dock {
    /// The columns wanted: the settings' at the start and after one changed (the inspector's
    /// switch alone when that one did), a command's since.
    pub wanted: Columns,
    /// The preview column has the keyboard (Shift+Tab).
    pub keys: bool,
    /// The width of the row of the panels and their columns; 0 until it is measured.
    pub width: f32,
    /// The inspector's folded sections, as stored (`inspector/store.rs`).
    pub folds: Folds,
    /// What is known of the stored folds.
    pub store: Store,
}

/// Which of the `wanted` columns stand in a row `width` wide, `beside` of it taken already (the
/// one separate tree): those that leave the panels [`PANELS_MIN`]. The preview column, the wider,
/// goes first; none stands before the row is measured.
pub fn fitting(width: f32, beside: f32, wanted: Columns) -> Columns {
    let room = width - beside;
    let without_preview = Columns {
        preview: false,
        ..wanted
    };
    [wanted, without_preview]
        .into_iter()
        .find(|columns| room - columns.width() >= PANELS_MIN)
        .unwrap_or_default()
}

/// Where the keyboard is in the active panel's row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeysAt {
    List,
    Tree,
    Preview,
}

/// Where Shift+Tab moves the keyboard from `at`: from the list to its separate tree while the
/// panel has one (`tree`), then to the preview column while it shows a file (`preview`), then
/// back to the list.
pub fn next_keys(at: KeysAt, tree: bool, preview: bool) -> KeysAt {
    let after_tree = if preview {
        KeysAt::Preview
    } else {
        KeysAt::List
    };
    match at {
        KeysAt::List if tree => KeysAt::Tree,
        KeysAt::List | KeysAt::Tree => after_tree,
        KeysAt::Preview => KeysAt::List,
    }
}

/// Whether a changed setting is one of the columns' switches.
pub fn concerns(key: &str) -> bool {
    key == FAVORITES_COLUMN_KEY || key == PREVIEW_COLUMN_KEY || key == PREVIEW_INSPECTOR_KEY
}

/// Which of the switches a read of the settings replaces in `Dock::wanted`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockRead {
    /// The start, or a column's switch changed: all of them.
    All,
    /// `panels.preview_inspector` changed: that one, so the columns a command showed or hid
    /// stay as they are.
    Inspector,
}

/// The switches read after the setting `key` changed, as the message that applies them.
pub async fn read_after(db: Db, key: String) -> ViewerMessage {
    let how = if key == PREVIEW_INSPECTOR_KEY {
        DockRead::Inspector
    } else {
        DockRead::All
    };
    ViewerMessage::Dock(load(db).await, how)
}

/// The stored switches; off where nothing is stored. The easy view starts without the columns;
/// their commands show them all the same (RC-130-103).
pub async fn load(db: Db) -> Columns {
    let easy = stored_bool(&db, EASY_VIEW_KEY).await;
    Columns {
        favorites: !easy && stored_bool(&db, FAVORITES_COLUMN_KEY).await,
        preview: !easy && stored_bool(&db, PREVIEW_COLUMN_KEY).await,
        inspector: stored_bool(&db, PREVIEW_INSPECTOR_KEY).await,
    }
}

impl App {
    /// Reads the columns' switches and the inspector's folds (the start).
    pub(in crate::app) fn dock_task(&self) -> Task<Message> {
        let Some(db) = self.db.clone() else {
            return Task::none();
        };
        let columns = Task::perform(load(db), |read| {
            wrap(ViewerMessage::Dock(read, DockRead::All))
        });
        Task::batch([columns, self.folds_task()])
    }

    /// Reads the switches after the setting `key` changed: the inspector's alone for its own key.
    pub(in crate::app) fn dock_setting_task(&self, key: &str) -> Task<Message> {
        let Some(db) = self.db.clone() else {
            return Task::none();
        };
        Task::perform(read_after(db, key.to_owned()), wrap)
    }

    /// The columns standing now.
    pub(in crate::app) fn dock_shown(&self) -> Columns {
        let dock = &self.viewers.dock;
        fitting(dock.width, self.tree_beside(), dock.wanted)
    }

    /// The width the one separate tree takes left of the panels, with its edge.
    fn tree_beside(&self) -> f32 {
        let one = self.tree.mode == SeparateTree::One
            && self.tree.separate[self.active.index()].is_some();
        if one {
            self.resize.tree_width() + DIVIDER_WIDTH
        } else {
            0.0
        }
    }

    /// The switches `read` were read: the columns wanted from now on, all or `how` much of them.
    /// The preview column reads nothing yet - it waits for a key or a click.
    pub(super) fn dock_read(&mut self, read: Columns, how: DockRead) -> Vec<Effect> {
        let wanted = &mut self.viewers.dock.wanted;
        match how {
            DockRead::All => *wanted = read,
            DockRead::Inspector => wanted.inspector = read.inspector,
        }
        self.dock_changed();
        Vec::new()
    }

    /// The row of the panels was measured.
    pub(super) fn dock_measured(&mut self, width: f32) -> Vec<Effect> {
        self.viewers.dock.width = width;
        self.dock_changed();
        Vec::new()
    }

    /// `view.toggle_favorites_column`, `view.toggle_preview_column` or
    /// `view.toggle_preview_inspector`: the column or the inspector shown, hidden or turned over
    /// (`shown` `None`); a preview column shown so follows the cursor at once.
    pub(super) fn toggle_column(&mut self, column: DockColumn, shown: Option<bool>) -> Vec<Effect> {
        let wanted = &mut self.viewers.dock.wanted;
        let slot = match column {
            DockColumn::Favorites => &mut wanted.favorites,
            DockColumn::Preview => &mut wanted.preview,
            DockColumn::Inspector => &mut wanted.inspector,
        };
        *slot = shown.unwrap_or(!*slot);
        self.dock_changed();
        match column {
            DockColumn::Favorites | DockColumn::Inspector => Vec::new(),
            DockColumn::Preview => self.dock_start(),
        }
    }

    /// What stands changed: without the preview column its Quick View ends, and with it the
    /// column's keyboard.
    fn dock_changed(&mut self) {
        if self.dock_shown().preview {
            return;
        }
        self.viewers.dock.keys = false;
        if self
            .viewers
            .quick
            .as_ref()
            .is_some_and(|quick| quick.docked)
        {
            self.viewers.quick = None;
        }
    }

    /// The first key or click while the preview column stands and no Quick View is open: a
    /// docked Quick View of the active panel, which the key's own follow fills - or the click's
    /// move of the cursor. `false` when there is none.
    pub(super) fn dock_arm(&mut self) -> bool {
        if self.viewers.quick.is_some() || !self.dock_shown().preview {
            return false;
        }
        self.viewers.quick = Some(Quick::docked(self.active));
        true
    }

    /// The preview column follows the active panel's cursor from now on: its command, and Ctrl+Q
    /// closing the Quick View of a panel.
    pub(super) fn dock_start(&mut self) -> Vec<Effect> {
        if self.dock_arm() {
            self.quick_follow()
        } else {
            Vec::new()
        }
    }

    /// Another panel became the active one (`event`): the docked Quick View follows its cursor,
    /// and the keyboard goes with the panel.
    pub(super) fn dock_follows_panel(&mut self, event: &EngineEvent) -> Vec<Effect> {
        let mut effects = self.on_engine(event.clone());
        if let EngineEvent::ActivePanel { panel } = event
            && let Some(quick) = self.viewers.quick.as_mut()
        {
            quick.source = *panel;
        }
        self.viewers.dock.keys = false;
        effects.extend(self.quick_follow());
        effects
    }

    /// Whether `quick` has the keys: docked while its column has them (Shift+Tab), else while its
    /// panel is the active one (Tab).
    pub(super) fn quick_has_keys(&self, quick: &Quick) -> bool {
        if quick.docked {
            self.viewers.dock.keys
        } else {
            quick.target() == self.active
        }
    }

    /// Whether the preview column is a stop of Shift+Tab: it shows a file.
    pub(in crate::app) fn dock_takes_keys(&self) -> bool {
        self.viewers
            .quick
            .as_ref()
            .is_some_and(|quick| quick.docked && matches!(quick.shown, QuickShown::File(_)))
    }

    /// Escape while the preview column has the keyboard: the search bar closes first, then the
    /// keyboard goes back to the list.
    pub(super) fn dock_escape(&mut self, id: u64) -> Vec<Effect> {
        if self
            .viewers
            .lister_mut(id)
            .is_none_or(|lister| lister.escape())
        {
            self.viewers.dock.keys = false;
        }
        Vec::new()
    }

    /// The preview column's card while it stands: the docked Quick View, or what the column
    /// waits for.
    pub(in crate::app) fn preview_column(
        &self,
        tokens: &'static Tokens,
    ) -> Option<Element<'_, Message>> {
        if !self.dock_shown().preview {
            return None;
        }
        let keys = self.viewers.dock.keys;
        // The structure follows the setting, so the preview keeps its state as the inspector comes.
        let body = if self.viewers.dock.wanted.inspector {
            responsive(move |size| {
                let below = self.inspector(tokens, inspector::cap(size.height));
                column![
                    container(self.quick_dock_body(tokens)).height(Length::Fill),
                    below.unwrap_or_else(nothing)
                ]
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
            })
            .into()
        } else {
            self.quick_dock_body(tokens)
        };
        let card = container(body)
            .padding(1)
            .width(PREVIEW_WIDTH)
            .height(Length::Fill)
            .clip(true)
            .style(move |_| theme::panel(tokens, keys));
        Some(card.into())
    }

    /// `panels` with the columns that stand beside them, in a row measured for [`fitting`]. The
    /// row keeps its three places when a column comes or goes, so the panels keep their state.
    pub(in crate::app) fn with_columns<'a>(
        &'a self,
        panels: Element<'a, Message>,
        tokens: &'static Tokens,
    ) -> Element<'a, Message> {
        let left = match drive_bar::dock(self, tokens) {
            Some(column) => row![column, gap()].into(),
            None => nothing(),
        };
        let right = match self.preview_column(tokens) {
            Some(column) => row![gap(), column].into(),
            None => nothing(),
        };
        let line = row![left, panels, right]
            .width(Length::Fill)
            .height(Length::Fill);
        let measured = |size: Size| wrap(ViewerMessage::DockWidth(size.width));
        sensor(line).on_show(measured).on_resize(measured).into()
    }
}

/// The gap between a column and the panels.
fn gap<'a>() -> Element<'a, Message> {
    Space::new().width(GAP).height(Length::Fill).into()
}

/// The place of a column that does not stand.
fn nothing<'a>() -> Element<'a, Message> {
    Space::new().into()
}

#[cfg(test)]
#[path = "dock_tests.rs"]
mod tests;
