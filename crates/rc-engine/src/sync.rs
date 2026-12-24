//! Synchronize dirs (Total Commander's "Synchronize dirs"): compare two trees and propose, per
//! entry, what would make them alike.
//!
//! [`plan`] walks both trees over their [`rc_vfs::Vfs`] and answers a [`SyncPlan`]: one
//! [`SyncRow`] per name with both sides, how they compare ([`PairState`]) and the proposed
//! [`SyncAction`] for the [`SyncMode`]. A person changes actions row by row
//! ([`SyncPlan::set_action`]); [`SyncPlan::operations`] turns the plan into copies, directories
//! and deletes, [`SyncPlan::jobs`] into the `rc-ops` jobs that run them - deletes only once
//! they are confirmed. A run may compare files by one field of a content plugin
//! ([`SyncOptions::by_field`], `field.rs`).

mod apply;
mod field;
mod mask;
mod naming;
mod plan;
mod run;
mod unread;

use std::{path::PathBuf, time::SystemTime};

use rc_vfs::VfsPath;
use serde::{Deserialize, Serialize};

use crate::{CompareError, EngineError, columns::PluginField};
pub use apply::SyncOperation;
pub(crate) use field::FieldSides;
pub use field::FieldVerdict;
pub use mask::Masks;
pub use plan::plan;
pub(crate) use plan::plan_walk;
pub use run::{RowAction, SyncApplyRequest, SyncRun};

/// FAT keeps modification times in steps of two seconds: the default tolerance.
pub const FAT_TOLERANCE_SECS: u32 = 2;

/// Rows a `compare.dirs` answer carries when the request names no limit.
pub const DIR_COMPARE_LIMIT: usize = 1000;

/// Which way a synchronization goes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncMode {
    /// Both ways: what is missing or older on one side is copied from the other.
    #[default]
    Both,
    /// Only left to right: missing or older files on the right are copied from the left.
    LeftToRight,
    /// Only right to left.
    RightToLeft,
    /// Asymmetric: the right becomes like the left - including deleting what only the right
    /// has, which needs a confirmation.
    MirrorToRight,
    /// Asymmetric the other way: the left becomes like the right.
    MirrorToLeft,
}

/// How two trees are compared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncOptions {
    pub mode: SyncMode,
    /// Descend into subdirectories; without, only the files of the two directories.
    pub subdirs: bool,
    /// Compare files of the same size byte by byte; identical ones are equal whatever their
    /// times say.
    pub by_content: bool,
    /// Compare by size (and content) only, not by modification time.
    pub ignore_date: bool,
    /// Times this many seconds apart count as the same ([`FAT_TOLERANCE_SECS`] by default).
    pub time_tolerance_secs: u32,
    /// Times exactly one hour apart (within the tolerance) count as the same: a daylight
    /// saving shift between file systems that store local time and those that store UTC.
    pub ignore_dst_hour: bool,
    /// Which names take part ([`Masks`]); everything when empty.
    pub masks: String,
    /// Compare two files by this field of a content plugin (RC-130-03): equal values are equal
    /// files. Off when `None`; a pair it says nothing about is compared as without it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by_field: Option<PluginField>,
}

impl Default for SyncOptions {
    fn default() -> Self {
        Self {
            mode: SyncMode::default(),
            subdirs: true,
            by_content: false,
            ignore_date: false,
            time_tolerance_secs: FAT_TOLERANCE_SECS,
            ignore_dst_hour: false,
            masks: String::new(),
            by_field: None,
        }
    }
}

/// File or directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    File,
    Dir,
}

/// One side of a row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncItem {
    pub kind: ItemKind,
    /// Bytes of a file; 0 for a directory.
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// How the two sides of a row compare.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairState {
    /// `=`: the same (by the options), or a directory on both sides.
    Equal,
    /// Only the left has it.
    LeftOnly,
    /// Only the right has it.
    RightOnly,
    /// The left one is newer.
    LeftNewer,
    /// The right one is newer.
    RightNewer,
    /// `≠`: different, and the times do not say which is newer.
    Different,
    /// A file on one side, a directory on the other.
    KindMismatch,
    /// Not known: a directory that could not be listed, or two files whose contents could not be
    /// read (RC-130-26). Both sides stay as they are.
    NotCompared,
}

/// What a row asks for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncAction {
    /// Leave both sides as they are.
    #[default]
    None,
    /// Copy the left one to the right.
    CopyToRight,
    /// Copy the right one to the left.
    CopyToLeft,
    /// Delete the right one.
    DeleteRight,
    /// Delete the left one.
    DeleteLeft,
}

