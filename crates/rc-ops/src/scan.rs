//! The virus check (RC-130-62): every file under the sources read into memory, one after the other,
//! and given to this computer's virus scanner whole. Nothing is written, moved or deleted.
//!
//! Nobody is asked about a file: whatever keeps a file from being checked - a link, a pipe, a file over the
//! limit, a refusal to read it, a scanner that fell silent - is a line of the [`ScanReport`] with
//! its [`Reason`], never "no finding". What the scanner reports about a file that changed meanwhile
//! stays a finding.
//!
//! The scanner and the switch come through the hook [`Scans`]. Before each file the job asks whether
//! the virus check is still on; one that was switched off ends as cancelled, with the files done in
//! its report. One check of the queue works at a time (each holds a whole file in memory); a paused
//! one lets the next go ahead.
//!
//! Files on a server, on a plugin's drive and inside an archive are read the same way, in parts into
//! memory (RC-130-65). Before anything is loaded over a network the job asks its one question
//! ([`crate::Question::ScanVolume`]), and only a person's job gets that far: one an agent submitted
//! reads this computer's files alone. With `archives` the entries of an archive have a line each
//! beside the archive's own.

mod failure;
mod inside;
mod one_file;
mod place;
mod read;
mod report;
mod volume;
mod walk;

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use rc_scan::{Reason, Scanner};
use rc_vfs::{ArchiveFs, BackendId, Entry, EntryKind, VfsError, VfsPath};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

pub use report::{
    FoundBy, ReasonCount, ScanCounts, ScanLine, ScanReport, ScanResult, ScannerTrial,
};
pub use volume::ScanVolume;

use crate::{
    Failure, JobKind, JobReport, OpsError,
    queue::JobShared,
    runner::{Runner, Stop},
};
use inside::{not_all_seen, worth_opening};
pub(crate) use place::base;
use place::{Link, Place};
use read::Asking;
use report::Tally;
use walk::Planned;

/// How long the end of a check waits for the scanner to let go of what it holds.
const CLOSE_WAIT: Duration = Duration::from_secs(2);

/// What the queue is given to check files for viruses ([`crate::Queue::set_scans`]).
#[async_trait]
pub trait Scans: Send + Sync {
    /// Whether the virus check is switched on. Asked when a check begins and before each of its
    /// files, so it answers what holds now, whoever changed it.
    async fn enabled(&self) -> bool;

    /// The scanner as it is set up now. Only a check asks for it, and making one touches nothing.
    async fn scanner(&self) -> Arc<dyn Scanner>;

    /// What a person's last trial of the scanner said; `None` without one.
    fn trial(&self) -> Option<ScannerTrial> {
        None
    }
}

/// The hook with the turn the queue's checks take.
#[derive(Clone)]
pub(crate) struct Scanning {
    hooks: Arc<dyn Scans>,
    turn: Arc<Semaphore>,
}

impl Scanning {
    pub(crate) fn new(hooks: Arc<dyn Scans>) -> Self {
        Self {
            hooks,
            turn: Arc::new(Semaphore::new(1)),
        }
    }
}

/// Refuses a check without files and one inside an archive that lies in another archive.
pub(crate) fn check_place(sources: &[VfsPath]) -> Result<(), OpsError> {
    let first = sources.first().ok_or(OpsError::NoSources)?;
    if let BackendId::Archive { outer, .. } = &first.backend
        && matches!(outer.backend, BackendId::Archive { .. })
    {
        return Err(OpsError::Vfs(VfsError::Unsupported {
            path: first.path.clone(),
            operation: "a virus check inside an archive in an archive",
        }));
    }
    Ok(())
}

/// The report of a check that was ended before its turn came: it opened nothing. Other jobs are left
/// as they are.
pub(crate) fn never_began(job: &JobShared) {
    let stopped = job.stopped_by();
    job.update(|snapshot| {
        if matches!(snapshot.kind, JobKind::Scan { .. }) {
            snapshot.report = Some(scanned(Tally::default().finish(Some(stopped))));
        }
    });
}

fn scanned(report: ScanReport) -> JobReport {
    JobReport::Scanned {
        report: Box::new(report),
    }
}

