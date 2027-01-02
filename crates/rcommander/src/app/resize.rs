//! Column widths and the divider between the panels, dragged with the mouse (RC-010-20), after
//! Total Commander: the gap left of a fixed column's title is that column's grip, the gap between
//! the panels the divider's; the pointer turns into the resize arrows over either. rCubes' table and
//! split follow the pointer and say how wide; once the button is released the new width is stored as
//! a setting. A double-click puts a column back to its
//! default width and the divider to 50:50, as the command palette's "Divider to 50 %" does.
//!
//! The widths are shared by both panels and kept at the default list font size; the file list
//! scales them and gives the name the rest (`file_list/columns.rs`). The divider is the left
//! panel's share in per mille, held so that each panel keeps [`MIN_PANEL`] (also a terminal in a
//! panel, which fits its grid to the new width). Both are ordinary settings (`columns.*`,
//! `panels.split_permille`): MCP reads and sets them with `settings_get` and `settings_set`, and a
//! change from there shows at once. A drag is a gesture of the window, not a command. The
//! separate folder tree's width (`panels.tree_width`, RC-100-88) is dragged at its right edge the
//! same way ([`beside_tree`]); one width for both trees, kept at the default
//! list font size too. A column set's widths (RC-100-90) are its own: dragged the same way, kept
//! in the set with `column_sets.update` when the button goes up (`sets.rs`, which also reads the
//! sets); the columns content plugins fill are `content.rs`'s (RC-120-42).

use iced::{Element, Size, Task};
use rc_db::Db;
use rc_engine::{
    Command,
    settings::{
        OWNER_COLUMN_KEY, PANEL_SPLIT_KEY, SettingKind, TREE_WIDTH_KEY, setting, stored_bool,
        stored_setting,
    },
};
use rcubes::{
    focus::Marked,
    split::{At, Split},
};
use serde_json::Value;

use super::{
    App, Effect, Message,
    file_list::{Column, ColumnWidths},
};
use crate::{
    i18n::t,
    theme::{cubes, fonts},
};

mod content;
mod sets;

pub(super) use content::{field_label, fields_language, offered_fields};

/// The divider's width: the gap between the panels.
pub const DIVIDER_WIDTH: f32 = 8.0;
/// The narrowest a panel gets by the divider.
pub const MIN_PANEL: f32 = 240.0;

/// What a grip drags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A fixed column's width, by the grip left of its title.
    Column(Column),
    /// The width of the column `index` of the column set `set` (RC-100-90).
    SetColumn { set: i64, index: usize },
    /// The divider between the panels.
    Divider,
}

#[derive(Debug, Clone)]
pub enum ResizeMsg {
    /// A double-click on a grip: the column's default width, the divider in the middle.
    Reset(Target),
    /// A column gets this width, at the default list font size, while its grip is held.
    Width(Target, f32),
    /// The grip of a column was let go after a move.
    Held(Target),
    /// The divider goes to this share of the left panel, per mille, while it is held.
    Split(f32),
    /// The divider was let go after a move.
    SplitMoved,
    /// The panels' area was measured.
    Area(Size),
    /// The stored widths (with the owner column's switch) and the divider's share, read at the
    /// start and after one changed.
    Loaded(ColumnWidths, f32),
    /// The separate tree's width: the stored one, read at the start and after it changed, or
    /// where its edge is dragged to.
    TreeWidth(f32),
    /// The tree's edge was let go after a move.
    TreeMoved,
    /// The column sets, read at the start and after one changed (RC-100-90).
    Sets(Vec<rc_engine::ColumnSet>),
    /// The fields the content plugins offer, read after the sets (RC-120-42).
    Content(std::sync::Arc<rc_engine::columns::ContentCatalogue>),
    /// A right click on a panel's column header: the menu of the column sets.
    Menu(rc_engine::PanelId),
}

/// The widths in force and the drag in progress.
#[derive(Debug)]
pub struct Resize {
    /// The fixed columns' widths, shared by both panels.
    pub columns: ColumnWidths,
    /// The column sets as last read, with the widths dragged since (RC-100-90).
    sets: Vec<rc_engine::ColumnSet>,
    /// The plugins' fields and the rows asked of them (RC-120-42).
    pub(super) content: content::Content,
    /// The left panel's share of the panels' area, per mille.
    split: f32,
    /// The panels' area's width; 0 until measured.
    area: f32,
    /// The separate tree's width at the default list font size.
    tree: f32,
    /// The column whose grip is held, with its width before that.
    held: Option<(Target, f32)>,
}

impl Default for Resize {
    fn default() -> Self {
        Self {
            columns: ColumnWidths::default(),
            sets: Vec::new(),
            content: content::Content::default(),
            split: split_bounds().2,
            area: 0.0,
            tree: tree_bounds().2,
            held: None,
        }
    }
}

