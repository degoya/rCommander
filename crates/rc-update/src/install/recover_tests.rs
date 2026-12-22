//! What the next start does after a stop at each phase: it ends in the whole old or the whole new
//! version, never in between.

use std::fs;

use super::*;
use crate::install::fixture::{Fixture, NEW, OLD};

fn exe(fixture: &Fixture) -> PathBuf {
    fixture.journal.executable()
}

fn stored_phase(fixture: &Fixture) -> (Phase, Option<String>) {
    let stored = fixture.stored();
    (stored.phase, stored.reason)
}

#[test]
fn a_stop_before_the_switch_leaves_the_old_version_and_records_the_interruption() {
    for staged in [false, true] {
        let mut fixture = Fixture::zip();
        if staged {
            portable::stage(&mut fixture.journal).expect("stage");
        }
        let recovery =
            recover_at_start(&fixture.data, &exe(&fixture), OLD, &mut None).expect("recover");
        assert_eq!(recovery, Recovery::Continue);
        assert_eq!(
            stored_phase(&fixture),
            (Phase::Failed, Some("update.interrupted".to_owned()))
        );
        fixture.assert_old();
    }
}

#[test]
fn a_stop_during_the_switch_is_taken_back_and_the_newer_program_restarts_as_the_old() {
    let mut fixture = Fixture::zip();
    portable::stage(&mut fixture.journal).expect("stage");
    fixture
        .journal
        .advance(Phase::Switching)
        .expect("switching");
    // Half the switch: the program itself already swapped.
    let previous = fixture.journal.previous_dir();
    fs::create_dir_all(&previous).expect("previous");
    let program = fixture.install.join("rcommander.exe");
    fs::rename(&program, previous.join("rcommander.exe")).expect("aside");
    fs::rename(
        fixture.journal.staged_dir().join("rcommander.exe"),
        &program,
    )
    .expect("place");
    let recovery =
        recover_at_start(&fixture.data, &exe(&fixture), NEW, &mut None).expect("recover");
    assert_eq!(recovery, Recovery::Restart(exe(&fixture)));
    assert_eq!(
        stored_phase(&fixture),
        (Phase::RolledBack, Some("update.interrupted".to_owned()))
    );
    fixture.assert_old();
}

/// Switched and never proven: the first start of the new version may prove it; a second
/// unproven one takes it back with the database copy.
#[test]
fn a_second_unproven_start_of_the_new_version_takes_it_back() {
    let mut fixture = Fixture::zip();
    portable::stage(&mut fixture.journal).expect("stage");
    portable::switch(&mut fixture.journal).expect("switch");
    fs::write(fixture.data.join("rcommander.db"), "migrated").expect("db");
    let first = recover_at_start(&fixture.data, &exe(&fixture), NEW, &mut None).expect("first");
    assert_eq!(first, Recovery::Continue);
    assert_eq!(fixture.stored().start_attempts, 1);
    fixture.assert_new();
    let second = recover_at_start(&fixture.data, &exe(&fixture), NEW, &mut None).expect("second");
    assert_eq!(second, Recovery::Restart(exe(&fixture)));
    assert_eq!(
        stored_phase(&fixture),
        (Phase::RolledBack, Some("update.not_confirmed".to_owned()))
    );
    fixture.assert_old();
    assert_eq!(
        fs::read_to_string(fixture.data.join("rcommander.db")).expect("db"),
        "database before the update"
    );
}

