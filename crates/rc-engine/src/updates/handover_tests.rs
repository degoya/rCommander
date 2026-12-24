//! A stored offer is installed only while it is newer than the running version, and when a
//! hand-over counts as given up.

use rc_update::install::UpdaterLock;

use super::{given_up, not_older};
use crate::updates::RUNNING;

#[test]
fn only_a_newer_stored_offer_is_downloaded_or_installed() {
    assert!(not_older("999.0.0").is_ok());
    for stale in [RUNNING, "0.1.0", "not a version"] {
        let refused = not_older(stale).expect_err(stale);
        assert_eq!(refused.code(), "update.no_offer", "{stale}");
    }
}

/// An updater that wrote nothing counts as gone only after the time it has to wait for the window,
/// and never while one runs.
#[test]
fn a_silent_updater_is_given_up_late_and_only_when_it_is_gone() {
    let root = tempfile::tempdir().expect("temp dir");
    let data = root.path();
    assert!(!given_up(data, false));
    let running = UpdaterLock::acquire(data).expect("lock").expect("free");
    assert!(!given_up(data, true));
    drop(running);
    assert!(given_up(data, true));
}
