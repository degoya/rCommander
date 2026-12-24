//! A check that reaches no answer (RC-130-37), against a fetcher in memory whose host can go away:
//! the known offer, its download and a requested install stay; a refused manifest and another
//! channel let go of them.

use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::Duration;

use rc_update::{MemoryFetcher, Sources, check::BetaSource, fetch};
use serde_json::json;
use tempfile::TempDir;

use crate::updates::DownloadState;
use crate::updates::tests::{served_with, signed_for, status_of};
use crate::{Command, Engine, UpdateStatus, settings};

const VERSION: &str = "99.0.0";
const ARCHIVE: &[u8] = b"the next version's archive";

/// A fetcher in memory whose host cannot be reached while `gone`.
struct Host {
    inner: MemoryFetcher,
    gone: Arc<AtomicBool>,
}

impl Host {
    fn reached(&self) -> anyhow::Result<()> {
        anyhow::ensure!(!self.gone.load(Ordering::SeqCst), "no route to the host");
        Ok(())
    }
}

#[async_trait::async_trait]
impl rc_update::Fetcher for Host {
    async fn fetch(&self, url: &fetch::Url, limit: u64) -> anyhow::Result<Option<Vec<u8>>> {
        self.reached()?;
        rc_update::Fetcher::fetch(&self.inner, url, limit).await
    }

    async fn open(&self, url: &fetch::Url) -> anyhow::Result<fetch::Download> {
        self.reached()?;
        rc_update::Fetcher::open(&self.inner, url).await
    }
}

struct Setup {
    _root: TempDir,
    engine: Engine,
    launches: Arc<AtomicUsize>,
    served: MemoryFetcher,
    gone: Arc<AtomicBool>,
}

impl Setup {
    /// A portable installation that was offered [`VERSION`] and has downloaded it.
    async fn downloaded(channel: &str) -> Self {
        let served = MemoryFetcher::new();
        let manifest = signed_for(
            VERSION,
            1,
            &rc_update::sign::hex_sha256(ARCHIVE),
            u64::try_from(ARCHIVE.len()).expect("small"),
        );
        let sources = Sources::official().expect("sources");
        served.serve(sources.stable.as_str(), manifest);
        served.serve(
            &format!(
                "https://github.com/degoya/rCommander/releases/download/v{VERSION}/rcommander-{VERSION}-test.zip"
            ),
            ARCHIVE,
        );
        let gone = Arc::new(AtomicBool::new(false));
        let host = Host {
            inner: served.clone(),
            gone: Arc::clone(&gone),
        };
        let (root, engine) = served_with(Arc::new(host)).await;
        let install = root.path().join("app");
        std::fs::create_dir_all(&install).expect("program folder");
        let launches = engine.use_portable_installation(root.path().join("data"), install);
        let setup = Self {
            _root: root,
            engine,
            launches,
            served,
            gone,
        };
        setup.read_channel(channel).await;
        let status = setup.check().await;
        assert_eq!(status.last_code, None);
        assert_eq!(offered(&status), Some(VERSION));
        for _ in 0..500 {
            if setup.file().await.is_some() {
                return setup;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("no download: {:?}", setup.engine.update_status().await);
    }

    async fn read_channel(&self, channel: &str) {
        let db = self.engine.db().expect("db");
        db.set(settings::UPDATE_CHANNEL_KEY, &json!(channel))
            .await
            .expect("the channel");
    }

    async fn check(&self) -> UpdateStatus {
        status_of(self.engine.dispatch(Command::CheckForUpdates {}).await)
    }

    /// The downloaded file, once it is ready.
    async fn file(&self) -> Option<std::path::PathBuf> {
        match self.engine.update_status().await.download {
            DownloadState::Ready { file } => Some(file.into()),
            _ => None,
        }
    }
}

fn offered(status: &UpdateStatus) -> Option<&str> {
    status.offer.as_ref().map(|offer| offer.version.as_str())
}

#[tokio::test]
async fn a_check_without_a_connection_keeps_the_offer_and_its_download() {
    let setup = Setup::downloaded("stable").await;
    let file = setup.file().await.expect("ready");
    setup.engine.desk_state().install_requested = true;
    setup.engine.dismiss_update_notice();
    let before = setup.engine.update_status().await.last_check;
    setup.gone.store(true, Ordering::SeqCst);

    let status = setup.check().await;
    assert_eq!(status.last_code.as_deref(), Some("update.fetch_failed"));
    assert!(status.last_check > before, "the time of this check");
    assert_eq!(offered(&status), Some(VERSION));
    assert!(status.install_after_download, "{status:?}");
    assert_eq!(setup.file().await.as_ref(), Some(&file));
    assert_eq!(setup.engine.update_notice(), None, "put away already");

    setup.engine.clean_up_after_update().await;
    assert!(file.is_file(), "the kept offer's download was swept");
    assert!(setup.engine.update_on_quit().await);
    assert_eq!(setup.launches.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_refused_manifest_lets_go_of_the_offer_and_its_download() {
    let setup = Setup::downloaded("stable").await;
    let sources = Sources::official().expect("sources");
    let garbage = b"no manifest".to_vec();
    setup.served.serve(sources.stable.as_str(), garbage);
    let status = setup.check().await;
    assert!(status.last_code.is_some());
    assert_eq!(offered(&status), None);
    assert_eq!(status.download, DownloadState::None);
}

#[tokio::test]
async fn another_channel_does_not_keep_the_offer() {
    let setup = Setup::downloaded("stable").await;
    setup.read_channel("beta").await;
    setup.gone.store(true, Ordering::SeqCst);
    let status = setup.check().await;
    assert_eq!(status.last_code.as_deref(), Some("update.fetch_failed"));
    assert_eq!(offered(&status), None);
}

/// On the beta channel one of two manifests is enough for the offer; the part that failed is
/// said.
#[tokio::test]
async fn a_beta_check_that_fails_in_part_says_so_and_keeps_the_offer() {
    let setup = Setup::downloaded("beta").await;
    let sources = Sources::official().expect("sources");
    let BetaSource::ReleaseList(list) = &sources.beta else {
        panic!("the official beta source is a list");
    };
    let unreadable = b"not json".to_vec();
    setup.served.serve(list.as_str(), unreadable);
    let status = setup.check().await;
    assert_eq!(status.last_code.as_deref(), Some("update.fetch_failed"));
    assert_eq!(offered(&status), Some(VERSION));
    assert!(setup.file().await.is_some());
}
