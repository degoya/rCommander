//! The walk over both trees that builds a [`SyncPlan`].

use std::{
    cmp::Ordering,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use rc_vfs::{Entry, EntryKind, Listed, TargetKind};
use tokio_util::sync::CancellationToken;

use super::{
    FieldSides, FieldVerdict, ItemKind, Masks, PairState, SyncAction, SyncItem, SyncOptions,
    SyncPlan, SyncRow, field,
    naming::Naming,
    proposed_action,
    unread::{mark_partial, unreadable},
};
use crate::{
    EngineError,
    compare::{Side, binary, read_failure},
    read_guard,
};

const HOUR: Duration = Duration::from_secs(3600);

/// What is still to do, depth first: a directory pair to list, or a pair that is decided
/// without listing (two files, one file, or a file against a directory).
enum Work {
    Dir {
        path: PathBuf,
        left: bool,
        right: bool,
        /// Only one side has it, and it may be among the names the other one left out.
        unsure: bool,
    },
    Pair {
        path: PathBuf,
        left: Option<SyncItem>,
        right: Option<SyncItem>,
        /// Both are plain files, no links: a content plugin may read them.
        plain: bool,
        /// As for a directory.
        unsure: bool,
    },
}

/// Compares the trees at `left` and `right` and proposes an action per row for
/// `options.mode`. Checks `cancel` before every directory and every pair of files. No plugin runs
/// here: with `options.by_field` every pair is judged without the field and says so
/// ([`crate::Engine::plan_sync`] reads it).
///
/// # Errors
///
/// A root cannot be listed or is no directory, a server or a drive stopped answering, or `cancel`
/// was cancelled. A directory below the roots that cannot be listed, and two files whose contents
/// cannot be read, are rows of their own ([`PairState::NotCompared`]); the walk goes on.
pub async fn plan(
    left: Side<'_>,
    right: Side<'_>,
    options: &SyncOptions,
    cancel: &CancellationToken,
) -> Result<SyncPlan, EngineError> {
    plan_walk(left, right, options, (false, None), cancel).await
}

/// [`plan`]; with `lone_dirs` and without `options.subdirs`, a directory only one side has still
/// gets a row, `LeftOnly` or `RightOnly`, without being listed: the folders Shift+F2 selects when
/// folders take part in the selection (RC-020-08). A directory on both sides is left out as
/// before. `fields` reads the field of `options.by_field` (RC-130-03).
///
/// # Errors
///
/// As [`plan`].
pub(crate) async fn plan_walk(
    left: Side<'_>,
    right: Side<'_>,
    options: &SyncOptions,
    (lone_dirs, mut fields): (bool, Option<FieldSides>),
    cancel: &CancellationToken,
) -> Result<SyncPlan, EngineError> {
    let walk = Walker {
        left,
        right,
        options,
        masks: Masks::parse(&options.masks),
        names: Naming::of(left, right),
        lone_dirs,
        cancel,
    };
    let mut rows: Vec<SyncRow> = Vec::new();
    let mut skipped = 0;
    let mut stack = vec![Work::Dir {
        path: PathBuf::new(),
        left: true,
        right: true,
        unsure: false,
    }];
    while let Some(work) = stack.pop() {
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        match work {
            Work::Pair {
                path,
                left,
                right,
                plain,
                unsure,
            } => {
                let fields = fields.as_mut().filter(|_| plain);
                let mut row = walk.pair(path, left, right, fields).await?;
                row.unsure = unsure;
                row.action = row.proposed(options.mode);
                rows.push(row);
            }
            Work::Dir {
                path,
                left,
                right,
                unsure,
            } => {
                let has = (left, right);
                skipped += walk.dir(path, has, unsure, &mut rows, &mut stack).await?;
            }
        }
    }
    mark_partial(&mut rows);
    Ok(SyncPlan {
        left: left.path.clone(),
        right: right.path.clone(),
        options: options.clone(),
        rows,
        skipped,
    })
}

/// One walk over both trees: what each step needs.
struct Walker<'a> {
    left: Side<'a>,
    right: Side<'a>,
    options: &'a SyncOptions,
    masks: Masks,
    names: Naming,
    lone_dirs: bool,
    cancel: &'a CancellationToken,
}

