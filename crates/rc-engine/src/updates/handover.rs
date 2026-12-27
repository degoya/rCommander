//! `update.download` and `update.install` (RC-100-05, RC-100-06), both `GuiOnly`: the verified
//! download of the offer, and the hand-over to the updater.
//!
//! The hand-over: the program folder writable with twice the archive free, the database copy
//! written and checked (`rc_db` backup into `<data>/update/pre-update/`, its BLAKE3 into the
//! journal - always, the way back must never be missing), the journal in phase `handed`, the
//! updater started from a copy of this program. A running, waiting or paused job never is
//! interrupted: the install waits for the empty queue and the window asks again. Edits the window
//! has not saved are asked about before anything is handed over (`requested.rs`). Without the
//! verified download, `update.install` downloads first and installs once it is there
//! (`requested.rs`, RC-100-84).

use std::path::{Path, PathBuf};
use std::time::Duration;

use jiff::Timestamp;
use rc_update::install::{
    self, DEFAULT_CONFIRM_TIMEOUT_SECS, DOWNLOAD_DIR, INSTANCE_WAIT_SECS, Journal, PRE_UPDATE_DIR,
    Phase, Plan, process, steps, update_dir, updater_running,
};

use super::{DownloadState, InstallStep, RUNNING, UpdateRefusal};
use crate::recover::LogPanic as _;
use crate::{Engine, EngineError, EngineEvent, Outcome};

/// How often a running download reports its bytes.
const PROGRESS_EVERY: Duration = Duration::from_millis(500);

/// How often a hand-over is looked after while the window still runs.
const HANDED_LOOK: Duration = Duration::from_secs(1);

/// After this an updater that wrote nothing into the journal counts as gone: its own wait for the
/// window, and time to start.
const HANDED_LIMIT: Duration = Duration::from_secs(INSTANCE_WAIT_SECS + 30);

impl Engine {
    /// `update.download`: fetches the offer's archive in the background; the status says how
    /// far it is.
    pub(crate) async fn download_update(&self) -> Result<Outcome, EngineError> {
        self.start_update_download().map_err(Self::update_refused)?;
        self.update_status_outcome().await
    }

    /// `update.install`: hands the downloaded offer to the updater and asks the window to end;
    /// without the verified download it starts the download and installs once it is ready.
    /// Asked again while an install is under way it does nothing; one that fails on its way shows
    /// why in the window ([`Engine::install_failed`]), as one asked before its download does.
    pub(crate) async fn install_update(&self) -> Result<Outcome, EngineError> {
        if self.update_install_progress().is_some() {
            return self.update_status_outcome().await;
        }
        if self.jobs_unfinished() {
            // The page's button says so from now on.
            self.publish(EngineEvent::Update);
            return Err(Self::update_refused(UpdateRefusal::new(
                "update.queue_busy",
                "jobs run or wait in the queue; the update installs once it is empty",
            )));
        }
        self.installs_itself().map_err(Self::update_refused)?;
        if self.held_by_edits() {
            return self.update_status_outcome().await;
        }
        if !self.download_still_there().await {
            self.install_after_download()
                .map_err(Self::update_refused)?;
            return self.update_status_outcome().await;
        }
        match self.hand_over_update(true).await {
            // The window ends as `app.quit` ends it; the queue is empty.
            Ok(true) => self.publish(EngineEvent::Quit { unfinished: 0 }),
            Ok(false) => self.publish(EngineEvent::UpdateHeld),
            Err(refusal) => self.install_failed(&refusal),
        }
        self.update_status_outcome().await
    }

    /// Whether the download is ready and its file still on the disk. A file that left the disk
    /// behind the engine's back (RC-120-60) is no download any more: the click fetches it again
    /// instead of being refused under a page that says "ready".
    async fn download_still_there(&self) -> bool {
        let file = match &self.desk_state().download {
            DownloadState::Ready { file } => file.clone(),
            _ => return false,
        };
        if tokio::fs::metadata(&file)
            .await
            .is_ok_and(|found| found.is_file())
        {
            return true;
        }
        tracing::warn!("the update's download is gone from the disk; it is fetched again");
        let mut state = self.desk_state();
        if matches!(&state.download, DownloadState::Ready { file: ready } if *ready == file) {
            state.download = DownloadState::None;
        }
        false
    }