impl Runner {
    /// Runs a `Scan` job; its report comes with every end but the one without a scanner.
    pub(crate) async fn scan(&mut self, sources: &[VfsPath], archives: bool) -> Result<(), Stop> {
        self.refuse_far_for_agents(sources)?;
        let Some(scans) = self.scans.clone() else {
            return Err(no_scanner(sources, Reason::NoScanner));
        };
        let mut tally = Tally::new(scans.hooks.trial());
        let ended = self
            .check_files(&scans, (sources, archives), &mut tally)
            .await;
        let stopped = match &ended {
            Ok(()) => None,
            Err(Stop::Cancelled) => Some(self.job.stopped_by()),
            // Without a scanner there is nothing to report. A server that is another one now ends
            // the job, and what was found until then stays.
            Err(Stop::Failed(_)) if tally.scanner.is_none() => return ended,
            Err(Stop::Failed(_)) => Some(Reason::Unreadable),
        };
        let report = scanned(tally.finish(stopped));
        self.job.update(|snapshot| snapshot.report = Some(report));
        ended
    }

    async fn check_files(
        &mut self,
        scans: &Scanning,
        marked: (&[VfsPath], bool),
        tally: &mut Tally,
    ) -> Result<(), Stop> {
        self.checkpoint().await?;
        self.still_on(scans).await?;
        let scanner = scans.hooks.scanner().await;
        let done = self
            .check_with(scans, Arc::clone(&scanner), marked, tally)
            .await;
        // Whatever the end: no session, no connection stays behind.
        let _ = tokio::time::timeout(CLOSE_WAIT, scanner.close()).await;
        done
    }

    async fn check_with(
        &mut self,
        scans: &Scanning,
        scanner: Arc<dyn Scanner>,
        (sources, archives): (&[VfsPath], bool),
        tally: &mut Tally,
    ) -> Result<(), Stop> {
        let info = self
            .job
            .control
            .or_cancel(scanner.info())
            .await?
            .map_err(|reason| no_scanner(sources, reason))?;
        let mut asking = Asking {
            scanner,
            limit: info.limit,
            suspect: false,
            gave_up: None,
            buffer: vec![0; self.buffer_size],
            link: Link::default(),
        };
        tally.scanner = Some(info);
        let entered = self.enter_marked_archive();
        if !self.may_enter(sources, tally).await {
            return Ok(());
        }
        if entered.is_some() {
            self.ask_for_archive(scans, asking.limit).await?;
        }
        let mut files = self.plan_scan(sources, &mut asking.link, tally).await?;
        match &entered {
            Some(fs) => {
                let sorting = in_archive_order(fs, &mut files);
                self.job.control.or_cancel(sorting).await?;
                let left_out = match self.job.control.or_cancel(fs.left_out()).await? {
                    Ok(left_out) => left_out.entries,
                    // Nobody knows then; an archive without a list has its lines already.
                    Err(_) => u64::from(!files.is_empty()),
                };
                self.not_shown(tally, self.src_id.clone(), left_out);
            }
            None => {
                let how = (asking.limit, archives);
                self.ask_for_files(scans, sources, &files, how).await?;
            }
        }
        // One level deep: what lies in the archive the marked files are in is a file.
        let archives = archives && entered.is_none();
        // A number for each archive looked into, beside those of the marked entries.
        let mut units = (sources.len() as u64)..;
        let mut turn = None;
        for mut file in files {
            let mut place = self.src_place();
            let mut checked = self
                .check_next(scans, &mut turn, &mut asking, (&mut place, &mut file))
                .await?;
            let open = archives
                && asking.gave_up.is_none()
                && !asking.link.gone
                && worth_opening(&file.entry, &checked.result);
            let mut inside = None;
            if open {
                let unit = units.next().unwrap_or(u64::MAX);
                let opened = match self.open_inside(&mut asking, &file, unit).await {
                    Ok(opened) => opened,
                    Err(stop) => {
                        // What the scanner said about the archive as a file stays.
                        self.put_down(tally, place.path(&file.path), &file.entry, checked);
                        return Err(stop);
                    }
                };
                checked.result = not_all_seen(checked.result, &opened);
                inside = opened.ok().flatten();
            }
            self.put_down(tally, place.path(&file.path), &file.entry, checked);
            if let Some(inside) = inside {
                self.check_entries(scans, &mut turn, &mut asking, inside, tally)
                    .await?;
            }
        }
        Ok(())
    }

    /// Checks `file` at its turn, while the virus check is on.
    async fn check_next(
        &mut self,
        scans: &Scanning,
        turn: &mut Option<OwnedSemaphorePermit>,
        asking: &mut Asking,
        (place, file): (&mut Place, &mut Planned),
    ) -> Result<Checked, Stop> {
        self.take_scan_turn(scans, turn).await?;
        self.still_on(scans).await?;
        let size = file.entry.size;
        self.progress.begin_file(place.path(&file.path), size);
        let before = self.progress.bytes_done;
        let result = self.check_again(asking, place, file).await?;
        Ok(Checked {
            result,
            size,
            before,
        })
    }