impl Walker<'_> {
    /// The row of a pair decided without listing: two files, one file, or a file against a
    /// directory.
    async fn pair(
        &self,
        path: PathBuf,
        l: Option<SyncItem>,
        r: Option<SyncItem>,
        fields: Option<&mut FieldSides>,
    ) -> Result<SyncRow, EngineError> {
        let mut by_field = None;
        let state = match (&l, &r) {
            (Some(a), Some(b)) if a.kind != b.kind => PairState::KindMismatch,
            (Some(a), Some(b)) if self.options.by_field.is_some() => {
                let (state, verdict) = self.pair_by_field(&path, a, b, fields).await?;
                by_field = Some(verdict);
                state
            }
            (Some(a), Some(b)) => self.file_state(&path, a, b).await?,
            (Some(_), None) => PairState::LeftOnly,
            _ => PairState::RightOnly,
        };
        let mut made = row(path, l, r, state, self.options);
        made.field = by_field;
        Ok(made)
    }

    /// How two files compare by the plugin's field that `fields` reads; as without it, and said so,
    /// where it tells nothing. A file the read guard of an MCP call keeps tells nothing either.
    async fn pair_by_field(
        &self,
        path: &Path,
        l: &SyncItem,
        r: &SyncItem,
        fields: Option<&mut FieldSides>,
    ) -> Result<(PairState, FieldVerdict), EngineError> {
        let sides = (self.left, self.right);
        let mut same = match fields {
            Some(fields) => fields.same(sides, path, (l, r), self.cancel).await?,
            None => None,
        };
        if same.is_some() && guarded(self.left, self.right, path).await {
            same = None;
        }
        // Equal values settle it; the files' bytes are not read for by_content then.
        let without = match same {
            Some(true) => PairState::Equal,
            _ => self.file_state(path, l, r).await?,
        };
        Ok(field::judged(same, without))
    }

    async fn file_state(
        &self,
        path: &Path,
        l: &SyncItem,
        r: &SyncItem,
    ) -> Result<PairState, EngineError> {
        let (left, right) = (self.left, self.right);
        match file_state(left, right, path, l, r, self.options, self.cancel).await {
            Err(error) => unreadable(error).map(|()| PairState::NotCompared),
            state => state,
        }
    }

    /// The directory pair `path`, on the sides `has`: both listed at once, its own row (the roots
    /// have none) into `rows`, what it holds onto `stack`. Answers the entries skipped, with the
    /// names either listing left out. `unsure`: the whole directory may have a counterpart that
    /// was left out ([`SyncRow::unsure`]), and so may everything in it.
    async fn dir(
        &self,
        path: PathBuf,
        (has_left, has_right): (bool, bool),
        unsure: bool,
        rows: &mut Vec<SyncRow>,
        stack: &mut Vec<Work>,
    ) -> Result<u64, EngineError> {
        let (on_left, on_right) = match tokio::join!(
            list(self.left, &path, has_left),
            list(self.right, &path, has_right)
        ) {
            (Ok(on_left), Ok(on_right)) => (on_left, on_right),
            (on_left, on_right) => {
                for error in [on_left.err(), on_right.err()].into_iter().flatten() {
                    // Without a root there is nothing to compare.
                    if path.as_os_str().is_empty() {
                        return Err(error);
                    }
                    unreadable(error)?;
                }
                let mut made = dir_row(&path, (has_left, has_right), true, self.options);
                made.state = PairState::NotCompared;
                made.action = SyncAction::None;
                rows.push(made);
                return Ok(0);
            }
        };
        let mut skipped = on_left.left_out + on_right.left_out;
        let mut partial = skipped > 0;
        let (hidden_left, hidden_right) = (on_left.left_out > 0, on_right.left_out > 0);
        let mut children = Vec::new();
        for (name, l, r) in self.names.pair(on_left.entries, on_right.entries) {
            // A name one side has but cannot compare (a link to a directory, a link the server
            // does not resolve) is left out on both: the other side's entry has a counterpart,
            // so it is no `RightOnly` a mirror would delete (RC-120-87). No row, as for such a
            // name on one side only: a row with one item would offer that delete by hand.
            let incomparable =
                |entry: &Option<Entry>, item: &Option<SyncItem>| entry.is_some() && item.is_none();
            let (left_item, right_item) = (l.as_ref().and_then(item), r.as_ref().and_then(item));
            if incomparable(&l, &left_item) || incomparable(&r, &right_item) {
                skipped += 1;
                partial = true;
                continue;
            }
            let file = |entry: &Option<Entry>| matches!(entry, Some(entry) if entry.kind == EntryKind::File);
            let plain = file(&l) && file(&r);
            let (l, r) = (left_item, right_item);
            let kinds = (l.as_ref().map(|i| i.kind), r.as_ref().map(|i| i.kind));
            let dir = matches!(
                kinds,
                (Some(ItemKind::Dir), None | Some(ItemKind::Dir)) | (None, Some(ItemKind::Dir))
            );
            let mismatch = matches!(kinds, (Some(a), Some(b)) if a != b);
            let wanted = if dir {
                let lone = self.lone_dirs && (l.is_none() || r.is_none());
                (self.options.subdirs || lone) && self.masks.includes_dir(&name)
            } else {
                mismatch || self.masks.includes_file(&name)
            };
            if wanted {
                children.push((name, l, r, dir, plain));
            } else {
                partial = true;
            }
        }
        if !path.as_os_str().is_empty() {
            let mut made = dir_row(&path, (has_left, has_right), partial, self.options);
            made.unsure = unsure;
            made.action = made.proposed(self.options.mode);
            rows.push(made);
        }
        // Files first, then directories, each by name; pushed in reverse to pop in order. The
        // keys are made once per entry, not twice per comparison.
        children
            .sort_by_cached_key(|(name, _, _, dir, _)| (*dir, name.to_lowercase(), name.clone()));
        for (name, l, r, dir, plain) in children.into_iter().rev() {
            let path = path.join(name);
            let unsure = unsure || (l.is_none() && hidden_left) || (r.is_none() && hidden_right);
            // Without subdirectories a directory here is a lone one: a row, never listed.
            stack.push(if dir && self.options.subdirs {
                Work::Dir {
                    path,
                    left: l.is_some(),
                    right: r.is_some(),
                    unsure,
                }
            } else {
                Work::Pair {
                    path,
                    left: l,
                    right: r,
                    plain,
                    unsure,
                }
            });
        }
        Ok(skipped)
    }
}

