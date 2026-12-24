//! The listing of an archive, scanned once and cached until the archive file's size or time
//! changes. Whether it changed is a look at the archive file (`stat`) before each listing and
//! read - a request of its own on a server; an archive read in one go
//! ([`ArchiveFs::holding_stamp`], RC-120-27) takes one look for the reads in quick succession.

use std::{
    sync::{Arc, MutexGuard},
    time::{Duration, Instant, SystemTime},
};

use super::{
    ArchiveFormat, ArchiveFs, ArchivePassword, ArchiveSettings, WORK, rar, sevenz_format,
    single::{self, Outer},
    source::Source,
    tar_format,
    tree::{RawEntry, Tree},
    zip_format,
};
use crate::recover::LockOrRecover as _;
use crate::{Result, VfsError, work::blocking};

/// The tree of the archive file as it was when scanned.
pub(super) struct Cached {
    stamp: Stamp,
    tree: Arc<Tree>,
    /// When the archive file was last looked at and found as `stamp` says.
    looked: Instant,
}

/// What tells that the archive file changed: its size and time, as the backend it lies on states
/// them (a link's are its target's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub size: u64,
    pub modified: Option<SystemTime>,
}

impl ArchiveFs {
    /// The tree, scanned again when the archive file changed since the last scan.
    pub(super) async fn tree(&self) -> Result<Arc<Tree>> {
        Ok(self.current().await?.0)
    }

    /// The tree and the state of the archive file it was scanned from. Within the hold of the
    /// last look ([`ArchiveFs::holding_stamp`]) the cached tree is taken without another.
    pub(super) async fn current(&self) -> Result<(Arc<Tree>, Stamp)> {
        if let Some(held) = self.held() {
            return Ok(held);
        }
        let looked = Instant::now();
        let outer = self.outer.stat(&self.archive).await?;
        if outer.is_dir_like() {
            return Err(VfsError::IsADirectory {
                path: self.archive.clone(),
            });
        }
        let stamp = Stamp {
            size: outer.size,
            modified: outer.modified,
        };
        let cached = self
            .slot()
            .as_mut()
            .filter(|cached| cached.stamp == stamp)
            .map(|cached| {
                cached.looked = looked;
                Arc::clone(&cached.tree)
            });
        if let Some(tree) = cached {
            return Ok((tree, stamp));
        }
        let (limits, archive) = (self.settings.limits, self.archive.clone());
        if let ArchiveFormat::Plugin { format } = self.format {
            // A plugin is asked from the runtime, not from a blocking task; its listing takes
            // the same budget and builds the same tree.
            let raws = self.plugin_scan(format, stamp).await?;
            let build = move || Tree::build(raws, &limits, &archive);
            let tree = Arc::new(blocking(WORK, &self.archive, build).await?);
            *self.slot() = Some(Cached {
                stamp,
                tree: Arc::clone(&tree),
                looked,
            });
            return Ok((tree, stamp));
        }
        let scan = Scan {
            // The size just looked at: the scan's budget needs no look of its own.
            source: Source::new(Arc::clone(&self.outer), &self.archive)?.with_len(outer.size),
            format: self.format,
            settings: self.settings.clone(),
            password: self.password.clone(),
            outer: Outer {
                name: outer.name,
                size: outer.size,
                modified: outer.modified,
            },
        };
        let build = move || Tree::build(scan.run()?, &limits, &archive);
        let tree = Arc::new(blocking(WORK, &self.archive, build).await?);
        *self.slot() = Some(Cached {
            stamp,
            tree: Arc::clone(&tree),
            looked,
        });
        Ok((tree, stamp))
    }

    /// The cached tree while the last look at the archive file is younger than the hold; never
    /// without one.
    fn held(&self) -> Option<(Arc<Tree>, Stamp)> {
        if self.hold == Duration::ZERO {
            return None;
        }
        self.slot()
            .as_ref()
            .filter(|cached| cached.looked.elapsed() < self.hold)
            .map(|cached| (Arc::clone(&cached.tree), cached.stamp))
    }

    fn slot(&self) -> MutexGuard<'_, Option<Cached>> {
        self.cache.lock_or_recover("archive.cache")
    }
}

/// A listing scan, run as a blocking task.
struct Scan {
    source: Source,
    format: ArchiveFormat,
    settings: ArchiveSettings,
    password: Option<ArchivePassword>,
    outer: Outer,
}

impl Scan {
    fn run(self) -> Result<Vec<RawEntry>> {
        let Self {
            source,
            format,
            settings,
            password,
            outer,
        } = self;
        match format {
            ArchiveFormat::Zip => zip_format::scan(&source, &settings),
            ArchiveFormat::SevenZ => sevenz_format::scan(&source, &settings, password.as_ref()),
            ArchiveFormat::Tar { compression } => tar_format::scan(&source, compression, &settings),
            ArchiveFormat::Single { compression } => {
                single::scan(&source, compression, &settings, &outer)
            }
            ArchiveFormat::Rar => rar::scan(&source, &settings),
            // Listed by its plugin (`plugin.rs`), never here.
            ArchiveFormat::Plugin { .. } => Err(VfsError::Unsupported {
                path: source.path().to_path_buf(),
                operation: "scanning a plugin's archive format as a built-in one",
            }),
        }
    }
}

#[cfg(test)]
#[path = "cache_tests.rs"]
mod tests;
