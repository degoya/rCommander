//! The database's way back (RC-120-91): whatever fails and wherever a run stops, a whole database
//! is in place afterwards, and no run writes over the original set aside.

use super::*;
use crate::install::fixture::{Fixture, NEW, OLD, write};
use crate::install::portable;
use crate::install::recover::{Recovery, database_is_aside, recover_at_start};

const COPY: &str = "database before the update";
const LIVE: &str = "migrated by the new version";
const WAL: &str = "live journal";

/// The files of a roll-back at work: what a stopped run can leave.
struct Files {
    live: PathBuf,
    wal: PathBuf,
    restoring: PathBuf,
    aside: PathBuf,
    aside_wal: PathBuf,
}

/// An installation whose new version ran and migrated the database, its roll-back begun.
fn rolling_back() -> (Fixture, Files) {
    let mut fixture = Fixture::zip();
    portable::stage(&mut fixture.journal).expect("stage");
    portable::switch(&mut fixture.journal).expect("switch");
    fixture.journal.new_started = true;
    fixture.journal.reason = Some("update.confirm_timeout".to_owned());
    fixture
        .journal
        .advance(Phase::RollingBack)
        .expect("journal");
    let replaced = replaced_dir(&fixture.data);
    let files = Files {
        live: fixture.data.join("rcommander.db"),
        wal: fixture.data.join("rcommander.db-wal"),
        restoring: fixture.data.join("rcommander.db.restoring"),
        aside: replaced.join("rcommander.db"),
        aside_wal: replaced.join("rcommander.db-wal"),
    };
    write(&files.live, LIVE);
    (fixture, files)
}

fn text(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

/// What a run stopped between its two renames leaves: the original aside, nothing in its place.
fn stop_in_the_gap(files: &Files) {
    write(&files.aside_wal, WAL);
    fs::remove_file(&files.wal).expect("wal");
    fs::rename(&files.live, &files.aside).expect("aside");
}

/// A folder of the copy's name stands for a full disk: the copy can be read and not written.
#[test]
fn a_copy_that_cannot_be_written_leaves_the_live_database_in_place() {
    let (fixture, files) = rolling_back();
    fs::create_dir(&files.restoring).expect("block");
    assert!(restore_database(&fixture.journal.plan).is_err());
    assert_eq!(text(&files.live).as_deref(), Some(LIVE));
    assert_eq!(text(&files.wal).as_deref(), Some(WAL));
    // With room again, the same call goes through.
    fs::remove_dir(&files.restoring).expect("room");
    assert!(restore_database(&fixture.journal.plan).expect("restore"));
    assert_eq!(text(&files.live).as_deref(), Some(COPY));
    assert!(!exists(&files.wal), "no old WAL beside the copy");
    assert_eq!(text(&files.aside).as_deref(), Some(LIVE));
    assert_eq!(text(&files.aside_wal).as_deref(), Some(WAL));
}

/// The second run's copy fails with the original still aside from the first: it goes back.
#[test]
fn a_failure_after_a_stop_puts_the_original_back() {
    let (fixture, files) = rolling_back();
    stop_in_the_gap(&files);
    fs::create_dir(&files.restoring).expect("block");
    assert!(database_is_aside(&fixture.data));
    assert!(restore_database(&fixture.journal.plan).is_err());
    assert_eq!(text(&files.live).as_deref(), Some(LIVE));
    assert_eq!(text(&files.wal).as_deref(), Some(WAL));
    assert!(!exists(&files.aside));
    assert!(!database_is_aside(&fixture.data));
}

/// Leaves the files as a run stopped at one place has them.
type Leave = fn(&Files);

/// Every place a run can stop at: the next start finishes, and the original stays aside whole.
#[test]
fn a_restore_stopped_anywhere_is_finished_by_the_next_start() {
    let stops: [(&str, Leave); 6] = [
        ("half a copy", |files| {
            write(&files.restoring, "database be")
        }),
        ("the journal aside", |files| {
            write(&files.restoring, COPY);
            write(&files.aside_wal, WAL);
            fs::remove_file(&files.wal).expect("wal");
        }),
        ("in the gap", |files| {
            write(&files.restoring, COPY);
            stop_in_the_gap(files);
        }),
        ("the database aside, its journal not", |files| {
            fs::create_dir_all(files.aside.parent().expect("folder")).expect("folder");
            fs::rename(&files.live, &files.aside).expect("aside");
        }),
        ("the copy in place", |files| {
            stop_in_the_gap(files);
            write(&files.live, COPY);
        }),
        ("an empty database in the gap", |files| {
            stop_in_the_gap(files);
            write(&files.live, "");
            write(&files.wal, "another journal");
        }),
    ];
    for (stop, leave) in stops {
        let (fixture, files) = rolling_back();
        leave(&files);
        let executable = fixture.journal.executable();
        let recovery =
            recover_at_start(&fixture.data, &executable, NEW, &mut None).expect("recover");
        assert_eq!(recovery, Recovery::Restart(executable), "{stop}");
        let stored = fixture.stored();
        assert_eq!(stored.phase, Phase::RolledBack, "{stop}");
        assert_eq!(
            stored.reason.as_deref(),
            Some("update.confirm_timeout"),
            "{stop}"
        );
        assert_eq!(text(&files.live).as_deref(), Some(COPY), "{stop}");
        assert!(!exists(&files.wal), "{stop}");
        assert!(!exists(&files.restoring), "{stop}");
        assert_eq!(text(&files.aside).as_deref(), Some(LIVE), "{stop}");
        assert_eq!(text(&files.aside_wal).as_deref(), Some(WAL), "{stop}");
        fixture.assert_old();
    }
}

/// `update.rollback_failed` with the database still aside: the start is told not to open one,
/// and the next start puts the original back.
#[test]
fn a_failed_roll_back_never_leads_to_an_empty_database() {
    let (mut fixture, files) = rolling_back();
    portable::roll_back(&fixture.journal).expect("files");
    stop_in_the_gap(&files);
    fixture
        .journal
        .end(Phase::Failed, "update.rollback_failed", "")
        .expect("journal");
    assert!(database_is_aside(&fixture.data));
    let executable = fixture.journal.executable();
    let recovery = recover_at_start(&fixture.data, &executable, OLD, &mut None).expect("recover");
    assert_eq!(recovery, Recovery::Continue);
    assert!(!database_is_aside(&fixture.data));
    assert_eq!(text(&files.live).as_deref(), Some(LIVE));
    assert_eq!(text(&files.wal).as_deref(), Some(WAL));
}

/// What an earlier update's roll-back set aside is gone before this one can take it for its own.
#[test]
fn a_new_update_starts_without_an_earlier_ones_database() {
    let mut fixture = Fixture::zip();
    let stale = replaced_dir(&fixture.data).join("rcommander.db");
    write(&stale, "an earlier update's");
    portable::stage(&mut fixture.journal).expect("stage");
    assert!(!exists(&stale));
}
