//! The backends a job works on, and whether it can work at all: what [`Queue::submit`] refuses
//! before a job is accepted.

use rc_vfs::{BackendId, VfsError};

use super::{
    Backend, Queue, one_backend,
    placement::{check_placement, check_placement_as},
    same_files,
};
use crate::{DeleteMode, JobKind, OpsError, pack::check_own_archives, pack::plugin::check_sources};

impl Queue {
    /// The source backend (with its id) and the target backend of a job that can work.
    pub(super) fn check(
        &self,
        kind: &JobKind,
    ) -> Result<((BackendId, Backend), Backend), OpsError> {
        match kind {
            JobKind::Move { sources, .. }
                if sources
                    .first()
                    .is_some_and(|source| matches!(source.backend, BackendId::Archive { .. })) =>
            {
                // An archive is read-only: F6 out of it is refused (RC-030-03), F5 copies.
                Err(OpsError::Vfs(VfsError::Unsupported {
                    path: sources[0].path.clone(),
                    operation: "moving out of an archive",
                }))
            }
            JobKind::Copy { sources, target } | JobKind::Move { sources, target } => {
                let source_id = one_backend(sources)?;
                let source = self.backend(&source_id)?;
                let destination = self.backend(&target.backend)?;
                if same_files(&source_id, &target.backend) {
                    let case_sensitive = source.vfs.capabilities().case_sensitive;
                    for source in sources {
                        check_placement(&source.path, &target.path, case_sensitive)?;
                    }
                }
                Ok(((source_id, source), destination))
            }
            JobKind::Delete { sources, mode } => {
                let source_id = one_backend(sources)?;
                let source = self.backend(&source_id)?;
                if *mode == DeleteMode::Trash && source.trash.is_none() {
                    return Err(OpsError::TrashUnavailable {
                        path: sources[0].path.clone(),
                    });
                }
                Ok(((source_id, source.clone()), source))
            }
            JobKind::Scan { sources, .. } => {
                crate::scan::check_place(sources)?;
                if self.hooks().scans.is_none() {
                    return Err(OpsError::ScanNoScanner {
                        reason: rc_scan::Reason::NoScanner,
                    });
                }
                let source_id = one_backend(sources)?;
                // An archive is opened by the check itself, on what its file lies on.
                let source = match &source_id {
                    BackendId::Archive { outer, .. } => self.backend(&outer.backend)?,
                    other => self.backend(other)?,
                };
                Ok(((source_id, source.clone()), source))
            }
            JobKind::Rename { dir, steps, .. } => {
                crate::rename::check_steps(steps)?;
                let backend = self.backend(&dir.backend)?;
                Ok(((dir.backend.clone(), backend.clone()), backend))
            }
            JobKind::Mkdir { path: dir }
            | JobKind::TestArchive { archive: dir }
            | JobKind::ChecksumCreate { dir, .. }
            | JobKind::ChecksumVerify { file: dir } => {
                let backend = self.backend(&dir.backend)?;
                Ok(((dir.backend.clone(), backend.clone()), backend))
            }
            JobKind::CopyAs { source, target } | JobKind::MoveAs { source, target } => {
                let name = target
                    .path
                    .file_name()
                    .filter(|_| target.path.parent().is_some())
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                crate::check_name(&name)?;
                let source_backend = self.backend(&source.backend)?;
                let destination = self.backend(&target.backend)?;
                if same_files(&source.backend, &target.backend) {
                    let case_sensitive = source_backend.vfs.capabilities().case_sensitive;
                    let moving = matches!(kind, JobKind::MoveAs { .. });
                    check_placement_as(&source.path, &target.path, case_sensitive, moving)?;
                }
                Ok(((source.backend.clone(), source_backend), destination))
            }
            JobKind::Extract {
                archives: sources,
                target,
                ..
            } => {
                let source_id = one_backend(sources)?;
                let source = self.backend(&source_id)?;
                Ok(((source_id, source), self.backend(&target.backend)?))
            }
            JobKind::Pack {
                sources,
                target,
                settings,
                ..
            } => {
                let source_id = one_backend(sources)?;
                check_sources(settings.format, &source_id, &target.path)?;
                let source = self.backend(&source_id)?;
                // The archive writers need a local file (a 7z is written with seeks).
                if target.backend != BackendId::Local {
                    return Err(OpsError::Vfs(VfsError::Unsupported {
                        path: target.path.clone(),
                        operation: "packing onto this file system",
                    }));
                }
                let destination = self.backend(&target.backend)?;
                let case_sensitive = destination.vfs.capabilities().case_sensitive;
                check_own_archives(sources, target, settings, case_sensitive)?;
                Ok(((source_id, source), destination))
            }
            JobKind::ArchiveUpdate {
                archive,
                add,
                remove,
                ..
            } => crate::update::check(self, archive, add, remove),
            JobKind::Split { source, target, .. }
            | JobKind::Combine {
                first: source,
                target,
                ..
            } => {
                let source_backend = self.backend(&source.backend)?;
                Ok((
                    (source.backend.clone(), source_backend),
                    self.backend(&target.backend)?,
                ))
            }
        }
    }
}
