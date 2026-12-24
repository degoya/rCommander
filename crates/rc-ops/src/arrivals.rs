//! The files that are new on this computer once a job is over (RC-130-66): what it unpacked, and
//! what it copied or moved from a server or a plugin's drive. The engine has them checked for
//! viruses in a job of their own ([`crate::Queue::check_arrived`]), so the copy is no slower and a
//! scanner's failure is none of the copy's.
//!
//! The [`NewFiles`] hook is asked once, as the job begins; unless it wants them no list is kept.
//! Then every file is noted where it gets its Mark-of-the-Web, under the name it has there: a
//! skipped one never is, and a cancelled or failed job hands over what was complete. The list is
//! not kept across a restart.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use async_trait::async_trait;
use rc_vfs::{BackendId, VfsPath};
use serde::{Deserialize, Serialize};

use crate::{JobKind, runner::Runner, scan::base};

/// How files came to this computer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Arrival {
    /// Out of an archive: unpacked, or copied out of its panel.
    pub unpacked: bool,
    /// From a server or a plugin's drive; an archive that lies there counts too. Shares and
    /// portable devices do not.
    pub downloaded: bool,
}

impl Arrival {
    /// How `kind` brings files to this computer; `None` when it brings none.
    fn of(kind: &JobKind) -> Option<Self> {
        let (source, target, unpacks) = match kind {
            JobKind::Copy { sources, target } | JobKind::Move { sources, target } => {
                (sources.first()?, target, false)
            }
            JobKind::CopyAs { source, target } | JobKind::MoveAs { source, target } => {
                (source, target, false)
            }
            JobKind::Extract {
                archives, target, ..
            } => (archives.first()?, target, true),
            _ => return None,
        };
        let from = base(&source.backend);
        let how = Self {
            unpacked: unpacks || matches!(source.backend, BackendId::Archive { .. }),
            downloaded: from.is_server() || from.is_plugin(),
        };
        (target.backend == BackendId::Local && (how.unpacked || how.downloaded)).then_some(how)
    }

    fn and(self, other: Self) -> Self {
        Self {
            unpacked: self.unpacked || other.unpacked,
            downloaded: self.downloaded || other.downloaded,
        }
    }
}

/// The files one operation brought, once all its jobs are over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrived {
    pub how: Arrival,
    /// An MCP call submitted the operation: what checks its files reads what MCP may read only.
    pub guarded: bool,
    files: Vec<PathBuf>,
}

/// Who wants to know of new files: the engine, for its check after unpacking and downloading.
#[async_trait]
pub trait NewFiles: Send + Sync {
    /// Whether to note the files of a job that begins now.
    async fn wanted(&self, how: Arrival) -> bool;
    /// The operation is over, and at least one of its files is there. The job has ended already:
    /// nothing that happens here changes how.
    async fn arrived(&self, arrived: Arrived);
}

impl Arrived {
    fn new(how: Arrival, guarded: bool) -> Self {
        Self {
            how,
            guarded,
            files: Vec::new(),
        }
    }

    /// The files of both jobs of one operation.
    pub(crate) fn join(&mut self, other: Self) {
        self.how = self.how.and(other.how);
        self.guarded |= other.guarded;
        self.files.extend(other.files);
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The virus check of these files and nothing beside them.
    pub(crate) fn into_check(mut self) -> JobKind {
        self.files.sort();
        self.files.dedup();
        JobKind::Scan {
            sources: vec![VfsPath::local(common_folder(&self.files))],
            archives: false,
            written: Some(WrittenFiles {
                count: self.files.len(),
                files: Arc::new(self.files),
            }),
        }
    }
}

/// The folder all of the sorted `files` lie in or below.
fn common_folder(files: &[PathBuf]) -> PathBuf {
    let (Some(first), Some(last)) = (files.first(), files.last()) else {
        return PathBuf::new();
    };
    let folder = first.parent().unwrap_or(first);
    // Sorted, whatever the first and the last share, all of them share.
    folder
        .components()
        .zip(last.components())
        .take_while(|(one, other)| one == other)
        .map(|(one, _)| one)
        .collect()
}

/// The new files a check is about. A job's snapshot is copied often, so the names are shared, and
/// its serde form has their number alone.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrittenFiles {
    pub count: usize,
    #[serde(skip)]
    files: Arc<Vec<PathBuf>>,
}

impl WrittenFiles {
    /// Each file as a source of the check.
    pub(crate) fn sources(&self) -> Vec<VfsPath> {
        self.files.iter().map(VfsPath::local).collect()
    }
}

impl Runner {
    /// Begins a list of the files `kind` brings to this computer, when they are wanted.
    pub(crate) async fn note_arrivals(&mut self, kind: &JobKind) {
        let (Some(hook), Some(how)) = (self.new_files.clone(), Arrival::of(kind)) else {
            return;
        };
        if hook.wanted(how).await {
            self.arrived = Some(Arrived::new(how, self.options.read_guarded));
        }
    }

    /// The file `path` is complete on the target.
    pub(crate) fn has_arrived(&mut self, path: &Path) {
        if let Some(arrived) = &mut self.arrived {
            arrived.files.push(path.to_path_buf());
        }
    }
}

#[cfg(test)]
#[path = "arrivals_tests.rs"]
mod tests;
