//! What the window sees of an install and what a second click does (RC-130-89), on the portable
//! test installation of `requested_tests.rs`, whose hand-overs are counted.

use std::sync::atomic::Ordering;
use std::time::Duration;

use rc_update::install::{Journal, Phase};

use super::{InstallStep, WITHDRAWN};
use crate::updates::requested::tests::{Setup, VERSION, downloaded, offered, quits, until};
use crate::updates::tests::status_of;
use crate::{Command, Engine, EngineEvent, UpdateNotice};

fn step(engine: &Engine) -> Option<InstallStep> {
    engine.update_install_progress().map(|install| install.step)
}

async fn install(setup: &Setup) -> crate::UpdateStatus {
    status_of(setup.engine.dispatch(Command::InstallUpdate {}).await)
}

/// The steps are told from the click on, in their order, each before its work begins; the last is
/// the restart.
#[tokio::test]
async fn an_install_tells_its_steps_from_the_click_to_the_restart() {
    let setup = offered(true, None, 1).await;
    downloaded(&setup).await;
    assert_eq!(setup.engine.update_install_progress(), None);
    let mut events = setup.engine.subscribe();
    install(&setup).await;
    assert!(quits(&mut events, Duration::from_secs(10)).await, "no quit");
    assert_eq!(
        setup.engine.desk_state().steps_told,
        [
            InstallStep::Preparing,
            InstallStep::SavingDatabase,
            InstallStep::StartingUpdater,
        ]
    );
    let install = setup.engine.update_install_progress().expect("under way");
    assert_eq!(
        (install.version.as_str(), install.step),
        (VERSION, InstallStep::Restarting)
    );
}

/// Before the download is there the install says so, from the click on.
#[tokio::test]
async fn an_install_asked_before_the_download_says_that_it_downloads() {
    let setup = offered(true, Some("off"), 0).await;
    let mut events = setup.engine.subscribe();
    install(&setup).await;
    assert_eq!(step(&setup.engine), Some(InstallStep::Downloading));
    setup.gate.add_permits(1);
    assert!(quits(&mut events, Duration::from_secs(10)).await, "no quit");
    assert_eq!(step(&setup.engine), Some(InstallStep::Restarting));
}

/// Two clicks at once and one after the hand-over: one updater, and no click is an error.
#[tokio::test]
async fn a_second_click_starts_nothing_and_is_no_error() {
    let setup = offered(true, None, 1).await;
    downloaded(&setup).await;
    tokio::join!(install(&setup), install(&setup), install(&setup));
    install(&setup).await;
    assert_eq!(setup.launches.load(Ordering::SeqCst), 1);
    assert_eq!(setup.engine.update_install_failure(), None);
    // Quitting now hands over nothing more either.
    assert!(setup.engine.update_on_quit().await);
    assert_eq!(setup.launches.load(Ordering::SeqCst), 1);
}

/// A hand-over that fails on its way: the reason shows, nothing runs any more, and the next click
/// tries again and takes the failure away.
#[tokio::test]
async fn a_failed_hand_over_says_why_and_can_be_tried_again() {
    let setup = offered(true, None, 1).await;
    downloaded(&setup).await;
    let app = setup.root.path().join("app");
    std::fs::remove_dir(&app).expect("the program folder away");
    let mut events = setup.engine.subscribe();
    let status = install(&setup).await;
    assert!(!status.installing, "{status:?}");
    assert_eq!(setup.engine.update_install_progress(), None);
    let code = "update.install_dir_not_writable".to_owned();
    assert_eq!(
        setup.engine.update_notice(),
        Some(UpdateNotice::Failed {
            version: VERSION.to_owned(),
            code: code.clone(),
        })
    );
    assert_eq!(
        setup.engine.update_install_failure(),
        Some((VERSION.to_owned(), code))
    );
    assert!(!quits(&mut events, Duration::from_millis(300)).await);

    std::fs::create_dir(&app).expect("back");
    let status = install(&setup).await;
    assert!(status.installing, "{status:?}");
    assert_eq!(setup.engine.update_install_failure(), None);
    assert_eq!(setup.launches.load(Ordering::SeqCst), 1);
}

/// A failed download of an asked-for install shows outside the Updates page too.
#[tokio::test]
async fn a_failed_download_of_an_asked_for_install_is_told() {
    let setup = offered(false, Some("off"), 1).await;
    install(&setup).await;
    until(&setup.engine, "the failure", |status| {
        matches!(status.download, crate::DownloadState::Failed { .. })
    })
    .await;
    for _ in 0..500 {
        if setup.engine.update_install_failure().is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(matches!(
        setup.engine.update_notice(),
        Some(UpdateNotice::Failed { .. })
    ));
    assert_eq!(setup.engine.update_install_progress(), None);
}

/// The person cancels the question before quitting: the journal ends, the reason shows - a second
/// time as well - and the update installs again, by a click and by itself.
#[tokio::test]
async fn an_update_taken_back_says_so_and_installs_again() {
    let setup = offered(true, None, 1).await;
    downloaded(&setup).await;
    setup.engine.withdraw_update().await;
    assert_eq!(setup.engine.update_install_failure(), None, "none to take");
    let data = setup.root.path().join("data");
    for round in 1..=2 {
        let status = install(&setup).await;
        assert!(status.installing, "{status:?}");
        assert_eq!(setup.launches.load(Ordering::SeqCst), round);
        assert_eq!(setup.engine.update_install_failure(), None);
        setup.engine.withdraw_update().await;
        let journal = Journal::read(&data).expect("reads").expect("a journal");
        assert_eq!(journal.phase, Phase::Failed);
        assert_eq!(journal.reason.as_deref(), Some(WITHDRAWN));
        assert_eq!(setup.engine.update_install_progress(), None, "free at once");
        assert_eq!(
            setup.engine.update_install_failure(),
            Some((VERSION.to_owned(), WITHDRAWN.to_owned()))
        );
    }
    for _ in 0..500 {
        if !setup.engine.desk_state().handed {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let failed = setup.engine.desk_state().stored.failed_before(VERSION);
    assert!(!failed, "taken back is no failure");
    assert!(setup.engine.update_on_quit().await, "installs by itself");
    assert_eq!(setup.launches.load(Ordering::SeqCst), 3);
}

/// While quitting installs the update nothing is told that says "restarts".
#[tokio::test]
async fn an_install_while_quitting_promises_no_restart() {
    let setup = offered(true, None, 1).await;
    downloaded(&setup).await;
    let mut events = setup.engine.subscribe();
    assert!(setup.engine.update_on_quit().await);
    assert_eq!(setup.engine.update_install_progress(), None);
    while let Ok(event) = events.try_recv() {
        assert!(!matches!(event, EngineEvent::Quit { .. }));
    }
}
