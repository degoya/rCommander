//! The full view's columns (`docs/design.md`, Tables): which there are, their widths - the fixed
//! ones keep theirs, the name takes the rest - and the key a click on each title sorts by. The
//! rows and the header both take them from here, so a title's click area is its whole column.
//!
//! The fixed widths are the person's (RC-010-20, `docs/design.md`, Resizing): dragged at a
//! title's left edge, shared by both panels as in Total Commander, kept as settings at the
//! default list font size and scaled with the chosen one. In a panel too narrow for them they
//! give way, down to their least widths, so the name keeps [`NAME_MIN`].
//!
//! The owner column (RC-060-02) is the person's to switch on (`columns.owner`, off by default),
//! and shows where the backend names owners: on a server over SFTP, local folders on Unix.

use rc_engine::{
    PluginField, SortKey,
    settings::{
        DATE_WIDTH_KEY, EXT_WIDTH_KEY, OWNER_WIDTH_KEY, PACKED_WIDTH_KEY, RIGHTS_WIDTH_KEY,
        SIZE_WIDTH_KEY, SettingKind, setting,
    },
};

use crate::{app::icons::ICON_SIZE, theme::cubes::lists::FILES_CHROME};

/// The space between two columns of a row; in the head it is the grip that drags the width.
pub(super) const SPACING: f32 = 8.0;
/// The cursor's pill at the start of a row.
pub(super) const PILL_WIDTH: f32 = 3.0;
/// What the list and a row take besides the columns: the list's padding and its scroll bar, the
/// row's padding (6 on each side), and the cursor's pill with the space after it.
const ROW_CHROME: f32 = FILES_CHROME + 6.0 * 2.0 + PILL_WIDTH + SPACING;
/// The space between a row's icon and its name.
pub(super) const ICON_GAP: f32 = 6.0;
/// Between two columns of the brief view, and between the pill and the name in one.
pub(super) const BRIEF_GAP: f32 = 4.0;
pub(super) const BRIEF_PILL_GAP: f32 = 6.0;
/// The name's least width, icon and text, at the default font size, while the fixed columns can
/// still give way.
pub(super) const NAME_MIN: f32 = 80.0;

/// A column of the full view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Name,
    Ext,
    Size,
    /// The packed size, inside an archive.
    Packed,
    Date,
    /// The rights, on a server.
    Rights,
    /// User and group, where the backend names them and the person switched it on.
    Owner,
    /// A column set's creation time (RC-100-90).
    Created,
    /// A column set's last access.
    Accessed,
    /// A column set's attributes: the Windows flags, else the rights.
    Attributes,
    /// A column set's owning user alone.
    User,
    /// A column set's owning group.
    Group,
    /// A column set's or the comments view's `descript.ion` comment.
    Comment,
    /// A column set's git status as a word (RC-100-97).
    Git,
    /// A column set's field a content plugin reads (RC-120-42).
    Plugin(PluginField),
}

impl Column {
    /// The columns whose width is the person's, in the order of [`ColumnWidths`].
    pub(in crate::app) const FIXED: [Self; 6] = [
        Self::Ext,
        Self::Size,
        Self::Packed,
        Self::Date,
        Self::Rights,
        Self::Owner,
    ];

    /// The key a click on the column's title sorts by; the packed size, the rights, the
    /// attributes, the owner and the group sort by none.
    pub(super) fn sort_key(self) -> Option<SortKey> {
        match self {
            Self::Name => Some(SortKey::Name),
            Self::Ext => Some(SortKey::Ext),
            Self::Size => Some(SortKey::Size),
            Self::Date => Some(SortKey::Date),
            Self::Created => Some(SortKey::Created),
            Self::Accessed => Some(SortKey::Accessed),
            Self::Comment => Some(SortKey::Comment),
            Self::Plugin(field) => Some(SortKey::Plugin(field)),
            Self::Packed
            | Self::Rights
            | Self::Owner
            | Self::Attributes
            | Self::User
            | Self::Group
            | Self::Git => None,
        }
    }

    /// Whether the column's values stand at its right edge: the sizes.
    pub(super) fn right(self) -> bool {
        matches!(self, Self::Size | Self::Packed)
    }

    /// The setting that keeps the column's width; `None` for the name, which takes the rest.
    pub(in crate::app) fn setting(self) -> Option<&'static str> {
        match self {
            Self::Name
            | Self::Created
            | Self::Accessed
            | Self::Attributes
            | Self::User
            | Self::Group
            | Self::Comment
            | Self::Git
            | Self::Plugin(_) => None,
            Self::Ext => Some(EXT_WIDTH_KEY),
            Self::Size => Some(SIZE_WIDTH_KEY),
            Self::Packed => Some(PACKED_WIDTH_KEY),
            Self::Date => Some(DATE_WIDTH_KEY),
            Self::Rights => Some(RIGHTS_WIDTH_KEY),
            Self::Owner => Some(OWNER_WIDTH_KEY),
        }
    }

    /// The least, the largest and the default width at the default font size, from the
    /// column's schema row; nothing for the name.
    pub(in crate::app) fn bounds(self) -> (f32, f32, f32) {
        match self.setting().and_then(setting).map(|spec| spec.kind) {
            Some(SettingKind::Int { min, max, default }) => {
                (min as f32, max as f32, default as f32)
            }
            _ => (0.0, 0.0, 0.0),
        }
    }

    fn slot(self) -> Option<usize> {
        Self::FIXED.iter().position(|fixed| *fixed == self)
    }

    /// The column's width at `scale` (the list font's, `AreaFont::column_scale`) in `widths`;
    /// `None` for the name, which takes what the others leave.
    pub(super) fn width(self, widths: &ColumnWidths, scale: f32) -> Option<f32> {
        widths.get(self).map(|width| width * scale)
    }
}