/// One name, both sides.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncRow {
    /// The path below both roots.
    pub path: PathBuf,
    pub left: Option<SyncItem>,
    pub right: Option<SyncItem>,
    pub state: PairState,
    pub action: SyncAction,
    /// A directory row with something left out below it (by the masks, a link, a device, a
    /// directory that could not be read, or no subdirectories): it is never copied or deleted as a
    /// whole.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub partial: bool,
    /// Only one side has it as far as known: the other side's folder left names out of its listing
    /// (RC-130-26). It may have a counterpart, so nothing deletes it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unsure: bool,
    /// What the comparison by a plugin's field said; `None` without one ([`SyncOptions::by_field`])
    /// and for anything but two files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<FieldVerdict>,
}

impl SyncRow {
    /// The kind both sides share, or the one side's; `None` for a file against a directory.
    #[must_use]
    pub fn kind(&self) -> Option<ItemKind> {
        match (&self.left, &self.right) {
            (Some(left), Some(right)) if left.kind != right.kind => None,
            (Some(item), _) | (None, Some(item)) => Some(item.kind),
            (None, None) => None,
        }
    }

    /// Whether `action` makes sense here: a copy needs its source, a delete its target, and
    /// neither goes between a file and a directory. An entry that may have a counterpart
    /// ([`SyncRow::unsure`]) is not deleted, and what was not compared is left alone.
    #[must_use]
    pub fn allows(&self, action: SyncAction) -> bool {
        if self.state == PairState::NotCompared {
            return action == SyncAction::None;
        }
        let mismatch = self.state == PairState::KindMismatch;
        match action {
            SyncAction::None => true,
            SyncAction::CopyToRight => self.left.is_some() && !mismatch,
            SyncAction::CopyToLeft => self.right.is_some() && !mismatch,
            SyncAction::DeleteRight => self.right.is_some() && !self.unsure,
            SyncAction::DeleteLeft => self.left.is_some() && !self.unsure,
        }
    }
}

/// The action `mode` proposes for a row in `state`. Only the mirror modes overwrite a newer
/// file, delete, or settle a `≠`; the others leave that to the person.
#[must_use]
pub fn proposed_action(state: PairState, mode: SyncMode) -> SyncAction {
    use PairState as S;
    use SyncAction as A;
    match (mode, state) {
        (_, S::Equal | S::KindMismatch | S::NotCompared) => A::None,
        (SyncMode::Both | SyncMode::LeftToRight, S::LeftOnly | S::LeftNewer)
        | (SyncMode::MirrorToRight, S::LeftOnly | S::LeftNewer | S::RightNewer | S::Different) => {
            A::CopyToRight
        }
        (SyncMode::Both | SyncMode::RightToLeft, S::RightOnly | S::RightNewer)
        | (SyncMode::MirrorToLeft, S::RightOnly | S::RightNewer | S::LeftNewer | S::Different) => {
            A::CopyToLeft
        }
        (SyncMode::MirrorToRight, S::RightOnly) => A::DeleteRight,
        (SyncMode::MirrorToLeft, S::LeftOnly) => A::DeleteLeft,
        _ => A::None,
    }
}

/// Which rows to show.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowFilter {
    /// Every row that is not equal.
    #[default]
    Differences,
    All,
    Equal,
    LeftOnly,
    RightOnly,
}

impl RowFilter {
    /// Whether `row` passes.
    #[must_use]
    pub fn passes(self, row: &SyncRow) -> bool {
        match self {
            Self::Differences => row.state != PairState::Equal,
            Self::All => true,
            Self::Equal => row.state == PairState::Equal,
            Self::LeftOnly => row.state == PairState::LeftOnly,
            Self::RightOnly => row.state == PairState::RightOnly,
        }
    }
}

/// Files and bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Volume {
    pub files: u64,
    pub bytes: u64,
}

/// The plan in numbers: rows by state, file copies and deletes by direction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncSummary {
    pub equal: u64,
    pub left_only: u64,
    pub right_only: u64,
    pub left_newer: u64,
    pub right_newer: u64,
    pub different: u64,
    pub kind_mismatch: u64,
    /// Directories and files that could not be read.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub not_compared: u64,
    pub copy_to_right: Volume,
    pub copy_to_left: Volume,
    /// Rows to delete on the right, directories included.
    pub delete_right: u64,
    pub delete_left: u64,
    /// Pairs the plugin's field said nothing about, judged as without it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub not_by_field: u64,
    /// Pairs only the field's values tell apart; nothing is proposed for them.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub only_by_field: u64,
    /// Entries of one side whose counterpart may be among the names left out: never deleted.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub unsure: u64,
}

fn is_zero(count: &u64) -> bool {
    *count == 0
}

