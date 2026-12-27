//! "Install and restart" without the download (RC-100-84), against a fetcher in memory and a
//! portable test installation whose hand-overs are counted instead of starting the updater: the
//! click downloads and installs by itself, a busy queue holds it back, a failed download drops
//! it, and quitting never waits for a running download.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

use rc_update::install::{Journal, Phase};
use rc_update::{MemoryFetcher, Sources, fetch};
use serde_json::json;
use tempfile::TempDir;
use tokio::sync::{Semaphore, broadcast};

use crate::updates::DownloadState;
use crate::updates::tests::{served_with, signed_for, status_of};
use crate::{Command, Engine, EngineEvent, Outcome, settings};

pub(in crate::updates) const VERSION: &str = "99.0.0";
const ARCHIVE: &[u8] = b"the next version's archive";

fn artifact_url() -> String {
    format!(
        "https://github.com/degoya/rCommander/releases/download/v{VERSION}/rcommander-{VERSION}-test.zip"
    )
}

/// A fetcher in memory whose downloads each take a permit for good: the test decides when, and
/// how many, they go ahead.
struct Gated {
    inner: MemoryFetcher,
    gate: Arc<Semaphore>,
}

#[async_trait::async_trait]
impl rc_update::Fetcher for Gated {
    async fn fetch(&self, url: &fetch::Url, limit: u64) -> anyhow::Result<Option<Vec<u8>>> {
        rc_update::Fetcher::fetch(&self.inner, url, limit).await
    }

    async fn open(&self, url: &fetch::Url) -> anyhow::Result<fetch::Download> {
        self.gate.acquire().await?.forget();
        rc_update::Fetcher::open(&self.inner, url).await
    }
}

pub(in crate::updates) struct Setup {
    pub(in crate::updates) root: TempDir,
    pub(in crate::updates) engine: Engine,
    pub(in crate::updates) launches: Arc<AtomicUsize>,
    pub(in crate::updates) gate: Arc<Semaphore>,
}

/// An engine offered [`VERSION`] (the archive served unless `archive` is false), a portable
/// installation, `update.auto_install` as `auto`, and downloads behind a gate with `permits`.
pub(in crate::updates) async fn offered(
    archive: bool,
    auto: Option<&str>,
    permits: usize,
) -> Setup {
    let fetcher = MemoryFetcher::new();
    let manifest = signed_for(
        VERSION,
        1,
        &rc_update::sign::hex_sha256(ARCHIVE),
        u64::try_from(ARCHIVE.len()).expect("small"),
    );
    let sources = Sources::official().expect("sources");
    fetcher.serve(sources.stable.as_str(), manifest);
    if archive {
        fetcher.serve(&artifact_url(), ARCHIVE);
    }
    let gate = Arc::new(Semaphore::new(permits));
    let gated = Gated {
        inner: fetcher,
        gate: Arc::clone(&gate),
    };
    let (root, engine) = served_with(Arc::new(gated)).await;
    let install = root.path().join("app");
    std::fs::create_dir_all(&install).expect("program folder");
    let launches = engine.use_portable_installation(root.path().join("data"), install);
    if let Some(auto) = auto {
        engine
            .set_protected_setting(settings::UPDATE_AUTO_KEY, &json!(auto))
            .await
            .expect("auto install");
    }
    let status = status_of(engine.dispatch(Command::CheckForUpdates {}).await);
    assert_eq!(status.offer.expect("offered").version, VERSION);
    Setup {
        root,
        engine,
        launches,
        gate,
    }
}