/// RC-120-91: a second window while the first still migrates the database leaves the update
/// alone; once the first is gone without its proof, the next start takes it back.
#[test]
fn a_second_start_takes_nothing_back_while_the_first_still_runs() {
    let mut fixture = Fixture::zip();
    portable::stage(&mut fixture.journal).expect("stage");
    portable::switch(&mut fixture.journal).expect("switch");
    let (mut first, mut second) = (None, None);
    let start = |instance: &mut Option<InstanceLock>| {
        recover_at_start(&fixture.data, &exe(&fixture), NEW, instance).expect("recover")
    };
    assert_eq!(start(&mut first), Recovery::Continue);
    assert!(first.is_some(), "the first start is seen from now on");
    assert_eq!(start(&mut second), Recovery::Continue);
    assert!(second.is_some());
    assert_eq!(fixture.stored().phase, Phase::Switched);
    fixture.assert_new();
    // The second window alone still is a window that may prove it.
    drop(first);
    assert_eq!(start(&mut None), Recovery::Continue);
    assert_eq!(fixture.stored().phase, Phase::Switched);
    // Both crashed.
    drop(second);
    assert_eq!(start(&mut None), Recovery::Restart(exe(&fixture)));
    assert_eq!(
        stored_phase(&fixture),
        (Phase::RolledBack, Some("update.not_confirmed".to_owned()))
    );
    fixture.assert_old();
}

/// The start the updater made is seen too, should its updater be killed; a start with nothing to
/// prove holds nothing the next updater would wait for.
#[test]
fn only_a_start_with_an_update_to_prove_holds_the_instance_lock() {
    let mut fixture = Fixture::zip();
    portable::stage(&mut fixture.journal).expect("stage");
    portable::switch(&mut fixture.journal).expect("switch");
    let updater = crate::install::UpdaterLock::acquire(&fixture.data)
        .expect("lock")
        .expect("free");
    let mut started = None;
    recover_at_start(&fixture.data, &exe(&fixture), NEW, &mut started).expect("recover");
    assert!(started.is_some());
    assert_eq!(
        fixture.stored().start_attempts,
        0,
        "the updater still waits"
    );
    assert!(confirm_started(&fixture.data, NEW).expect("confirm"));
    drop((updater, started));
    let mut later = None;
    recover_at_start(&fixture.data, &exe(&fixture), NEW, &mut later).expect("recover");
    assert!(later.is_none());
    assert!(InstanceLock::wait_until_free(&fixture.data, Duration::ZERO).expect("wait"));
}

/// A start that waited while another one took the update back runs the new program over the old
/// files: it restarts. One that finds the roll-back finished goes on, whatever its version.
#[test]
fn a_start_that_waited_for_a_roll_back_restarts_as_the_old_version() {
    let mut fixture = Fixture::zip();
    fixture
        .journal
        .end(Phase::RolledBack, "update.not_confirmed", "")
        .expect("journal");
    let act = |seen| act_on(fixture.stored(), &fixture.data, NEW, seen, &mut None).expect("act");
    assert_eq!(act(Phase::Switched), Recovery::Restart(exe(&fixture)));
    assert_eq!(act(Phase::RolledBack), Recovery::Continue);
}

#[test]
fn the_first_start_proves_the_update_and_a_later_one_cleans_up_once() {
    let mut fixture = Fixture::zip();
    portable::stage(&mut fixture.journal).expect("stage");
    portable::switch(&mut fixture.journal).expect("switch");
    assert_eq!(
        recover_at_start(&fixture.data, &exe(&fixture), NEW, &mut None).expect("recover"),
        Recovery::Continue
    );
    assert!(!confirm_started(&fixture.data, OLD).expect("other version"));
    assert!(confirm_started(&fixture.data, NEW).expect("confirm"));
    assert_eq!(fixture.stored().phase, Phase::Verified);
    assert!(update_proven(&fixture.data, NEW));
    assert!(!update_proven(&fixture.data, OLD));
    recover_at_start(&fixture.data, &exe(&fixture), NEW, &mut None).expect("clean");
    let stored = fixture.stored();
    assert!(stored.cleaned);
    assert!(
        !fixture.journal.previous_dir().exists(),
        "the old version is gone"
    );
    assert_eq!(
        fixture.read("rcommander.exe").as_deref(),
        Some("new program")
    );
}

