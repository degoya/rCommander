//! What a check does with an archive: it looks whether a file the scanner found nothing in hides
//! encrypted entries, and - where that was asked for - checks every entry on its own.
//!
//! An archive is a foreign file. It is read through [`ArchiveFs`] alone, whose limits for entries,
//! names, depth, headers, sizes and decoder memory hold here as for a panel; nothing is unpacked to
//! the disk, and one entry at a time is in memory - beside it the archive as it is, where a server
//! cannot seek in it. An archive over a limit, a damaged one and one
//! whose list is encrypted are "not checked". Entries with an unsafe name are read, as nothing is
//! written under any name. One level deep: an archive inside goes to the scanner as a file.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use rc_scan::Reason;
use rc_vfs::{
    ArchiveFormat, ArchiveFs, BackendId, Entry, EntryKind, Vfs, VfsError, VfsPath,
    detect_format_with, detect_format_within,
};
use tokio::sync::OwnedSemaphorePermit;

use super::{
    Scanning,
    failure::result_of,
    one_file::OneFile,
    place::Place,
    read::Asking,
    report::{FoundBy, ScanResult, Tally},
    walk::Planned,
};
use crate::{
    control::Cancelled,
    runner::{Runner, Stop},
};

/// What an archive holds that is no folder.
#[derive(Default)]
pub(super) struct Contents {
    /// In the archive's own order.
    entries: Vec<Planned>,
    /// Where the entries lie that are going to be read.
    walk: Vec<u64>,
    /// An entry is encrypted, also one that no list shows.
    encrypted: bool,
    /// Entries that no list shows, as the first of two with one name.
    left_out: u64,
}

/// An archive opened for the check of its entries.
pub(super) struct Inside {
    fs: Arc<ArchiveFs>,
    id: BackendId,
    contents: Contents,
}

/// The entries of `fs`, a solid block or a compressed stream being unpacked once in their order.
async fn contents_of(fs: &ArchiveFs, (unit, limit): (u64, u64)) -> rc_vfs::Result<Contents> {
    let mut contents = Contents::default();
    let mut found = Vec::new();
    let mut stack = vec![PathBuf::from("/")];
    while let Some(dir) = stack.pop() {
        for (item, position) in fs.list_ordered(&dir).await? {
            let path = dir.join(&item.entry.name);
            if item.entry.kind == EntryKind::Dir {
                stack.push(path);
                continue;
            }
            contents.encrypted |= item.info.encrypted;
            let read = item.entry.kind == EntryKind::File
                && item.entry.size <= limit
                && !item.info.encrypted;
            contents.walk.extend(position.filter(|_| read));
            let entry = item.entry;
            found.push((position, Planned { path, unit, entry }));
        }
    }
    found.sort_by_key(|(position, _)| position.unwrap_or(u64::MAX));
    contents.entries = found.into_iter().map(|(_, planned)| planned).collect();
    let left_out = fs.left_out().await?;
    contents.encrypted |= left_out.encrypted;
    contents.left_out = left_out.entries;
    Ok(contents)
}

/// Whether the archive holds an encrypted entry.
async fn holds_encrypted(fs: &ArchiveFs) -> rc_vfs::Result<bool> {
    Ok(contents_of(fs, (0, 0)).await?.encrypted)
}

/// Whether a file with this result is looked into: not one that was kept from the check, is gone,
/// or that the virus protection took away.
pub(super) fn worth_opening(entry: &Entry, result: &ScanResult) -> bool {
    let told = match result {
        ScanResult::Clear => true,
        ScanResult::Found { by, .. } => matches!(by, FoundBy::Scanner | FoundBy::Policy),
        ScanResult::Unchecked { reason } => matches!(
            reason,
            Reason::TooLarge | Reason::Encrypted | Reason::ScannerLimit | Reason::ScannerTimeout
        ),
    };
    told && entry.kind == EntryKind::File && !entry.attributes.cloud_only
}

impl Runner {
    /// Why the file at `path`, whose whole content `bytes` the scanner reported nothing about, is not
    /// checked all the same: it is an archive with encrypted entries, or one whose list cannot be
    /// read within the limits. `None` for any other file.
    ///
    /// Only the formats rCommander knows itself, and only from the memory; a RAR archive on this
    /// computer through the UnRAR program that is set up. Without that program, and elsewhere, nobody
    /// knows whether a RAR archive hides something, and the scanner need not say so.
    pub(super) async fn hidden_inside(
        &self,
        place: &Place,
        path: &Path,
        bytes: Arc<Vec<u8>>,
    ) -> Result<Option<ScanResult>, Cancelled> {
        let control = &self.job.control;
        let held: Arc<dyn Vfs> = Arc::new(OneFile::new(path, bytes));
        let limits = self.archive.limits;
        let format = control
            .or_cancel(detect_format_within(&held, path, limits))
            .await?;
        let fs = match format {
            // Nothing in them can be encrypted.
            Ok(None | Some(ArchiveFormat::Tar { .. } | ArchiveFormat::Single { .. })) => {
                return Ok(None);
            }
            Ok(Some(ArchiveFormat::Rar)) => {
                if self.archive.for_outer(&place.id).unrar.is_none() {
                    return Ok(Some(Reason::NotLookedInto.into()));
                }
                self.archive_on(&place.vfs, &place.id, path, ArchiveFormat::Rar)
            }
            // Not on this computer's disk, whatever `place` is.
            Ok(Some(format)) => {
                let in_memory = BackendId::Archive {
                    outer: Box::new(place.path(path)),
                    format,
                };
                self.archive_on(&held, &in_memory, path, format)
            }
            Err(error) => return Ok(Some(result_of(&error))),
        };
        Ok(match control.or_cancel(holds_encrypted(&fs)).await? {
            Ok(false) => None,
            Ok(true) => Some(Reason::Encrypted.into()),
            Err(error) => Some(result_of(&error)),
        })
    }