/// The fixed columns' widths at the default font size, shared by both panels (RC-010-20), and
/// whether the owner column is switched on (RC-060-02).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColumnWidths {
    widths: [f32; 6],
    /// The setting `columns.owner`; off until it is read.
    pub(in crate::app) owner: bool,
}

impl Default for ColumnWidths {
    fn default() -> Self {
        Self {
            widths: Column::FIXED.map(|column| column.bounds().2),
            owner: false,
        }
    }
}

impl ColumnWidths {
    /// The width of `column`; `None` for the name.
    pub(in crate::app) fn get(&self, column: Column) -> Option<f32> {
        column.slot().map(|slot| self.widths[slot])
    }

    /// Sets the width of `column`, held within its row's bounds; the name has none to set.
    pub(in crate::app) fn set(&mut self, column: Column, width: f32) {
        let (min, max, _) = column.bounds();
        if let Some(slot) = column.slot()
            && width.is_finite()
        {
            self.widths[slot] = width.clamp(min, max);
        }
    }
}

/// The columns from left to right: the packed size inside an archive, the rights on a server,
/// the owner where it is switched on and known.
pub(super) fn columns(archive: bool, rights: bool, owner: bool) -> Vec<Column> {
    let mut columns = vec![Column::Name, Column::Ext, Column::Size];
    if archive {
        columns.push(Column::Packed);
    }
    columns.push(Column::Date);
    if rights {
        columns.push(Column::Rights);
    }
    if owner {
        columns.push(Column::Owner);
    }
    columns
}

/// The width of each of `columns` in a list `width` wide (its scrollbar included) at `scale`:
/// each fixed column its own from `widths`, the name's cell (icon and text) what they leave
/// ([`split_shown`] over the full view's columns, as the tests ask for them).
#[cfg(test)]
pub(super) fn split(width: f32, columns: &[Column], widths: &ColumnWidths, scale: f32) -> Vec<f32> {
    split_shown(width, &super::shown::full(columns, widths), scale)
}

/// The width of each of `shown` in a list `width` wide (its scrollbar included) at `scale`: each
/// column of a width its own, the name's cell (icon and text) what they leave. Where that would
/// be less than [`NAME_MIN`], the fixed columns give way, each in proportion to what it has
/// above its least width; in a list not yet measured, or too narrow even then, the name gets
/// nothing.
pub(super) fn split_shown(width: f32, shown: &[super::shown::Shown], scale: f32) -> Vec<f32> {
    split_room(width - ROW_CHROME, shown, scale)
}

/// [`split_shown`] in the `room` for all columns and the spaces between them; none of it, or less,
/// while the list is not measured.
pub(super) fn split_room(room: f32, shown: &[super::shown::Shown], scale: f32) -> Vec<f32> {
    let mut sizes: Vec<f32> = shown
        .iter()
        .map(|column| column.width.map_or(0.0, |width| width * scale))
        .collect();
    let gaps = SPACING * shown.len().saturating_sub(1) as f32;
    let measured = room > -ROW_CHROME;
    let room = room - gaps;
    let short = sizes.iter().sum::<f32>() + NAME_MIN * scale - room;
    if measured && short > 0.0 {
        let slack: Vec<f32> = shown
            .iter()
            .zip(&sizes)
            .map(|(column, size)| (size - column.least * scale).max(0.0))
            .collect();
        let total: f32 = slack.iter().sum();
        if total > 0.0 {
            let share = short.min(total) / total;
            for (size, slack) in sizes.iter_mut().zip(&slack) {
                *size -= slack * share;
            }
        }
    }
    let name = (room - sizes.iter().sum::<f32>()).max(0.0);
    for (size, column) in sizes.iter_mut().zip(shown) {
        if column.width.is_none() {
            *size = name;
        }
    }
    sizes
}

/// The name's own width in its cell `cell` wide, after the icon when `icon`.
pub(super) fn name_room(cell: f32, icon: bool) -> f32 {
    let icon = if icon { ICON_SIZE + ICON_GAP } else { 0.0 };
    (cell - icon).max(0.0)
}

/// The name's width in one column of the brief view, `columns` of them in a list `width` wide.
pub(super) fn brief_width(width: f32, columns: usize, icon: bool) -> f32 {
    let columns = columns.max(1) as f32;
    let inner = width - FILES_CHROME - BRIEF_GAP * (columns - 1.0);
    let icon = if icon { ICON_SIZE + ICON_GAP } else { 0.0 };
    // The row's padding, the pill and the space after it.
    (inner / columns - 6.0 * 2.0 - PILL_WIDTH - BRIEF_PILL_GAP - icon).max(0.0)
}

#[cfg(test)]
#[path = "columns_tests.rs"]
mod tests;