    /// Whether a job runs, waits or is paused in the queue.
    pub(crate) fn jobs_unfinished(&self) -> bool {
        self.inner
            .ops
            .jobs()
            .iter()
            .any(|job| !job.state.is_finished())
    }

    /// Starts the download of the offer, or finds the verified file already there.
    pub(crate) fn start_update_download(&self) -> Result<(), UpdateRefusal> {
        let data_dir = self.started()?.data_dir.clone();
        let (artifact, progress) = {
            let mut state = self.desk_state();
            let offer = state.stored.offer.clone().ok_or_else(|| {
                UpdateRefusal::new("update.no_offer", "no newer version is offered")
            })?;
            not_older(&offer.version)?;
            let artifact = offer.artifact.ok_or_else(|| {
                UpdateRefusal::new(
                    "update.no_artifact",
                    "the release has no package for this platform",
                )
            })?;
            match state.download {
                DownloadState::Running { .. } => {
                    return Err(UpdateRefusal::new(
                        "update.download_running",
                        "the download runs already",
                    ));
                }
                DownloadState::Ready { .. } => return Ok(()),
                DownloadState::None | DownloadState::Failed { .. } => {}
            }
            let progress = rc_update::Progress::default();
            state.download = DownloadState::Running {
                received: 0,
                total: artifact.size,
            };
            state.progress = Some(progress.clone());
            (artifact, progress)
        };
        self.publish(EngineEvent::Update);
        let engine = self.clone();
        tokio::spawn(async move {
            let folder = update_dir(&data_dir).join(DOWNLOAD_DIR);
            let result = match rc_update::verified_file(&artifact, &folder).await {
                Some(path) => Ok(path),
                None => {
                    let free = rc_vfs::disk_space(&data_dir).ok().map(|(free, _)| free);
                    match rc_update::check_space(&artifact, free) {
                        Ok(()) => {
                            let config = engine.update_config().await;
                            let fetcher = engine.update_fetcher(&config);
                            let ticker = engine.report_download(progress.clone(), artifact.size);
                            let downloaded = rc_update::download_verified(
                                fetcher.as_ref(),
                                &artifact,
                                &folder,
                                &progress,
                            )
                            .await;
                            ticker.abort();
                            downloaded
                        }
                        Err(error) => Err(error),
                    }
                }
            };
            let mut failed = None;
            let install = {
                let mut state = engine.desk_state();
                state.progress = None;
                state.download = match result {
                    Ok(path) => DownloadState::Ready {
                        file: path.display().to_string(),
                    },
                    Err(error) => {
                        tracing::warn!(code = error.code(), %error, "the update download failed");
                        // A failed download drops a requested install: the person asks again.
                        if std::mem::take(&mut state.install_requested) {
                            failed = Some(UpdateRefusal::new(error.code(), error.to_string()));
                        }
                        DownloadState::Failed {
                            code: error.code().to_owned(),
                        }
                    }
                };
                state.install_requested
            };
            engine.publish(EngineEvent::Update);
            if let Some(refusal) = failed {
                engine.install_failed(&refusal);
            }
            if install {
                engine.finish_requested_install().await;
            }
        });
        Ok(())
    }