    /// Opens the marked file `path` when it is an archive, and counts its entries; `None` for any
    /// other file. The inner error says why its list cannot be read.
    pub(super) async fn open_inside(
        &mut self,
        asking: &mut Asking,
        file: &Planned,
        unit: u64,
    ) -> Result<rc_vfs::Result<Option<Inside>>, Stop> {
        // An archive kept from agents is not opened for its entries either.
        if self.admit(&file.path).await.is_err() {
            return Ok(Ok(None));
        }
        let mut retries = 0;
        let opened = loop {
            let opened = self.list_inside(asking, file, unit).await?;
            let Err(error) = &opened else {
                break opened;
            };
            if !self.again(&mut asking.link, &mut retries, error).await? {
                break opened;
            }
        };
        if let Ok(Some(inside)) = &opened {
            for entry in &inside.contents.entries {
                self.progress.add_total(entry.entry.size);
            }
        }
        Ok(opened)
    }

    async fn list_inside(
        &mut self,
        asking: &mut Asking,
        file: &Planned,
        unit: u64,
    ) -> Result<rc_vfs::Result<Option<Inside>>, Stop> {
        let path = file.path.as_path();
        let counted = (unit, asking.limit);
        let src = Arc::clone(&self.src);
        let detected = detect_format_with(&src, path, &self.archive);
        let format = match self.job.control.or_cancel(detected).await? {
            Ok(Some(format)) => format,
            Ok(None) => return Ok(Ok(None)),
            Err(error) => return Ok(Err(error)),
        };
        let id = VfsPath::archive(self.src_path(path), format, "/").backend;
        let mut fs = self.archive_on(&src, &self.src_id, path, format);
        let listed = contents_of(&fs, counted);
        let mut listed = self.job.control.or_cancel(listed).await?;
        // A server without seeking, as FTP: such an archive is read from the memory.
        let seeks = matches!(
            format,
            ArchiveFormat::Zip | ArchiveFormat::SevenZ | ArchiveFormat::Tar { .. }
        );
        if seeks && matches!(listed, Err(VfsError::Unsupported { .. })) {
            match self.held_in_memory(asking, file).await? {
                Ok(Some(held)) => {
                    fs = self.archive_on(&held, &id, path, format);
                    let again = contents_of(&fs, counted);
                    listed = self.job.control.or_cancel(again).await?;
                }
                Ok(None) => {}
                Err(error) => return Ok(Err(error)),
            }
        }
        Ok(listed.map(|contents| Some(Inside { fs, id, contents })))
    }

    /// Entries the archive `id` stores and no list shows: they cannot be read, and are counted.
    pub(super) fn not_shown(&mut self, tally: &mut Tally, id: BackendId, entries: u64) {
        let root = VfsPath {
            backend: id,
            path: "/".into(),
        };
        let unknown = Entry::new("", EntryKind::File);
        self.settled_together(tally, root, &unknown, entries);
    }

    /// Checks every entry of `inside`, each with a line of its own.
    pub(super) async fn check_entries(
        &mut self,
        scans: &Scanning,
        turn: &mut Option<OwnedSemaphorePermit>,
        asking: &mut Asking,
        inside: Inside,
        tally: &mut Tally,
    ) -> Result<(), Stop> {
        let Inside { fs, id, contents } = inside;
        tally.known += contents.entries.len() as u64;
        self.not_shown(tally, id.clone(), contents.left_out);
        fs.expect_reads(contents.walk);
        let mut place = Place {
            id,
            vfs: Arc::clone(&fs) as Arc<dyn Vfs>,
        };
        let mut done = Ok(());
        for mut entry in contents.entries {
            let checked = self
                .check_next(scans, turn, asking, (&mut place, &mut entry))
                .await;
            match checked {
                Ok(checked) => {
                    self.put_down(tally, place.path(&entry.path), &entry.entry, checked);
                }
                Err(stop) => {
                    done = Err(stop);
                    break;
                }
            }
        }
        // The archive file is let go of at once, whatever the end.
        fs.close_sessions();
        done
    }
}

/// The reason in the place of "no finding" when the list of an archive the scanner had whole says
/// that it did not see everything.
pub(super) fn not_all_seen(
    result: ScanResult,
    opened: &rc_vfs::Result<Option<Inside>>,
) -> ScanResult {
    if result != ScanResult::Clear {
        return result;
    }
    match opened {
        Ok(Some(inside)) if inside.contents.encrypted => Reason::Encrypted.into(),
        Ok(_) => result,
        Err(error) => result_of(error),
    }
}

#[cfg(test)]
#[path = "inside_tests.rs"]
mod tests;