/// Two trees compared, with an action per row. Rows are in tree order: a directory's row comes
/// right before the rows below it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncPlan {
    pub left: VfsPath,
    pub right: VfsPath,
    pub options: SyncOptions,
    pub rows: Vec<SyncRow>,
    /// Entries not compared: links to directories, dangling links, devices and the like, and the
    /// names a listing left out ([`rc_vfs::Listed::left_out`]).
    pub skipped: u64,
}

impl SyncPlan {
    /// Counts the rows.
    #[must_use]
    pub fn summary(&self) -> SyncSummary {
        let mut summary = SyncSummary::default();
        for row in &self.rows {
            let count = match row.state {
                PairState::Equal => &mut summary.equal,
                PairState::LeftOnly => &mut summary.left_only,
                PairState::RightOnly => &mut summary.right_only,
                PairState::LeftNewer => &mut summary.left_newer,
                PairState::RightNewer => &mut summary.right_newer,
                PairState::Different => &mut summary.different,
                PairState::KindMismatch => &mut summary.kind_mismatch,
                PairState::NotCompared => &mut summary.not_compared,
            };
            *count += 1;
            summary.unsure += u64::from(row.unsure);
            match row.field {
                Some(FieldVerdict::NotComparable) => summary.not_by_field += 1,
                Some(FieldVerdict::OnlyDifference) => summary.only_by_field += 1,
                Some(FieldVerdict::Equal | FieldVerdict::Different) | None => {}
            }
            let file = |item: &Option<SyncItem>| {
                item.as_ref()
                    .filter(|item| item.kind == ItemKind::File)
                    .map(|item| item.size)
            };
            let add = |volume: &mut Volume, size: Option<u64>| {
                if let Some(size) = size {
                    volume.files += 1;
                    volume.bytes += size;
                }
            };
            match row.action {
                SyncAction::None => {}
                SyncAction::CopyToRight => add(&mut summary.copy_to_right, file(&row.left)),
                SyncAction::CopyToLeft => add(&mut summary.copy_to_left, file(&row.right)),
                SyncAction::DeleteRight => summary.delete_right += 1,
                SyncAction::DeleteLeft => summary.delete_left += 1,
            }
        }
        summary
    }

    /// Changes the action of row `index`.
    ///
    /// # Errors
    ///
    /// `sync_action_invalid`: no such row, or the row does not allow the action
    /// ([`SyncRow::allows`]).
    pub fn set_action(&mut self, index: usize, action: SyncAction) -> Result<(), EngineError> {
        match self.rows.get_mut(index) {
            Some(row) if row.allows(action) => {
                row.action = action;
                Ok(())
            }
            _ => Err(EngineError::Compare(CompareError::SyncActionInvalid {
                row: index,
                action,
            })),
        }
    }

    /// What `compare.dirs` answers: the summary and at most `limit` rows that pass `show`.
    #[must_use]
    pub fn comparison(&self, show: RowFilter, limit: usize) -> DirComparison {
        let mut passing = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| show.passes(row));
        let rows = passing
            .by_ref()
            .take(limit)
            .map(|(index, row)| ShownRow {
                index,
                row: row.clone(),
            })
            .collect();
        DirComparison {
            left: self.left.clone(),
            right: self.right.clone(),
            summary: self.summary(),
            skipped: self.skipped,
            rows,
            truncated: passing.next().is_some(),
        }
    }
}

/// The parameters of `compare.dirs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DirCompareRequest {
    /// The left directory: absolute, or relative to the left panel's; the left panel's when
    /// `None`.
    pub left: Option<String>,
    /// The right directory: absolute, or relative to the right panel's; the right panel's when
    /// `None`.
    pub right: Option<String>,
    pub options: SyncOptions,
    /// Which rows the answer lists.
    pub show: RowFilter,
    /// At most this many rows in the answer.
    pub limit: usize,
}

impl Default for DirCompareRequest {
    fn default() -> Self {
        Self {
            left: None,
            right: None,
            options: SyncOptions::default(),
            show: RowFilter::default(),
            limit: DIR_COMPARE_LIMIT,
        }
    }
}

/// A row as `compare.dirs` lists it, with its index in the whole plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownRow {
    pub index: usize,
    #[serde(flatten)]
    pub row: SyncRow,
}

/// What `compare.dirs` answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirComparison {
    pub left: VfsPath,
    pub right: VfsPath,
    pub summary: SyncSummary,
    pub skipped: u64,
    pub rows: Vec<ShownRow>,
    /// More rows passed the filter than the limit let through.
    pub truncated: bool,
}

impl DirComparison {
    /// Whether something in either tree was not compared: the rows are not all there is.
    #[must_use]
    pub fn incomplete(&self) -> bool {
        self.skipped > 0 || self.summary.not_compared > 0
    }
}

#[cfg(test)]
#[path = "sync_tests.rs"]
mod tests;
