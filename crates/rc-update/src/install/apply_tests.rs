//! The updater's run on a fixture installation: what it changes and what it leaves, without a
//! window; the programs it starts are the Unix candidates' scripts.

use std::fs;

use super::*;
use crate::install::fixture::{Fixture, OLD};
#[cfg(unix)]
use crate::install::fixture::{NEW, locked_folder, tar_archive, unlock};
#[cfg(unix)]
use crate::sign::hex_sha256;

/// No wait for the old window, a second for the proof.
fn no_wait() -> Waits {
    Waits {
        instance: Duration::ZERO,
        least_confirm: Duration::from_secs(1),
    }
}

fn plenty(_: &Path) -> Option<u64> {
    Some(u64::MAX)
}

fn run_fixture(fixture: &mut Fixture) -> i32 {
    fixture.journal.write().expect("journal");
    run_with(&Journal::path(&fixture.data), &plenty, no_wait()).expect("run")
}

/// "Install when quitting": the switch is made, the new version waits for the next start.
#[test]
fn an_update_left_to_the_next_start_switches_and_starts_nothing() {
    for mut fixture in [Fixture::zip(), Fixture::tar()] {
        fixture.journal.plan.start_new = false;
        assert_eq!(run_fixture(&mut fixture), 0);
        let stored = fixture.stored();
        assert_eq!(stored.phase, Phase::Switched);
        assert!(!stored.new_started);
        fixture.assert_new();
    }
}

/// While a window still runs, nothing changes and nothing starts.
#[test]
fn a_window_that_does_not_end_leaves_everything_as_it_was() {
    let mut fixture = Fixture::zip();
    let _window = InstanceLock::share(&fixture.data)
        .expect("lock")
        .expect("free");
    assert_eq!(run_fixture(&mut fixture), 1);
    let stored = fixture.stored();
    assert_eq!(stored.phase, Phase::Failed);
    assert_eq!(stored.reason.as_deref(), Some("update.app_did_not_end"));
    fixture.assert_old();
}

/// The window took the update back while the updater waited for its end: the updater goes soon,
/// long before its limit, and changes and starts nothing - also when the window ends right after.
#[test]
fn an_update_the_window_took_back_changes_nothing() {
    for window_stays in [true, false] {
        let mut fixture = Fixture::zip();
        let mut window = InstanceLock::share(&fixture.data).expect("lock");
        assert!(window.is_some(), "free");
        fixture.journal.write().expect("journal");
        let journal_path = Journal::path(&fixture.data);
        let waits = Waits {
            instance: Duration::from_secs(60),
            ..no_wait()
        };
        let started = Instant::now();
        let updater = std::thread::spawn(move || run_with(&journal_path, &plenty, waits));
        std::thread::sleep(Duration::from_millis(200));
        let mut handed = fixture.stored();
        handed
            .end(Phase::Failed, "update.withdrawn", "the window did not end")
            .expect("taken back");
        if !window_stays {
            window.take();
        }
        assert_eq!(updater.join().expect("no panic").expect("run"), 1);
        assert!(started.elapsed() < Duration::from_secs(30), "it waited on");
        let stored = fixture.stored();
        assert_eq!(stored.phase, Phase::Failed);
        assert_eq!(stored.reason.as_deref(), Some("update.withdrawn"));
        fixture.assert_old();
    }
}

/// T-SWAP: an artifact exchanged after the check is never unpacked.
#[test]
fn an_artifact_swapped_after_the_check_is_not_unpacked() {
    let mut fixture = Fixture::zip();
    fixture.journal.plan.start_new = false;
    let mut bytes = fs::read(&fixture.journal.plan.artifact).expect("artifact");
    bytes[10] ^= 0xff;
    fs::write(&fixture.journal.plan.artifact, bytes).expect("swap");
    assert_eq!(run_fixture(&mut fixture), 1);
    let stored = fixture.stored();
    assert_eq!(stored.reason.as_deref(), Some("update.digest_mismatch"));
    fixture.assert_old();
    assert!(!fixture.journal.staged_dir().exists());
}

#[test]
fn a_program_folder_without_room_is_refused_before_anything_moves() {
    let mut fixture = Fixture::zip();
    fixture.journal.plan.start_new = false;
    fixture.journal.write().expect("journal");
    let tight = |_: &Path| Some(1);
    let code = run_with(&Journal::path(&fixture.data), &tight, no_wait()).expect("run");
    assert_eq!(code, 1);
    assert_eq!(
        fixture.stored().reason.as_deref(),
        Some("update.not_enough_space")
    );
    fixture.assert_old();
}

/// An installation whose new version is `script`, with `more` files in the archive.
#[cfg(unix)]
fn candidate(script: &str, more: &[(&str, &str)]) -> Fixture {
    let mut fixture = Fixture::tar();
    let artifact = fixture.journal.plan.artifact.clone();
    let folder = "rcommander-2.0.0-linux-x64";
    let mut files = vec![
        (format!("{folder}/rcommander"), script),
        (format!("{folder}/VERSION.txt"), NEW),
    ];
    for &(name, text) in more {
        files.push((format!("{folder}/{name}"), text));
    }
    tar_archive(&artifact, &files);
    let bytes = fs::read(&artifact).expect("artifact");
    fixture.journal.plan.sha256 = hex_sha256(&bytes);
    fixture.journal.plan.size = bytes.len() as u64;
    fixture
}

