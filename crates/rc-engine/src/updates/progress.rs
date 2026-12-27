//! How far an asked-for install is, for the window (RC-130-89, #55): the step it is at, read on
//! every redraw, and the one hand-over at a time behind it. No percentages: a step says only what
//! runs now.
//!
//! A hand-over the window cannot follow - the person cancels the question before quitting, or a
//! window got changes that are not saved - is withdrawn ([`Engine::withdraw_update`]): the journal
//! ends as `failed`, the updater sees it and goes without a change, and the update installs again.

use std::time::Duration;

use rc_update::install::{Journal, Phase};

use super::{DownloadState, UpdateRefusal};
use crate::recover::LogPanic as _;
use crate::{Engine, EngineEvent};

/// How often a new hand-over looks whether the withdrawn one is over.
const WITHDRAWN_LOOK: Duration = Duration::from_millis(50);

/// How long it waits for that: the updater looks twice a second, the window's watch every second.
const WITHDRAWN_WAIT: Duration = Duration::from_secs(10);

/// What an asked-for install does now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallStep {
    /// The download it was asked before runs; its bytes are in the status.
    Downloading,
    /// The download is ready, a job runs, waits or is paused.
    WaitingForQueue,
    /// The downloaded file and the program folder are checked.
    Preparing,
    /// The database is copied for the way back.
    SavingDatabase,
    /// The updater is put beside the program and started.
    StartingUpdater,
    /// The updater waits for this window to end.
    Restarting,
}

/// An asked-for install under way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallProgress {
    pub version: String,
    pub step: InstallStep,
}

/// The one hand-over at work; dropped, with its future too, it leaves the desk free again.
pub(super) struct HandingOver(Engine);

impl HandingOver {
    /// The hand-over is at `step` now.
    pub(super) fn at(&self, step: InstallStep) {
        self.0.desk_state().at_step(step);
        self.0.publish(EngineEvent::Update);
    }
}

impl Drop for HandingOver {
    fn drop(&mut self) {
        self.0.desk_state().step = None;
        self.0.publish(EngineEvent::Update);
    }
}

impl Engine {
    /// The install a person asked for, or an idle one, while it runs; none for one made while
    /// quitting, which starts nothing again.
    #[must_use]
    pub fn update_install_progress(&self) -> Option<InstallProgress> {
        let (version, step, ready) = {
            let state = self.desk_state();
            if state.at_quit {
                return None;
            }
            let step = state
                .step
                .or((state.handed && !state.withdrawn).then_some(InstallStep::Restarting));
            if step.is_none() && !state.install_requested {
                return None;
            }
            let version = state.stored.offer.as_ref().map(|offer| &offer.version);
            let ready = matches!(state.download, DownloadState::Ready { .. });
            (version.cloned().unwrap_or_default(), step, ready)
        };
        let step = step.unwrap_or(if !ready {
            InstallStep::Downloading
        } else if self.jobs_unfinished() {
            InstallStep::WaitingForQueue
        } else {
            InstallStep::Preparing
        });
        Some(InstallProgress { version, step })
    }

    /// Why the last install did not go ahead: its version and the reason's code.
    #[must_use]
    pub fn update_install_failure(&self) -> Option<(String, String)> {
        self.desk_state().failed.clone()
    }

    /// The one hand-over at a time; a second is refused with `update.handed`. It takes the last
    /// failure's notice away and waits until a withdrawn hand-over is over.
    pub(super) async fn begin_hand_over(
        &self,
        start_new: bool,
    ) -> Result<HandingOver, UpdateRefusal> {
        let refused = || {
            UpdateRefusal::new(
                "update.handed",
                "the update is handed to the updater already",
            )
        };
        {
            let mut state = self.desk_state();
            if state.step.is_some() || (state.handed && !state.withdrawn) {
                return Err(refused());
            }
            state.at_step(InstallStep::Preparing);
            state.failed = None;
            state.at_quit = !start_new;
        }
        let handing = HandingOver(self.clone());
        self.publish(EngineEvent::Update);
        let since = tokio::time::Instant::now();
        while self.desk_state().handed {
            if since.elapsed() >= WITHDRAWN_WAIT {
                return Err(refused());
            }
            tokio::time::sleep(WITHDRAWN_LOOK).await;
        }
        // The end of the withdrawn one said its reason meanwhile.
        self.desk_state().failed = None;
        Ok(handing)
    }

    /// Waits for the hand-over at work, if one is; whether the update is handed over now.
    pub(super) async fn hand_over_done(&self) -> bool {
        while self.desk_state().step.is_some() {
            tokio::time::sleep(WITHDRAWN_LOOK).await;
        }
        let state = self.desk_state();
        state.handed && !state.withdrawn
    }

    /// The window does not end after all: takes the hand-over back. Nothing was changed yet, the
    /// updater waits for the window; it goes, the reason shows, and the update installs again.
    /// Nothing without a hand-over.
    pub async fn withdraw_update(&self) {
        let Ok(started) = self.started() else {
            return;
        };
        let version = {
            let mut state = self.desk_state();
            if !state.handed || state.withdrawn {
                return;
            }
            state.withdrawn = true;
            let offer = state.stored.offer.as_ref();
            offer.map(|offer| offer.version.clone()).unwrap_or_default()
        };
        let data = started.data_dir.clone();
        let written = tokio::task::spawn_blocking(move || withdraw(&data))
            .await
            .log_panic("engine.update_withdraw");
        if let Ok(Err(error)) = written {
            // The updater then gives up by itself, a minute after its start.
            tracing::warn!(%error, "the hand-over could not be withdrawn");
        }
        self.desk_state().failed = Some((version, WITHDRAWN.to_owned()));
        self.publish(EngineEvent::Update);
    }

    /// As if the window had handed an update over from a portable installation with its data in
    /// `data_dir`, without an updater: for the window's tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn pretend_update_handed(&self, data_dir: std::path::PathBuf) {
        let _ = self.desk().started.set(super::Started {
            installation: rc_update::Installation {
                kind: rc_update::InstallKind::Portable,
                reason: None,
                install_dir: data_dir.clone(),
                executable: "rcommander".to_owned(),
            },
            data_dir,
            _instance: None,
        });
        self.desk_state().handed = true;
    }

    /// An asked-for install that was refused on its way: shown as the failed update's notice and
    /// on the Updates page. One that found another at work changes nothing.
    pub(super) fn install_failed(&self, refusal: &UpdateRefusal) {
        if refusal.code() == "update.handed" {
            return;
        }
        tracing::warn!(code = refusal.code(), %refusal, "the update was not installed");
        {
            let mut state = self.desk_state();
            let offer = state.stored.offer.as_ref();
            let version = offer.map(|offer| offer.version.clone()).unwrap_or_default();
            state.failed = Some((version, refusal.code().to_owned()));
        }
        self.publish(EngineEvent::Update);
    }
}

/// The code of a hand-over taken back.
pub(super) const WITHDRAWN: &str = "update.withdrawn";

/// Ends the journal of a hand-over no updater acted on.
fn withdraw(data: &std::path::Path) -> anyhow::Result<()> {
    match Journal::read(data)? {
        Some(mut journal) if journal.phase == Phase::Handed => {
            journal.end(Phase::Failed, WITHDRAWN, "the window did not end")
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
#[path = "progress_tests.rs"]
mod tests;
