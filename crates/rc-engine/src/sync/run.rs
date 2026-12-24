//! Carrying a plan out: the actions a caller chose ([`SyncPlan::assign`]) and the `rc-ops` jobs
//! that run them ([`SyncPlan::jobs`]), with what `sync.apply` (`dirs_sync_apply`) is asked.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
};

use rc_ops::{ConflictChoice, DeleteMode, ErrorPolicy, JobKind, JobOptions, JobSpec, SeenFiles};
use rc_vfs::{BackendId, Vfs};
use serde::{Deserialize, Serialize};

use super::{ItemKind, SyncAction, SyncOperation, SyncOptions, SyncPlan};
use crate::{CompareError, EngineError};

/// One row's action, named by its path below both roots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowAction {
    pub path: PathBuf,
    pub action: SyncAction,
}

/// How the jobs of a synchronization run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncRun {
    /// The plan's deletes may run; without this a plan that deletes runs nothing at all.
    pub deletes_confirmed: bool,
    /// Where deleted entries go.
    pub delete_mode: DeleteMode,
    /// The answer to every conflict of the copies (a newer or different file replaces the old
    /// one there); `None` asks for each, which only the window can answer.
    pub on_conflict: Option<ConflictChoice>,
    /// What a failing file does.
    pub on_error: ErrorPolicy,
    /// Compare BLAKE3 checksums of source and copy after each file.
    pub verify: bool,
}

/// The parameters of `sync.apply`: compare two trees again and run the chosen actions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncApplyRequest {
    /// The left directory: absolute, or relative to the left panel's; the left panel's when
    /// `None`.
    pub left: Option<String>,
    /// The right directory, likewise against the right panel.
    pub right: Option<String>,
    pub options: SyncOptions,
    /// Start from the actions the mode proposes; otherwise every row starts with none, and only
    /// the rows in `actions` act.
    pub proposed: bool,
    /// Actions by path, over the start.
    pub actions: Vec<RowAction>,
    pub run: SyncRun,
}

impl Default for SyncApplyRequest {
    fn default() -> Self {
        Self {
            left: None,
            right: None,
            options: SyncOptions::default(),
            proposed: true,
            actions: Vec::new(),
            run: SyncRun::default(),
        }
    }
}

impl SyncPlan {
    /// Sets the rows' actions: the proposed ones or none (`proposed`), then each of `actions`.
    ///
    /// # Errors
    ///
    /// `sync_row_not_found` for a path the plan has no row for, `sync_action_invalid` for an
    /// action its row cannot take; the plan is then unchanged.
    pub fn assign(&mut self, proposed: bool, actions: &[RowAction]) -> Result<(), EngineError> {
        let chosen = {
            let rows: HashMap<&std::path::Path, usize> = self
                .rows
                .iter()
                .enumerate()
                .map(|(index, row)| (row.path.as_path(), index))
                .collect();
            let mut chosen = Vec::with_capacity(actions.len());
            for wanted in actions {
                let Some(&index) = rows.get(wanted.path.as_path()) else {
                    return Err(EngineError::Compare(CompareError::SyncRowNotFound {
                        path: wanted.path.display().to_string(),
                    }));
                };
                if !self.rows[index].allows(wanted.action) {
                    return Err(EngineError::Compare(CompareError::SyncActionInvalid {
                        row: index,
                        action: wanted.action,
                    }));
                }
                chosen.push((index, wanted.action));
            }
            chosen
        };
        if !proposed {
            for row in &mut self.rows {
                row.action = SyncAction::None;
            }
        }
        for (index, action) in chosen {
            self.rows[index].action = action;
        }
        Ok(())
    }

    /// The files and folders the rows with an action were made from, on both sides, and for each
    /// delete the place of its counterpart: what the jobs go by (RC-130-26).
    #[must_use]
    pub fn seen(&self, left: &Arc<dyn Vfs>, right: &Arc<dyn Vfs>) -> SeenFiles {
        let mut seen = SeenFiles::default();
        for row in self
            .rows
            .iter()
            .filter(|row| row.action != SyncAction::None)
        {
            let (on_left, on_right) = (self.left.join(&row.path), self.right.join(&row.path));
            for (path, item) in [(&on_left, &row.left), (&on_right, &row.right)] {
                if let Some(item) = item {
                    let is_dir = item.kind == ItemKind::Dir;
                    seen.note(path.clone(), is_dir, item.size, item.modified);
                }
            }
            match row.action {
                SyncAction::DeleteLeft => seen.beside(on_left, Arc::clone(right), on_right),
                SyncAction::DeleteRight => seen.beside(on_right, Arc::clone(left), on_left),
                SyncAction::None | SyncAction::CopyToLeft | SyncAction::CopyToRight => {}
            }
        }
        seen
    }

    /// The `rc-ops` jobs that carry out the rows' actions, in the order to submit them: the
    /// queue runs the jobs of one target backend one after the other. A directory to create is
    /// left out when a copy goes into it or below it, since a copy creates its target.
    ///
    /// # Errors
    ///
    /// `sync_deletes_unconfirmed` as [`SyncPlan::operations`]: no job at all.
    pub fn jobs(&self, run: &SyncRun) -> Result<Vec<JobSpec>, EngineError> {
        let operations = self.operations(run.deletes_confirmed)?;
        // Every folder a copy goes into or below.
        let mut filled: HashSet<(BackendId, PathBuf)> = HashSet::new();
        for operation in &operations {
            if let SyncOperation::Copy { target, .. } = operation {
                for folder in target.path.ancestors() {
                    if !filled.insert((target.backend.clone(), folder.to_path_buf())) {
                        break;
                    }
                }
            }
        }
        let plain = JobOptions {
            on_error: run.on_error,
            as_seen: true,
            ..JobOptions::default()
        };
        let copies = JobOptions {
            on_conflict: run.on_conflict,
            on_error: run.on_error,
            verify: run.verify,
            as_seen: true,
            ..JobOptions::default()
        };
        let jobs = operations
            .into_iter()
            .filter_map(|operation| match operation {
                SyncOperation::Mkdir { path }
                    if filled.contains(&(path.backend.clone(), path.path.clone())) =>
                {
                    None
                }
                SyncOperation::Mkdir { path } => Some(JobSpec {
                    kind: JobKind::Mkdir { path },
                    options: plain,
                }),
                SyncOperation::Copy {
                    sources, target, ..
                } => Some(JobSpec {
                    kind: JobKind::Copy { sources, target },
                    options: copies,
                }),
                SyncOperation::Delete { sources } => Some(JobSpec {
                    kind: JobKind::Delete {
                        sources,
                        mode: run.delete_mode,
                    },
                    options: plain,
                }),
            })
            .collect();
        Ok(jobs)
    }
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