impl Resize {
    /// The left panel's share of the panels' area, per mille, held for the area as measured.
    pub fn left_share(&self) -> u16 {
        clamp_split(self.split, self.area)
    }

    /// The separate tree's width on screen, scaled with the list font as the columns are.
    pub fn tree_width(&self) -> f32 {
        self.tree * fonts::list().column_scale()
    }

    fn value(&self, target: Target) -> f32 {
        match target {
            Target::Column(column) => self.columns.get(column).unwrap_or_default(),
            Target::SetColumn { set, index } => self.set_width(set, index).unwrap_or_default(),
            Target::Divider => self.split,
        }
    }

    fn set_value(&mut self, target: Target, value: f32) {
        match target {
            Target::Column(column) => self.columns.set(column, value),
            Target::SetColumn { set, index } => self.set_set_width(set, index, value),
            Target::Divider => self.split = f32::from(clamp_split(value, self.area)),
        }
    }
}

/// `permille` held within the divider's bounds and, in an area `area` wide (once measured), so
/// that each panel keeps [`MIN_PANEL`]; the middle in an area too narrow for two of them.
pub fn clamp_split(permille: f32, area: f32) -> u16 {
    let (min, max, middle) = split_bounds();
    let room = area - DIVIDER_WIDTH;
    let (low, high) = if area <= 0.0 {
        (min, max)
    } else if room < 2.0 * MIN_PANEL {
        return middle as u16;
    } else {
        let least = MIN_PANEL / room * 1000.0;
        (min.max(least), max.min(1000.0 - least))
    };
    let permille = if permille.is_finite() {
        permille
    } else {
        middle
    };
    permille.clamp(low, high).round() as u16
}

/// The least, the largest and the default share of the divider's schema row, per mille.
fn split_bounds() -> (f32, f32, f32) {
    match setting(PANEL_SPLIT_KEY).map(|spec| spec.kind) {
        Some(SettingKind::Int { min, max, default }) => (min as f32, max as f32, default as f32),
        _ => (500.0, 500.0, 500.0),
    }
}

/// The least, the largest and the default width of the separate tree's schema row.
fn tree_bounds() -> (f32, f32, f32) {
    match setting(TREE_WIDTH_KEY).map(|spec| spec.kind) {
        Some(SettingKind::Int { min, max, default }) => (min as f32, max as f32, default as f32),
        _ => (220.0, 220.0, 220.0),
    }
}

/// Whether the setting `key` is one of the widths, the owner column's switch, the divider or
/// the separate tree's width.
pub fn concerns(key: &str) -> bool {
    key == PANEL_SPLIT_KEY
        || key == OWNER_COLUMN_KEY
        || key == TREE_WIDTH_KEY
        || Column::FIXED
            .iter()
            .any(|column| column.setting() == Some(key))
}

/// The stored widths with the owner column's switch, and the divider's share; each its default
/// when unset or not valid.
pub async fn load(db: Db) -> (ColumnWidths, f32) {
    let mut columns = ColumnWidths::default();
    for column in Column::FIXED {
        if let Some(key) = column.setting()
            && let Some(width) = number(&db, key).await
        {
            columns.set(column, width as f32);
        }
    }
    columns.owner = stored_bool(&db, OWNER_COLUMN_KEY).await;
    let split = number(&db, PANEL_SPLIT_KEY)
        .await
        .map_or(split_bounds().2, |share| share as f32);
    (columns, split)
}

/// The separate tree's stored width; its default when unset or not valid.
pub async fn load_tree_width(db: Db) -> f32 {
    number(&db, TREE_WIDTH_KEY)
        .await
        .map_or(tree_bounds().2, |width| width as f32)
}

async fn number(db: &Db, key: &str) -> Option<f64> {
    stored_setting(db, key)
        .await
        .and_then(|value| value.as_f64())
}

/// The panels `left` and `right` with the divider between them, each no narrower than
/// [`MIN_PANEL`]; in an area too narrow for that they share it evenly. `beside` stands between the
/// divider and the right one, always so wide.
pub(super) fn panels<'a>(
    resize: &Resize,
    left: Element<'a, Message>,
    right: Element<'a, Message>,
    beside: Option<(Element<'a, Message>, f32)>,
) -> Element<'a, Message> {
    let (min, max, usual) = split_bounds();
    let name = Marked::parse(t!("setting.panels.split_permille")).text;
    let dragged = |at: At| wrap(ResizeMsg::Split(at.value() * 1000.0));
    let split = Split::new(name, left, right, At::Share(resize.split / 1000.0), dragged)
        .least(MIN_PANEL, MIN_PANEL)
        .shares(min / 1000.0..=max / 1000.0)
        .usual(At::Share(usual / 1000.0))
        .on_end(wrap(ResizeMsg::SplitMoved))
        .look(cubes::bars::edge(DIVIDER_WIDTH));
    match beside {
        Some((part, width)) => split.behind(part, width).into(),
        None => split.into(),
    }
}