/// The row of a directory below the roots, on the sides `has`; `partial` when entries of it
/// were left out.
fn dir_row(
    path: &Path,
    (has_left, has_right): (bool, bool),
    partial: bool,
    options: &SyncOptions,
) -> SyncRow {
    let dir_item = || SyncItem {
        kind: ItemKind::Dir,
        size: 0,
        modified: None,
    };
    let state = match (has_left, has_right) {
        (true, true) => PairState::Equal,
        (true, false) => PairState::LeftOnly,
        _ => PairState::RightOnly,
    };
    let mut made = row(
        path.to_path_buf(),
        has_left.then(dir_item),
        has_right.then(dir_item),
        state,
        options,
    );
    made.partial = partial;
    made
}

fn row(
    path: PathBuf,
    left: Option<SyncItem>,
    right: Option<SyncItem>,
    state: PairState,
    options: &SyncOptions,
) -> SyncRow {
    SyncRow {
        path,
        left,
        right,
        state,
        action: proposed_action(state, options.mode),
        partial: false,
        unsure: false,
        field: None,
    }
}

/// The entries of `path` below a root, and how many names its listing left out; none for a side
/// that does not have the directory.
async fn list(side: Side<'_>, path: &Path, exists: bool) -> Result<Listed, EngineError> {
    if !exists {
        return Ok(Listed::default());
    }
    let dir = if path.as_os_str().is_empty() {
        side.path.path.clone()
    } else {
        side.path.path.join(path)
    };
    Ok(side.vfs.list_counted(&dir).await?)
}