/// The copy is put back only while its BLAKE3 is the journal's.
#[test]
fn the_database_copy_is_put_back_only_while_its_digest_matches() {
    let mut fixture = Fixture::zip();
    let copy = fixture.journal.plan.database_copy.clone().expect("copy");
    fs::write(&copy, "changed since the backup").expect("tamper");
    fs::write(fixture.data.join("rcommander.db"), "migrated").expect("db");
    fixture.journal.new_started = true;
    assert!(steps::restore_database(&fixture.journal.plan).is_err());
    assert_eq!(
        fs::read_to_string(fixture.data.join("rcommander.db")).expect("db"),
        "migrated"
    );
    let mut fresh = Fixture::zip();
    fresh.journal.new_started = true;
    assert!(steps::restore_database(&fresh.journal.plan).expect("restore"));
    assert!(
        !fresh.data.join("rcommander.db-wal").exists(),
        "the WAL goes too"
    );
}

#[test]
fn nothing_happens_while_the_updater_runs_or_for_another_program() {
    let mut fixture = Fixture::zip();
    portable::stage(&mut fixture.journal).expect("stage");
    let held = crate::install::UpdaterLock::acquire(&fixture.data)
        .expect("lock")
        .expect("free");
    assert_eq!(
        recover_at_start(&fixture.data, &exe(&fixture), OLD, &mut None).expect("recover"),
        Recovery::Continue
    );
    assert_eq!(fixture.stored().phase, Phase::Staged);
    drop(held);
    let elsewhere = fixture.install.join("elsewhere").join("rcommander.exe");
    assert_eq!(
        recover_at_start(&fixture.data, &elsewhere, OLD, &mut None).expect("recover"),
        Recovery::Continue
    );
    assert_eq!(fixture.stored().phase, Phase::Staged);
}

/// RC-080-69: while a headless `rcommander mcp` (or a window) still has the database open, a
/// roll-back puts the program files back and leaves the database alone; once it let go, the copy
/// goes back in place.
#[test]
fn a_roll_back_leaves_the_database_alone_while_another_process_has_it_open() {
    let mut fixture = Fixture::zip();
    portable::stage(&mut fixture.journal).expect("stage");
    portable::switch(&mut fixture.journal).expect("switch");
    fixture.journal.new_started = true;
    fs::write(fixture.data.join("rcommander.db"), "written by the server").expect("db");
    let server = crate::install::DatabaseLock::share(&fixture.data)
        .expect("lock")
        .expect("free");
    take_back_waiting(
        &mut fixture.journal,
        "update.not_confirmed",
        "unproven",
        Duration::ZERO,
    )
    .expect("take back");
    assert_eq!(
        stored_phase(&fixture),
        (
            Phase::RolledBack,
            Some("update.instance_running".to_owned())
        )
    );
    fixture.assert_old();
    assert_eq!(
        fs::read_to_string(fixture.data.join("rcommander.db")).expect("db"),
        "written by the server",
        "the live database stays where the server writes"
    );
    assert!(
        fixture
            .journal
            .plan
            .database_copy
            .as_ref()
            .is_some_and(|copy| copy.is_file()),
        "the copy stays for the manual recovery"
    );
    drop(server);

    // A window's share keeps it too; with nobody left, the copy goes back.
    let mut fixture = Fixture::zip();
    portable::stage(&mut fixture.journal).expect("stage");
    portable::switch(&mut fixture.journal).expect("switch");
    fixture.journal.new_started = true;
    fs::write(fixture.data.join("rcommander.db"), "migrated").expect("db");
    let window = crate::install::InstanceLock::share(&fixture.data)
        .expect("lock")
        .expect("free");
    assert!(!database_free(&fixture.data, Duration::ZERO).expect("check"));
    drop(window);
    assert!(database_free(&fixture.data, Duration::ZERO).expect("check"));
    take_back_waiting(
        &mut fixture.journal,
        "update.not_confirmed",
        "unproven",
        Duration::ZERO,
    )
    .expect("take back");
    assert_eq!(
        stored_phase(&fixture),
        (Phase::RolledBack, Some("update.not_confirmed".to_owned()))
    );
    assert_eq!(
        fs::read_to_string(fixture.data.join("rcommander.db")).expect("db"),
        "database before the update"
    );
}