/// The separate tree `tree` left of `body`, its right edge, as wide as the divider, dragged
/// within the bounds of its width.
pub(super) fn beside_tree<'a>(
    resize: &Resize,
    tree: impl Into<Element<'a, Message>>,
    body: Element<'a, Message>,
) -> Element<'a, Message> {
    let scale = fonts::list().column_scale();
    let (min, max, usual) = tree_bounds();
    let name = Marked::parse(t!("setting.panels.tree_width")).text;
    let dragged = move |at: At| wrap(ResizeMsg::TreeWidth(at.value() / scale));
    Split::new(name, tree, body, At::First(resize.tree_width()), dragged)
        .least(min * scale, 0.0)
        .most(max * scale, f32::INFINITY)
        .usual(At::First(usual * scale))
        .on_end(wrap(ResizeMsg::TreeMoved))
        .look(cubes::bars::edge(DIVIDER_WIDTH))
        .into()
}

fn wrap(message: ResizeMsg) -> Message {
    Message::Resize(message)
}

impl App {
    pub(super) fn on_resize(&mut self, message: ResizeMsg) -> Vec<Effect> {
        let resize = &mut self.resize;
        match message {
            ResizeMsg::Reset(target) => {
                resize.held = None;
                let value = match target {
                    Target::Column(column) => column.bounds().2,
                    Target::SetColumn { set, index } => resize.default_width(set, index),
                    Target::Divider => split_bounds().2,
                };
                resize.set_value(target, value);
                return self.store_size(target);
            }
            ResizeMsg::Split(share) => resize.set_value(Target::Divider, share),
            ResizeMsg::SplitMoved => return self.store_size(Target::Divider),
            ResizeMsg::Width(target, width) => {
                let held = resize.held.filter(|(held, _)| *held == target);
                let before = held.map_or_else(|| resize.value(target), |(_, before)| before);
                resize.set_value(target, width);
                // Escape brings the width of before, and the grip is not held any more.
                let moved = (resize.value(target) - before).abs() > 0.01;
                resize.held = moved.then_some((target, before));
            }
            ResizeMsg::Held(target) => {
                resize.held = None;
                return self.store_size(target);
            }
            ResizeMsg::Area(size) => resize.area = size.width,
            ResizeMsg::Loaded(columns, split) => {
                resize.columns = columns;
                resize.split = split;
            }
            ResizeMsg::TreeWidth(width) => {
                let (min, max, _) = tree_bounds();
                resize.tree = width.clamp(min, max).round();
            }
            ResizeMsg::TreeMoved => return self.store_number(TREE_WIDTH_KEY, self.resize.tree),
            // While a set's column is dragged, its width stays the dragged one.
            ResizeMsg::Sets(sets) => {
                self.columns_page_read(&sets);
                if self.resize.held.is_none() {
                    self.resize.sets = sets;
                }
                return vec![Effect::Task(self.content_task())];
            }
            ResizeMsg::Content(catalogue) => {
                self.columns_page_fields(&catalogue);
                self.resize.content.read(catalogue);
            }
            ResizeMsg::Menu(panel) => return self.column_sets_menu(panel),
        }
        Vec::new()
    }

    /// Stores the width or the share of `target` as it is now; MCP sees it with `settings_get`.
    fn store_size(&self, target: Target) -> Vec<Effect> {
        let (key, value) = match target {
            Target::Column(column) => (column.setting(), self.resize.columns.get(column)),
            Target::SetColumn { set, .. } => return self.store_set(set),
            Target::Divider => (Some(PANEL_SPLIT_KEY), Some(self.resize.split)),
        };
        match (key, value) {
            (Some(key), Some(value)) => self.store_number(key, value),
            _ => Vec::new(),
        }
    }

    fn store_number(&self, key: &str, value: f32) -> Vec<Effect> {
        let set = Command::SetSetting {
            key: key.to_owned(),
            value: Value::from(value.round() as i64),
        };
        vec![Effect::Dispatch(self.active, vec![set])]
    }

    /// Reads the stored widths, the divider and the separate tree's width (the start, and after
    /// one changed), and the column sets.
    pub(super) fn resize_task(&self) -> Task<Message> {
        let Some(db) = self.db.clone() else {
            return Task::none();
        };
        let tree = Task::perform(load_tree_width(db.clone()), |width| {
            wrap(ResizeMsg::TreeWidth(width))
        });
        let widths = Task::perform(load(db), |(columns, split)| {
            wrap(ResizeMsg::Loaded(columns, split))
        });
        Task::batch([widths, tree, self.column_sets_task()])
    }
}

#[cfg(test)]
#[path = "resize_tests.rs"]
mod tests;