/// An installation whose new version the system cannot start: an interpreter that is not there,
/// on Windows a text named `.exe`.
#[cfg(unix)]
fn unstartable() -> Fixture {
    candidate("#!/nonexistent/interpreter\n", &[])
}

#[cfg(not(unix))]
fn unstartable() -> Fixture {
    Fixture::zip()
}

fn database(fixture: &Fixture) -> String {
    fs::read_to_string(fixture.data.join("rcommander.db")).expect("db")
}

/// A switch that fails half-way: some entries are the new version's already when one will not
/// move. The files go back, and the database, which no new version saw, stays.
fn assert_switch_failed(fixture: &mut Fixture) {
    assert_eq!(run_fixture(fixture), 2);
    let stored = fixture.stored();
    assert_eq!(stored.phase, Phase::RolledBack);
    assert_eq!(stored.reason.as_deref(), Some("update.switch_failed"));
    assert!(!stored.new_started);
    fixture.assert_old();
    assert_eq!(database(fixture), "live database");
}

/// Unix lets an open file move; a folder without the right to write does not leave its parent.
#[cfg(unix)]
#[test]
fn an_entry_that_will_not_move_takes_the_switch_back() {
    let mut fixture = candidate("#!/bin/sh\nexit 0\n", &[("locked/server", "new")]);
    let Some(locked) = locked_folder(&fixture.install) else {
        return;
    };
    assert_switch_failed(&mut fixture);
    unlock(&locked);
    assert_eq!(
        fixture.read("locked/rcommander-mcp").as_deref(),
        Some("a server a client started")
    );
    assert!(fixture.read("locked/server").is_none());
}

/// Windows' likeliest failure: another program has a file open and does not share its removal.
#[cfg(windows)]
#[test]
fn a_file_another_program_holds_takes_the_switch_back() {
    use std::os::windows::fs::OpenOptionsExt as _;
    const FILE_SHARE_READ: u32 = 0x0000_0001;
    let mut fixture = Fixture::zip();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(fixture.install.join("README.md"))
        .expect("hold");
    assert_switch_failed(&mut fixture);
    drop(held);
}

#[test]
fn a_new_version_that_cannot_be_started_is_taken_back_with_its_database() {
    let mut fixture = unstartable();
    assert_eq!(run_fixture(&mut fixture), 2);
    let stored = fixture.stored();
    assert_eq!(stored.phase, Phase::RolledBack);
    assert_eq!(stored.reason.as_deref(), Some("update.start_failed"));
    fixture.assert_old();
    assert_eq!(database(&fixture), "database before the update");
}

/// The new version runs and says nothing: it is ended when the time is up and taken back.
#[cfg(unix)]
#[test]
fn a_new_version_that_proves_nothing_in_time_is_ended_and_taken_back() {
    let mut fixture = candidate("#!/bin/sh\nexec sleep 30\n", &[]);
    fixture.journal.plan.confirm_timeout_secs = 0;
    let started = Instant::now();
    assert_eq!(run_fixture(&mut fixture), 2);
    // At least the shortest wait, and not until the program ended by itself.
    assert!(started.elapsed() >= no_wait().least_confirm);
    assert!(started.elapsed() < Duration::from_secs(25));
    let stored = fixture.stored();
    assert_eq!(stored.phase, Phase::RolledBack);
    assert_eq!(stored.reason.as_deref(), Some("update.confirm_timeout"));
    fixture.assert_old();
    assert_eq!(database(&fixture), "database before the update");
}

/// A roll-back that cannot put the database back says so, and everything the manual recovery
/// needs stays: the live database with its journal in place, the copy where it was.
#[test]
fn a_roll_back_that_fails_is_recorded_and_leaves_the_database_in_place() {
    let mut fixture = unstartable();
    let copy = fixture.journal.plan.database_copy.clone().expect("copy");
    fs::write(&copy, "changed since the backup").expect("tamper");
    assert_eq!(run_fixture(&mut fixture), 1);
    let stored = fixture.stored();
    assert_eq!(stored.phase, Phase::Failed);
    assert_eq!(stored.reason.as_deref(), Some("update.rollback_failed"));
    fixture.assert_old();
    assert_eq!(database(&fixture), "live database");
    assert!(fixture.data.join("rcommander.db-wal").is_file());
    // The next start changes nothing about it.
    let executable = fixture.journal.executable();
    let next = recover::recover_at_start(&fixture.data, &executable, OLD, &mut None);
    assert_eq!(next.expect("recover"), recover::Recovery::Continue);
    assert!(!fixture.stored().cleaned);
    assert!(copy.is_file());
    assert_eq!(database(&fixture), "live database");
}

/// A candidate that ends right after its start is taken back with the database copy.
#[cfg(unix)]
#[test]
fn a_candidate_that_ends_at_once_is_rolled_back_with_its_database() {
    let mut fixture = candidate("#!/bin/sh\nexit 3\n", &[]);
    fixture.journal.plan.confirm_timeout_secs = 30;
    // The new version migrated the database before it ended.
    fs::write(
        fixture.data.join("rcommander.db"),
        "migrated by the new version",
    )
    .expect("db");
    assert_eq!(run_fixture(&mut fixture), 2);
    let stored = fixture.stored();
    assert_eq!(stored.phase, Phase::RolledBack);
    assert_eq!(stored.reason.as_deref(), Some("update.new_version_exited"));
    fixture.assert_old();
    assert_eq!(
        fs::read_to_string(fixture.data.join("rcommander.db")).expect("db"),
        "database before the update"
    );
}