    /// Announces the download's bytes every [`PROGRESS_EVERY`] until it is aborted.
    fn report_download(
        &self,
        progress: rc_update::Progress,
        total: u64,
    ) -> tokio::task::JoinHandle<()> {
        let engine = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(PROGRESS_EVERY).await;
                let received = progress.received();
                if let DownloadState::Running {
                    received: shown, ..
                } = &mut engine.desk_state().download
                {
                    *shown = received;
                }
                engine.publish(EngineEvent::UpdateProgress { received, total });
            }
        })
    }

    /// The hand-over: preflight, database copy, journal, updater. `start_new` is false for
    /// "install when quitting": the next start a person makes proves the new version. Answers
    /// whether it was handed over: `false` when the window got edits meanwhile that are not saved,
    /// unless it is ending already.
    pub(crate) async fn hand_over_update(&self, start_new: bool) -> Result<bool, UpdateRefusal> {
        let started = self.installs_itself()?;
        let handing = self.begin_hand_over(start_new).await?;
        let offer = self.desk_state().stored.offer.clone();
        let offer = offer
            .ok_or_else(|| UpdateRefusal::new("update.no_offer", "no newer version is offered"))?;
        not_older(&offer.version)?;
        let artifact = offer.artifact.clone().ok_or_else(|| {
            UpdateRefusal::new("update.no_artifact", "no package for this platform")
        })?;
        let data_dir = started.data_dir.clone();
        let download = update_dir(&data_dir).join(DOWNLOAD_DIR);
        let file = rc_update::verified_file(&artifact, &download)
            .await
            .ok_or_else(|| {
                UpdateRefusal::new(
                    "update.not_downloaded",
                    "the verified download is not there",
                )
            })?;
        let install_dir = started.installation.install_dir.clone();
        // The free space and the write probe touch the disk: off the async workers (RC-120-28).
        let (probed, size) = (install_dir.clone(), artifact.size);
        tokio::task::spawn_blocking(move || {
            let free = rc_vfs::disk_space(&probed).ok().map(|(free, _)| free);
            install::preflight(&probed, size, free)
        })
        .await
        .log_panic("engine.update_preflight")
        .map_err(|error| UpdateRefusal::new("update.failed", error.to_string()))??;
        let db = self.db().map_err(|_| {
            UpdateRefusal::new("update.not_started", "the database is not attached")
        })?;
        let database = db
            .path()
            .map(std::path::Path::to_path_buf)
            .ok_or_else(|| UpdateRefusal::new("update.not_started", "the database is in memory"))?;
        // The database copy first, always: the way back must never be missing.
        handing.at(InstallStep::SavingDatabase);
        let pre_update = update_dir(&data_dir).join(PRE_UPDATE_DIR);
        tokio::fs::create_dir_all(&pre_update)
            .await
            .map_err(|error| UpdateRefusal::new("update.failed", error.to_string()))?;
        let stamp = Timestamp::now().strftime("%Y%m%dT%H%M%SZ");
        let target = pre_update.join(format!("rcommander-{RUNNING}-{stamp}.db"));
        let copy = db
            .backup_to(&target, false)
            .await
            .map_err(|error| UpdateRefusal::new(error.code(), error.to_string()))?
            .path;
        let copy_for_digest = copy.clone();
        let blake3 = tokio::task::spawn_blocking(move || steps::blake3_of(&copy_for_digest))
            .await
            .log_panic("engine.update_digest")
            .map_err(|error| UpdateRefusal::new("update.failed", error.to_string()))?
            .map_err(|error| UpdateRefusal::new("update.failed", format!("{error:#}")))?;
        // The database copy took its time; from here on nothing is waited for.
        if start_new && self.unsaved_edits() {
            tracing::info!("the update waits for edits that are not saved");
            // The next hand-over writes its own.
            let _ = tokio::fs::remove_file(&copy).await;
            return Ok(false);
        }
        handing.at(InstallStep::StartingUpdater);
        let plan = Plan {
            kind: started.installation.kind,
            from_version: RUNNING.to_owned(),
            target_version: offer.version.clone(),
            artifact: file,
            sha256: artifact.sha256.clone(),
            size: artifact.size,
            install_dir,
            executable: started.installation.executable.clone(),
            data_dir: data_dir.clone(),
            database,
            database_copy: Some(copy),
            database_copy_blake3: Some(blake3),
            args: rc_update::install::process::switches(std::env::args_os().skip(1))
                .into_iter()
                .filter_map(|switch| switch.into_string().ok())
                .collect(),
            start_new,
            confirm_timeout_secs: DEFAULT_CONFIRM_TIMEOUT_SECS,
        };
        plan.validate()?;
        let mut journal = Journal::begin(plan);
        journal
            .write()
            .map_err(|error| UpdateRefusal::new("update.failed", format!("{error:#}")))?;
        if let Err(error) = self.launch_updater(&journal) {
            let detail = format!("{error:#}");
            let _ = journal.end(Phase::Failed, "update.updater_did_not_start", &detail);
            return Err(UpdateRefusal::new("update.updater_did_not_start", detail));
        }
        self.desk_state().handed = true;
        tracing::info!(version = %offer.version, start_new, "the update is handed to the updater");
        // A new try, so its end is told anew, the same as the last one's too.
        self.store_update_state(|stored| stored.announced = None)
            .await;
        drop(handing);
        self.watch_hand_over(data_dir);
        Ok(true)
    }

    /// Looks after a hand-over for as long as this window runs: when a question kept it open and
    /// the updater gave up waiting, the window says so and the update can be installed again.
    fn watch_hand_over(&self, data_dir: PathBuf) {
        let engine = self.clone();
        tokio::spawn(async move {
            let since = tokio::time::Instant::now();
            loop {
                tokio::time::sleep(HANDED_LOOK).await;
                let (data, late) = (data_dir.clone(), since.elapsed() >= HANDED_LIMIT);
                let ended = tokio::task::spawn_blocking(move || given_up(&data, late))
                    .await
                    .log_panic("engine.update_watch");
                if ended.unwrap_or(false) {
                    break;
                }
            }
            engine.note_update_result(&data_dir).await;
            {
                let mut state = engine.desk_state();
                state.handed = false;
                state.withdrawn = false;
            }
            engine.publish(EngineEvent::Update);
        });
    }

    /// The installation once the window started the self-update, when it replaces itself:
    /// portable only; a package manager's and an unknown one are refused with their reason.
    pub(super) fn installs_itself(&self) -> Result<&super::Started, UpdateRefusal> {
        let started = self.started()?;
        if started.installation.kind != rc_update::InstallKind::Portable {
            return Err(UpdateRefusal::new(
                started
                    .installation
                    .reason
                    .unwrap_or("update.install_unsupported"),
                "this installation does not update itself",
            ));
        }
        Ok(started)
    }

    /// Starts the updater; the tests count it instead.
    fn launch_updater(&self, journal: &Journal) -> anyhow::Result<()> {
        #[cfg(test)]
        if let Some(launches) = self.desk().launches.get() {
            launches.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            return Ok(());
        }
        process::launch_updater(journal)
    }
}

/// Whether the updater ended without the update: the journal says so, or `late` it says nothing
/// more. Its lock is asked for only then, since a look at it takes it for a moment, and an updater
/// just starting would find it taken.
fn given_up(data: &Path, late: bool) -> bool {
    let ended = match Journal::read(data) {
        Ok(Some(journal)) => match journal.phase {
            Phase::Failed | Phase::RolledBack => true,
            Phase::Handed | Phase::Staged => late,
            _ => false,
        },
        Ok(None) | Err(_) => late,
    };
    ended && !updater_running(data)
}

/// Refuses a stored offer that is not newer than the running version: an offer is kept in the
/// database across starts, and the program beside it may have been replaced by hand with the
/// offered version or a newer one meanwhile - installing it then would roll back.
fn not_older(offered: &str) -> Result<(), UpdateRefusal> {
    if rc_update::is_newer(offered, crate::updates::RUNNING) {
        Ok(())
    } else {
        Err(UpdateRefusal::new(
            "update.no_offer",
            "no newer version is offered",
        ))
    }
}

#[cfg(test)]
#[path = "handover_tests.rs"]
mod tests;