/// An entry as a side of a row: files and links to files as files, directories as
/// directories. A link to a directory is not followed (it could loop), and devices, sockets
/// and dangling links have nothing to synchronize: `None`, counted as skipped and left out on
/// both sides.
fn item(entry: &Entry) -> Option<SyncItem> {
    let kind = match entry.kind {
        EntryKind::File
        | EntryKind::Symlink {
            target_kind: Some(TargetKind::File),
            ..
        } => ItemKind::File,
        EntryKind::Dir => ItemKind::Dir,
        _ => return None,
    };
    Some(SyncItem {
        kind,
        size: if kind == ItemKind::File {
            entry.size
        } else {
            0
        },
        modified: entry.modified,
    })
}

/// How two files of the same path compare.
async fn file_state(
    left: Side<'_>,
    right: Side<'_>,
    path: &Path,
    l: &SyncItem,
    r: &SyncItem,
    options: &SyncOptions,
    cancel: &CancellationToken,
) -> Result<PairState, EngineError> {
    let times = if options.ignore_date {
        None
    } else {
        compare_times(l.modified, r.modified, options)
    };
    let same_size = l.size == r.size;
    let content = if options.by_content && same_size && !guarded(left, right, path).await {
        Some(same_content(left, right, path, cancel).await?)
    } else {
        None
    };
    Ok(match (content, times) {
        (Some(true), _) => PairState::Equal,
        (_, Some(Ordering::Greater)) => PairState::LeftNewer,
        (_, Some(Ordering::Less)) => PairState::RightNewer,
        (None, _) if same_size => PairState::Equal,
        _ => PairState::Different,
    })
}

/// Which time is newer, `Equal` within the tolerance (and, with `ignore_dst_hour`, one hour
/// apart within the tolerance); `None` when a side has no time.
pub(crate) fn compare_times(
    left: Option<SystemTime>,
    right: Option<SystemTime>,
    options: &SyncOptions,
) -> Option<Ordering> {
    let (left, right) = (left?, right?);
    let (apart, newer) = match left.duration_since(right) {
        Ok(apart) => (apart, Ordering::Greater),
        Err(error) => (error.duration(), Ordering::Less),
    };
    let tolerance = Duration::from_secs(options.time_tolerance_secs.into());
    if apart <= tolerance || (options.ignore_dst_hour && apart.abs_diff(HOUR) <= tolerance) {
        Some(Ordering::Equal)
    } else {
        Some(newer)
    }
}

/// Whether the read guard of an MCP dispatch keeps either file of `path` from being read; such
/// a pair is judged by size and time only, so its rows tell nothing about the contents.
async fn guarded(left: Side<'_>, right: Side<'_>, path: &Path) -> bool {
    for side in [left, right] {
        let file = side.path.join(path);
        if let Some(guard) = read_guard::current(&file.backend)
            && guard.refuses_off_thread(&file.path).await.is_some()
        {
            return true;
        }
    }
    false
}

async fn same_content(
    left: Side<'_>,
    right: Side<'_>,
    path: &Path,
    cancel: &CancellationToken,
) -> Result<bool, EngineError> {
    let (left_path, right_path) = (left.path.join(path), right.path.join(path));
    let mut left_stream = left.vfs.open_read(&left_path.path).await?;
    let mut right_stream = right.vfs.open_read(&right_path.path).await?;
    binary::first_difference(&mut left_stream, &mut right_stream, cancel)
        .await
        .map(|difference| difference.is_none())
        .map_err(|failure| read_failure(failure, &left_path, &right_path))
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "plan_unknown_tests.rs"]
mod unknown_tests;