/// Waits until `done` holds for the status, or fails after five seconds.
pub(in crate::updates) async fn until(
    engine: &Engine,
    what: &str,
    done: impl Fn(&crate::UpdateStatus) -> bool,
) {
    for _ in 0..500 {
        if done(&engine.update_status().await) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{what} did not happen: {:?}", engine.update_status().await);
}

/// Whether the engine asks the window to end within `wait`.
pub(in crate::updates) async fn quits(
    events: &mut broadcast::Receiver<EngineEvent>,
    wait: Duration,
) -> bool {
    tokio::time::timeout(wait, async {
        loop {
            match events.recv().await {
                Ok(EngineEvent::Quit { .. }) => return true,
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return false,
            }
        }
    })
    .await
    .unwrap_or(false)
}

#[tokio::test]
async fn install_without_the_download_downloads_and_installs_by_itself() {
    let setup = offered(true, Some("off"), 0).await;
    let mut events = setup.engine.subscribe();
    let status = status_of(setup.engine.dispatch(Command::InstallUpdate {}).await);
    assert!(status.install_after_download, "{status:?}");
    assert!(
        matches!(status.download, DownloadState::Running { .. }),
        "{status:?}"
    );
    assert_eq!(setup.launches.load(Ordering::SeqCst), 0);
    setup.gate.add_permits(1);
    assert!(quits(&mut events, Duration::from_secs(10)).await, "no quit");
    assert_eq!(setup.launches.load(Ordering::SeqCst), 1);
    let status = setup.engine.update_status().await;
    assert!(status.installing, "{status:?}");
    assert!(!status.install_after_download, "{status:?}");
}

/// A job in the queue when the download is ready holds the install back until the queue is empty.
#[tokio::test]
async fn a_requested_install_waits_for_the_empty_queue() {
    let setup = offered(true, Some("off"), 0).await;
    let engine = &setup.engine;
    let mut events = engine.subscribe();
    status_of(engine.dispatch(Command::InstallUpdate {}).await);
    let outcome = engine
        .dispatch(Command::OpsCopy(crate::TransferRequest {
            panel: None,
            sources: vec!["a.txt".into()],
            target: Some("docs".into()),
            options: rc_ops::JobOptions::default(),
            rename_mask: None,
        }))
        .await
        .expect("queued");
    let Outcome::Job(job) = outcome else {
        panic!("a job, got {outcome:?}");
    };
    // The copy waits for the answer to its conflict about `docs/a.txt`: unfinished.
    for _ in 0..500 {
        if engine.ops().job(job.id).expect("known").question.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(engine.jobs_unfinished());
    setup.gate.add_permits(1);
    until(engine, "the download", |status| {
        matches!(status.download, DownloadState::Ready { .. })
    })
    .await;
    assert!(!quits(&mut events, Duration::from_millis(2500)).await);
    assert_eq!(setup.launches.load(Ordering::SeqCst), 0);
    let status = engine.update_status().await;
    assert!(
        status.install_after_download && status.queue_busy,
        "{status:?}"
    );
    engine
        .dispatch(Command::OpsCancel { job: job.id })
        .await
        .expect("cancelled");
    assert!(quits(&mut events, Duration::from_secs(10)).await, "no quit");
    assert_eq!(setup.launches.load(Ordering::SeqCst), 1);
}

/// A failed download drops the request: no install, and the click can be made again.
#[tokio::test]
async fn a_failed_download_installs_nothing() {
    let setup = offered(false, Some("off"), 1).await;
    let mut events = setup.engine.subscribe();
    status_of(setup.engine.dispatch(Command::InstallUpdate {}).await);
    until(&setup.engine, "the failure", |status| {
        matches!(status.download, DownloadState::Failed { .. })
    })
    .await;
    let status = setup.engine.update_status().await;
    assert!(!status.install_after_download, "{status:?}");
    assert!(!status.installing, "{status:?}");
    assert!(!quits(&mut events, Duration::from_millis(500)).await);
    assert_eq!(setup.launches.load(Ordering::SeqCst), 0);
    // Asked again, it downloads again - held at the gate, whose one permit the first took.
    let status = status_of(setup.engine.dispatch(Command::InstallUpdate {}).await);
    assert!(status.install_after_download, "{status:?}");
    assert!(
        matches!(status.download, DownloadState::Running { .. }),
        "{status:?}"
    );
}

/// Quitting with the default `on_quit` while the download runs: the window ends at once and
/// nothing is installed, the click before it notwithstanding.
#[tokio::test]
async fn quitting_never_waits_for_a_running_download() {
    let setup = offered(true, None, 0).await;
    // The check of the default `on_quit` started the download already; the click joins it.
    let status = status_of(setup.engine.dispatch(Command::InstallUpdate {}).await);
    assert!(
        matches!(status.download, DownloadState::Running { .. }),
        "{status:?}"
    );
    let handed = tokio::time::timeout(Duration::from_secs(1), setup.engine.update_on_quit())
        .await
        .expect("quitting does not wait");
    assert!(!handed);
    assert_eq!(setup.launches.load(Ordering::SeqCst), 0);
}

/// Only a portable installation installs: without one the click is refused and nothing
/// downloads.
#[tokio::test]
async fn an_installation_that_does_not_update_itself_is_refused() {
    let (_root, engine) = served_with(Arc::new(MemoryFetcher::new())).await;
    let refused = engine
        .dispatch(Command::InstallUpdate {})
        .await
        .expect_err("not started");
    assert_eq!(refused.code(), "update.not_started");
    let status = engine.update_status().await;
    assert!(!status.install_after_download);
    assert_eq!(status.download, DownloadState::None);
}

/// The offer's download, ready after the check of the default `on_quit`; the file's path.
pub(in crate::updates) async fn downloaded(setup: &Setup) -> std::path::PathBuf {
    until(&setup.engine, "the download", |status| {
        matches!(status.download, DownloadState::Ready { .. })
    })
    .await;
    match setup.engine.update_status().await.download {
        DownloadState::Ready { file } => file.into(),
        other => panic!("ready, got {other:?}"),
    }
}

/// The clean-up ten minutes after the start (RC-120-60) leaves the offer's download alone:
/// "Install and restart" hands it over at the first click.
#[tokio::test]
async fn the_clean_up_after_the_start_keeps_the_offers_download() {
    let setup = offered(true, None, 1).await;
    let file = downloaded(&setup).await;
    setup.engine.clean_up_after_update().await;
    assert!(file.is_file(), "the offer's download was swept");
    let mut events = setup.engine.subscribe();
    let status = status_of(setup.engine.dispatch(Command::InstallUpdate {}).await);
    assert!(status.installing, "{status:?}");
    assert!(quits(&mut events, Duration::from_secs(10)).await, "no quit");
    assert_eq!(setup.launches.load(Ordering::SeqCst), 1);
}

/// ... and quitting with `on_quit` installs it.
#[tokio::test]
async fn quitting_after_the_clean_up_installs_the_download() {
    let setup = offered(true, None, 1).await;
    downloaded(&setup).await;
    setup.engine.clean_up_after_update().await;
    assert!(setup.engine.update_on_quit().await);
    assert_eq!(setup.launches.load(Ordering::SeqCst), 1);
}

/// A download that left the disk behind the engine's back is fetched again by the click and
/// installed, never refused as "download first" under a page that says "ready".
#[tokio::test]
async fn a_download_gone_from_the_disk_is_fetched_again_and_installed() {
    let setup = offered(true, None, 1).await;
    let file = downloaded(&setup).await;
    std::fs::remove_file(&file).expect("removed");
    let mut events = setup.engine.subscribe();
    let status = status_of(setup.engine.dispatch(Command::InstallUpdate {}).await);
    assert!(status.install_after_download, "{status:?}");
    assert_eq!(setup.launches.load(Ordering::SeqCst), 0);
    setup.gate.add_permits(1);
    assert!(quits(&mut events, Duration::from_secs(10)).await, "no quit");
    assert_eq!(setup.launches.load(Ordering::SeqCst), 1);
    assert!(file.is_file());
}

/// Whether the engine holds an install back for the window's edits within `wait`.
async fn held(events: &mut broadcast::Receiver<EngineEvent>, wait: Duration) -> bool {
    tokio::time::timeout(wait, async {
        loop {
            match events.recv().await {
                Ok(EngineEvent::UpdateHeld) => return true,
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return false,
            }
        }
    })
    .await
    .unwrap_or(false)
}

/// Edits the window has not saved hold the click back before anything is handed over; asked
/// again once they are saved or discarded, it installs.
#[tokio::test]
async fn unsaved_edits_hold_an_install_back_before_the_hand_over() {
    let setup = offered(true, None, 1).await;
    downloaded(&setup).await;
    setup.engine.note_unsaved(true);
    let mut events = setup.engine.subscribe();
    let status = status_of(setup.engine.dispatch(Command::InstallUpdate {}).await);
    assert!(!status.installing, "{status:?}");
    assert!(held(&mut events, Duration::from_secs(10)).await, "not told");
    assert!(!quits(&mut events, Duration::from_millis(300)).await);
    assert_eq!(setup.launches.load(Ordering::SeqCst), 0);

    setup.engine.note_unsaved(false);
    status_of(setup.engine.dispatch(Command::InstallUpdate {}).await);
    assert!(quits(&mut events, Duration::from_secs(10)).await, "no quit");
    assert_eq!(setup.launches.load(Ordering::SeqCst), 1);
}

/// Edits begun while the download ran hold the requested install back as well.
#[tokio::test]
async fn edits_begun_during_the_download_hold_the_requested_install_back() {
    let setup = offered(true, Some("off"), 0).await;
    let mut events = setup.engine.subscribe();
    status_of(setup.engine.dispatch(Command::InstallUpdate {}).await);
    setup.engine.note_unsaved(true);
    setup.gate.add_permits(1);
    assert!(held(&mut events, Duration::from_secs(10)).await, "not told");
    let status = setup.engine.update_status().await;
    assert!(
        !status.installing && !status.install_after_download,
        "{status:?}"
    );
    assert_eq!(setup.launches.load(Ordering::SeqCst), 0);
}

/// Edits begun while the hand-over wrote its database copy hold it back before the updater
/// starts; a window that is ending already is not held.
#[tokio::test]
async fn edits_begun_during_the_hand_over_start_no_updater() {
    let setup = offered(true, None, 1).await;
    downloaded(&setup).await;
    setup.engine.note_unsaved(true);
    let handed = setup.engine.hand_over_update(true).await;
    assert!(matches!(handed, Ok(false)), "{handed:?}");
    assert_eq!(setup.launches.load(Ordering::SeqCst), 0);
    let status = setup.engine.update_status().await;
    assert!(!status.installing, "{status:?}");
    assert!(status.last_update.is_none(), "no journal: {status:?}");

    assert!(setup.engine.update_on_quit().await, "the window is ending");
    assert_eq!(setup.launches.load(Ordering::SeqCst), 1);
}

/// The window stayed open behind a question until the updater gave up: the window says so, and the
/// update installs again without a restart.
#[tokio::test]
async fn an_updater_that_gave_up_lets_the_update_install_again() {
    let setup = offered(true, None, 1).await;
    downloaded(&setup).await;
    let status = status_of(setup.engine.dispatch(Command::InstallUpdate {}).await);
    assert!(status.installing, "{status:?}");
    let mut journal = Journal::read(&setup.root.path().join("data"))
        .expect("the journal reads")
        .expect("a journal");
    journal
        .end(
            Phase::Failed,
            "update.app_did_not_end",
            "a window still ran",
        )
        .expect("ended");
    until(&setup.engine, "the end of the hand-over", |status| {
        !status.installing
    })
    .await;
    assert_eq!(
        setup.engine.update_notice(),
        Some(crate::UpdateNotice::Failed {
            version: VERSION.to_owned(),
            code: "update.app_did_not_end".to_owned(),
        })
    );
    let status = status_of(setup.engine.dispatch(Command::InstallUpdate {}).await);
    assert!(status.installing, "{status:?}");
    assert_eq!(setup.launches.load(Ordering::SeqCst), 2);
}
