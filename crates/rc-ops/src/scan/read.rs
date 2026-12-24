//! One file of a virus check: read whole into memory, shown to the scanner, looked at again.

use std::{path::Path, sync::Arc};

use rc_scan::{Reason, Sample, Scanned, Scanner};
use rc_vfs::{Entry, EntryKind, Vfs, VfsError};
use tokio::io::AsyncReadExt as _;

use super::{
    failure::result_of,
    one_file::OneFile,
    place::{Link, Place},
    report::ScanResult,
    walk::Planned,
};
use crate::{
    control::Cancelled,
    resume::is_backend_lost,
    runner::{Runner, Stop},
};

/// The scanner at work and how it is doing.
pub(super) struct Asking {
    pub(super) scanner: Arc<dyn Scanner>,
    /// The largest content it takes now.
    pub(super) limit: u64,
    /// It failed at the last file it was asked about and was looked for anew.
    pub(super) suspect: bool,
    /// It failed again: nothing more is asked, the rest is not checked for this reason.
    pub(super) gave_up: Option<Reason>,
    /// What each part of a file is read through.
    pub(super) buffer: Vec<u8>,
    /// The connection to the files' server.
    pub(super) link: Link,
}

/// How the check of one file ends early.
enum Ended {
    Stop(Stop),
    /// The connection broke, or a drive did not answer.
    Lost(VfsError),
    Known(ScanResult),
}

impl From<Cancelled> for Ended {
    fn from(_: Cancelled) -> Self {
        Self::Stop(Stop::Cancelled)
    }
}

impl From<Reason> for Ended {
    fn from(reason: Reason) -> Self {
        Self::Known(reason.into())
    }
}

impl From<VfsError> for Ended {
    fn from(error: VfsError) -> Self {
        if is_backend_lost(&error) {
            Self::Lost(error)
        } else {
            Self::Known(result_of(&error))
        }
    }
}

impl Runner {
    /// Checks one file at `place`, from its start again after a server's connection broke. What was
    /// read only in part is never "no finding".
    pub(super) async fn check_again(
        &mut self,
        asking: &mut Asking,
        place: &mut Place,
        file: &mut Planned,
    ) -> Result<ScanResult, Stop> {
        let start = self.progress.bytes_done;
        let mut retries = 0;
        loop {
            if asking.link.gone {
                return Ok(Reason::Unreadable.into());
            }
            let error = match self.check_file(asking, place, file).await {
                Ok(result) | Err(Ended::Known(result)) => {
                    asking.link.holds();
                    return Ok(result);
                }
                Err(Ended::Stop(stop)) => return Err(stop),
                Err(Ended::Lost(error)) => error,
            };
            self.progress.restart_file(start);
            if !self.again(&mut asking.link, &mut retries, &error).await? {
                return Ok(result_of(&error));
            }
            *place = self.place_again(place);
        }
    }

    /// Checks one file; `file.entry` is what it was right before the reading.
    async fn check_file(
        &mut self,
        asking: &mut Asking,
        place: &Place,
        file: &mut Planned,
    ) -> Result<ScanResult, Ended> {
        if let Some(reason) = asking.gave_up {
            return Err(reason.into());
        }
        let src = Arc::clone(&place.vfs);
        // Looked at again: what was a file when it was listed may be a link or a pipe by now.
        let looked = self.job.control.or_cancel(src.stat(&file.path)).await?;
        let announced = file.entry.size;
        file.entry = looked?;
        // Over a network no more is loaded than the question said.
        let more = announced > 0 && file.entry.size > announced;
        if let Some(reason) = kept_out(&file.entry, asking.limit) {
            return Err(reason.into());
        }
        if more && self.is_far() {
            return Err(Reason::Changed.into());
        }
        // An agent's check reads nothing its guard keeps from it, judged right before the opening.
        if self.admit_on(&place.id, &file.path).await.is_err() {
            return Err(Reason::KeptFromAgents.into());
        }
        let bytes = self.read_whole(asking, place, file).await?;
        let unsized_file = file.entry.size == 0 && place.may_not_know_sizes();
        let whole = unsized_file || bytes.len() as u64 == file.entry.size;
        let bytes = Arc::new(bytes);
        let sample = Sample {
            name: file
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            unit: file.unit,
            bytes: Arc::clone(&bytes),
        };
        let answer = self.ask_scanner(asking, sample).await?;
        if answer != Scanned::Clear {
            return Ok(answer.into());
        }
        let after = self.job.control.or_cancel(src.stat(&file.path)).await??;
        let same = whole
            && after.kind == EntryKind::File
            && after.size == file.entry.size
            && after.modified == file.entry.modified;
        if !same {
            return Err(Reason::Changed.into());
        }
        if unsized_file && !self.ends_there(place, &file.path, bytes.len()).await? {
            return Err(Reason::Unreadable.into());
        }
        // The scanner cannot look into what is encrypted, and does not always say so.
        let hidden = self.hidden_inside(place, &file.path, bytes).await?;
        Ok(hidden.unwrap_or(ScanResult::Clear))
    }

    /// Whether the file at `path`, whose drive tells no size, really ends after the `read` bytes. A
    /// plugin that breaks off answers as at the end of a file, and with no size nothing else tells
    /// the two apart: it is asked once more, for what is behind. A server needs none of this, its
    /// protocol says when a file was sent whole. A drive that cannot say makes no "no finding".
    async fn ends_there(&self, place: &Place, path: &Path, read: usize) -> Result<bool, Ended> {
        if place.id.is_server() {
            return Ok(true);
        }
        let src = Arc::clone(&place.vfs);
        let control = &self.job.control;
        let mut rest = control
            .or_cancel(src.open_read_at(path, read as u64))
            .await??;
        let mut behind = [0_u8; 1];
        let more = control.or_cancel(rest.read(&mut behind)).await?;
        Ok(more.map_err(|error| VfsError::from_io(error, path))? == 0)
    }

