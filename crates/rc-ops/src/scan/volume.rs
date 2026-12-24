//! The question before anything is loaded: how many files of a server or a plugin's drive a check
//! would read, and how much that is.

use std::path::Path;

use rc_scan::Reason;
use rc_vfs::{BackendId, EntryKind, VfsPath};
use serde::{Deserialize, Serialize};

use super::{Scanning, read::kept_out, walk::Planned};
use crate::{
    Answer, Question,
    runner::{Runner, Stop},
};

/// What a virus check would load over the network ([`Question::ScanVolume`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanVolume {
    /// The first of the marked entries; for entries of an archive the archive file.
    pub place: VfsPath,
    /// The files that are loaded whole, those of `unsized_files` included. Files over `limit`,
    /// links and the like are not among them.
    pub files: u64,
    /// The size of `files` together, as the server or the drive states it.
    pub bytes: u64,
    /// How many of `files` have the size 0, which also stands for a size that is not known: each
    /// is read up to `limit` bytes.
    pub unsized_files: u64,
    /// The largest file that is checked, in bytes.
    pub limit: u64,
    /// Entries of archives are checked on their own: what is an archive is read again for its list
    /// and its entries, so more than `bytes` may be loaded.
    pub archives: bool,
    /// Files over `limit`. Without `archives` nothing of them is loaded; with it, those that are
    /// archives are read for their entries.
    pub larger_files: u64,
    pub larger_bytes: u64,
}

impl ScanVolume {
    fn new(place: VfsPath, limit: u64, archives: bool) -> Self {
        Self {
            place,
            files: 0,
            bytes: 0,
            unsized_files: 0,
            limit,
            archives,
            larger_files: 0,
            larger_bytes: 0,
        }
    }

    /// Counts a file of `size` bytes.
    fn add(&mut self, size: u64) {
        if size > self.limit {
            self.larger_files += 1;
            self.larger_bytes = self.larger_bytes.saturating_add(size);
            return;
        }
        self.files += 1;
        self.bytes = self.bytes.saturating_add(size);
        self.unsized_files += u64::from(size == 0);
    }

    /// Whether the check would load anything.
    fn loads(&self) -> bool {
        self.files > 0 || (self.archives && self.larger_files > 0)
    }
}

impl Runner {
    /// Asks whether `files` may be loaded, where they come over a network. Nothing of a file was
    /// opened so far.
    pub(super) async fn ask_for_files(
        &mut self,
        scans: &Scanning,
        sources: &[VfsPath],
        files: &[Planned],
        (limit, archives): (u64, bool),
    ) -> Result<(), Stop> {
        let Some(first) = sources.first().filter(|_| self.is_far()) else {
            return Ok(());
        };
        let mut volume = ScanVolume::new(first.clone(), limit, archives);
        for file in files {
            match kept_out(&file.entry, limit) {
                None | Some(Reason::TooLarge) => volume.add(file.entry.size),
                Some(_) => {}
            }
        }
        self.ask_volume(scans, volume).await
    }

    /// Asks whether the archive file the marked entries lie in may be loaded, where it comes over
    /// a network: its list alone reads it already, so its whole size is what is known beforehand.
    pub(super) async fn ask_for_archive(
        &mut self,
        scans: &Scanning,
        limit: u64,
    ) -> Result<(), Stop> {
        let BackendId::Archive { outer, .. } = self.src_id.clone() else {
            return Ok(());
        };
        if !self.is_far() {
            return Ok(());
        }
        let size = self.archive_file_size(&outer.path).await?;
        // The archive is one file, read as often as its format asks for.
        let volume = ScanVolume {
            files: 1,
            bytes: size,
            unsized_files: u64::from(size == 0),
            ..ScanVolume::new(*outer, limit, true)
        };
        self.ask_volume(scans, volume).await
    }

    /// The size of the archive file `path`, 0 when it is not known.
    async fn archive_file_size(&self, path: &Path) -> Result<u64, Stop> {
        let looked = self.job.control.or_cancel(self.dst.stat(path)).await?;
        Ok(match looked {
            Ok(entry) if entry.kind == EntryKind::File => entry.size,
            _ => 0,
        })
    }

    /// "No" ends the job as cancelled. Switching the virus check off closes the question too.
    async fn ask_volume(&mut self, scans: &Scanning, volume: ScanVolume) -> Result<(), Stop> {
        if !volume.loads() {
            return Ok(());
        }
        match self.ask(Question::ScanVolume(volume)).await? {
            Answer::ScanVolume { load: true } => self.still_on(scans).await,
            _ => Err(Stop::Cancelled),
        }
    }
}

#[cfg(test)]
#[path = "volume_tests.rs"]
mod tests;