    /// The line of a file that was checked, and its share of the progress.
    fn put_down(&mut self, tally: &mut Tally, path: VfsPath, entry: &Entry, checked: Checked) {
        let Checked {
            result,
            size,
            before,
        } = checked;
        tally.size_only |= result == ScanResult::Clear && entry.modified.is_none();
        tally.add(ScanLine {
            path,
            size: entry.size,
            modified: entry.modified,
            result,
        });
        let read = self.progress.bytes_done.saturating_sub(before);
        self.count_done(1, size.saturating_sub(read));
    }

    /// Ends a job an agent submitted for files that are not on this computer. The engine refuses it
    /// before; here it holds however such a job came into the queue.
    fn refuse_far_for_agents(&self, sources: &[VfsPath]) -> Result<(), Stop> {
        let base = base(&self.src_id);
        let elsewhere =
            base.is_server() || base.is_plugin() || matches!(base, BackendId::Device { .. });
        match sources.first() {
            Some(first) if elsewhere && self.read_guard.is_some() => {
                let error = OpsError::Vfs(VfsError::Unsupported {
                    path: first.path.clone(),
                    operation: "an agent's virus check of files that are not on this computer",
                });
                Err(Stop::Failed(Box::new(Failure::new(first, &error))))
            }
            _ => Ok(()),
        }
    }

    /// Whether an agent may read the archive the marked entries lie in; one kept from it gives each
    /// of them its line.
    async fn may_enter(&mut self, sources: &[VfsPath], tally: &mut Tally) -> bool {
        let BackendId::Archive { outer, .. } = self.src_id.clone() else {
            return true;
        };
        if self.admit_on(&outer.backend, &outer.path).await.is_ok() {
            return true;
        }
        for source in sources {
            let unknown = Entry::new("", EntryKind::File);
            let kept = Reason::KeptFromAgents.into();
            self.known_already(tally, source.clone(), &unknown, kept);
        }
        false
    }

    /// Ends the job when the virus check was switched off, wherever that happened.
    async fn still_on(&self, scans: &Scanning) -> Result<(), Stop> {
        if scans.hooks.enabled().await {
            return Ok(());
        }
        self.job.switch_off();
        Err(Stop::Cancelled)
    }

    /// The turn among the queue's checks, given back while the job is paused.
    async fn take_scan_turn(
        &mut self,
        scans: &Scanning,
        turn: &mut Option<OwnedSemaphorePermit>,
    ) -> Result<(), Stop> {
        loop {
            if self.job.control.is_paused() {
                *turn = None;
            }
            self.checkpoint().await?;
            if turn.is_some() {
                return Ok(());
            }
            let next = Arc::clone(&scans.turn).acquire_owned();
            let next = self.job.control.or_cancel(next).await?;
            // The queue never closes the turn.
            *turn = Some(next.map_err(|_| Stop::Cancelled)?);
        }
    }
}

/// The result of a file with what the progress needs of it: the size it was counted with and where
/// the job's bytes stood before it.
struct Checked {
    result: ScanResult,
    size: u64,
    before: u64,
}

/// Sorts `files` as they lie in the archive `fs`: a solid block or a compressed stream is unpacked
/// once, not once per file.
async fn in_archive_order(fs: &ArchiveFs, files: &mut Vec<Planned>) {
    let mut placed = Vec::with_capacity(files.len());
    let mut walk = Vec::with_capacity(files.len());
    for file in std::mem::take(files) {
        let path = file.path.as_path();
        let at = match fs.entry_indices(&[path]).await {
            Ok((indices, _)) => indices.first().copied(),
            Err(_) => None,
        };
        // An encrypted entry is not read.
        let open = matches!(fs.stat_detailed(path).await, Ok(item) if !item.info.encrypted);
        walk.extend(at.filter(|_| open));
        placed.push((at.unwrap_or(u64::MAX), file));
    }
    placed.sort_by_key(|(at, _)| *at);
    fs.expect_reads(walk);
    files.extend(placed.into_iter().map(|(_, mut file)| {
        // They all belong to the one archive.
        file.unit = 0;
        file
    }));
}

/// The failure of a job that found no scanner to ask.
fn no_scanner(sources: &[VfsPath], reason: Reason) -> Stop {
    let error = OpsError::ScanNoScanner { reason };
    let at = sources
        .first()
        .cloned()
        .unwrap_or_else(|| VfsPath::local(""));
    Stop::Failed(Box::new(Failure::new(&at, &error)))
}