    /// `file`, an archive on a server that cannot seek, loaded whole and held as the one file of a
    /// file system; `None` when it cannot be held. The inner error is a broken connection.
    pub(super) async fn held_in_memory(
        &mut self,
        asking: &mut Asking,
        file: &Planned,
    ) -> Result<rc_vfs::Result<Option<Arc<dyn Vfs>>>, Stop> {
        if file.entry.size > asking.limit {
            return Ok(Ok(None));
        }
        let place = self.src_place();
        let start = self.progress.bytes_done;
        let read = self.read_whole(asking, &place, file).await;
        // Its bytes were counted when the scanner got them.
        self.progress.restart_file(start);
        match read {
            Ok(bytes) => {
                let held: Arc<dyn Vfs> = Arc::new(OneFile::new(&file.path, Arc::new(bytes)));
                Ok(Ok(Some(held)))
            }
            Err(Ended::Known(_)) => Ok(Ok(None)),
            Err(Ended::Lost(error)) => Ok(Err(error)),
            Err(Ended::Stop(stop)) => Err(stop),
        }
    }

    /// The whole content of `file` as it was looked at; one that grew is read on up to the scanner's
    /// limit, but over a network not past the size the question was about. A pause waits for the
    /// file's end.
    async fn read_whole(
        &mut self,
        asking: &mut Asking,
        place: &Place,
        file: &Planned,
    ) -> Result<Vec<u8>, Ended> {
        let (path, size): (&Path, u64) = (&file.path, file.entry.size);
        let held_to = (self.is_far() && size > 0).then_some(size);
        let src = Arc::clone(&place.vfs);
        let mut reader = self.job.control.or_cancel(src.open_read(path)).await??;
        let mut bytes = Vec::new();
        make_room(&mut bytes, usize::try_from(size).unwrap_or(usize::MAX))?;
        loop {
            let read = reader.read(&mut asking.buffer);
            let read = self
                .job
                .control
                .or_cancel(read)
                .await?
                .map_err(|error| VfsError::from_io(error, path))?;
            if read == 0 {
                return Ok(bytes);
            }
            let so_far = (bytes.len() + read) as u64;
            if so_far > asking.limit {
                return Err(Reason::TooLarge.into());
            }
            if held_to.is_some_and(|size| so_far > size) {
                return Err(Reason::Changed.into());
            }
            make_room(&mut bytes, read)?;
            bytes.extend_from_slice(&asking.buffer[..read]);
            self.progress.count(read as u64);
            self.tick(false);
        }
    }

    /// Asks the scanner about `sample`. When it fails, it is looked for anew and asked once more -
    /// but not after a timeout, which may be this file's doing; when it fails at the next file too,
    /// it is given up, so a scanner that is gone costs no wait per file.
    async fn ask_scanner(&self, asking: &mut Asking, sample: Sample) -> Result<Scanned, Cancelled> {
        let control = &self.job.control;
        let first = control
            .or_cancel(asking.scanner.scan(sample.clone()))
            .await?;
        let Some(reason) = broken(&first) else {
            asking.suspect = false;
            return Ok(first);
        };
        if asking.suspect {
            asking.gave_up = Some(reason);
            return Ok(first);
        }
        asking.suspect = true;
        match control.or_cancel(asking.scanner.info()).await? {
            Err(reason) => {
                asking.gave_up = Some(reason);
                Ok(Scanned::Unchecked(reason))
            }
            Ok(info) => {
                // Never above what the job began with: the question named that one.
                asking.limit = asking.limit.min(info.limit);
                if reason == Reason::ScannerTimeout {
                    return Ok(first);
                }
                let again = control.or_cancel(asking.scanner.scan(sample)).await?;
                asking.suspect = broken(&again).is_some();
                Ok(again)
            }
        }
    }
}

/// Why a file is not even opened; `None` when it is.
pub(super) fn kept_out(entry: &Entry, limit: u64) -> Option<Reason> {
    match entry.kind {
        EntryKind::Symlink { .. } => Some(Reason::Link),
        EntryKind::Other => Some(Reason::NotAFile),
        EntryKind::Dir => Some(Reason::Changed),
        EntryKind::File if entry.attributes.cloud_only => Some(Reason::CloudOnly),
        EntryKind::File if entry.size > limit => Some(Reason::TooLarge),
        EntryKind::File => None,
    }
}

/// The scanner's own failure in its answer, which another file may meet as well.
fn broken(scanned: &Scanned) -> Option<Reason> {
    match scanned {
        Scanned::Unchecked(
            reason @ (Reason::NoScanner
            | Reason::ScannerRefused
            | Reason::ScannerTimeout
            | Reason::ScannerAnswer),
        ) => Some(*reason),
        _ => None,
    }
}

/// Room for `more` bytes. A computer without the memory for a file leaves it unchecked instead of
/// ending the program.
fn make_room(bytes: &mut Vec<u8>, more: usize) -> Result<(), Reason> {
    // Exact for the first request, a file's whole size.
    let room = if bytes.is_empty() {
        bytes.try_reserve_exact(more)
    } else {
        bytes.try_reserve(more)
    };
    room.map_err(|error| {
        tracing::warn!(%error, "a file for the virus check does not fit into memory");
        Reason::Unreadable
    })
}
