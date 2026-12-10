//! The settings case of RC-120-28 (`scripts/perf.sh --cases`): whether the settings want a
//! cache. A folder change in a git working tree with the git marks on reads its settings anew -
//! the marks' scope, program, ignored files and branch, the column set's - each one SQLite
//! query, none cached (`settings.rs`).
//!
//! `perf git-folders <work folder> <changes>` makes `<work folder>` (it must not exist) with a
//! git working tree of two folders of [`FILES`] files each and a database beside it with the
//! marks on, then prints `settings_read_us` (one stored setting read, the mean of
//! [`SETTING_READS`]), `git_folder_shown` (a change between the two folders until the panel
//! shows the folder, the mean in ms), `git_folder_marks` (until its git marks are there, the
//! mean in ms, the marks' debounce of 300 ms included), `git_folder_missed` (changes whose marks
//! did not come within [`MARKS_WITHIN`]) and `git_folder_changes`. Needs `git` on the `PATH`.

use std::{
    error::Error,
    path::Path,
    time::{Duration, Instant},
};

use rc_db::Db;
use rc_engine::{
    Command, Engine, EngineEvent, PanelChange, PanelId,
    settings::{GIT_STATUS_KEY, stored_setting},
};
use rc_process::NoConsoleWindow as _;
use rc_vfs::VfsPath;
use tokio::sync::broadcast::{
    Receiver,
    error::{RecvError, TryRecvError},
};

use super::LEFT;

/// The files in each of the two folders.
const FILES: usize = 100;
/// The setting reads the mean of one is taken over.
const SETTING_READS: u32 = 1000;
/// How long a change waits for its folder's git marks.
const MARKS_WITHIN: Duration = Duration::from_secs(10);

pub(super) async fn run(dir: &Path, changes: usize) -> Result<(), Box<dyn Error>> {
    let repo = dir.join("repo");
    make(&repo)?;
    let db = Db::open(&dir.join("perf.db")).await?;
    db.set(GIT_STATUS_KEY, "local").await?;
    let started = Instant::now();
    for _ in 0..SETTING_READS {
        let _ = stored_setting(&db, GIT_STATUS_KEY).await;
    }
    let read = started.elapsed().as_secs_f64() * 1_000_000.0 / f64::from(SETTING_READS);
    println!("settings_read_us\t{read:.1}");

    let engine = Engine::open(VfsPath::local(&repo), VfsPath::local(&repo)).await?;
    engine.attach_db(db);
    let mut events = engine.subscribe();
    // What the start asked for is over before the first change is timed.
    tokio::time::sleep(Duration::from_secs(1)).await;
    drain(&mut events);
    let (mut shown, mut marked, mut missed) = (0.0, 0.0, 0_usize);
    for change in 0..changes {
        let folder = repo.join(if change % 2 == 0 { "a" } else { "b" });
        let started = Instant::now();
        let navigate = Command::Navigate {
            panel: LEFT,
            path: folder.display().to_string(),
        };
        engine.dispatch(navigate).await?;
        shown += started.elapsed().as_secs_f64() * 1000.0;
        if marks(&mut events).await {
            marked += started.elapsed().as_secs_f64() * 1000.0;
        } else {
            missed += 1;
        }
    }
    let count = changes.max(1) as f64;
    let arrived = (changes - missed).max(1) as f64;
    println!("git_folder_shown\t{:.1}", shown / count);
    println!("git_folder_marks\t{:.1}", marked / arrived);
    println!("git_folder_missed\t{missed}");
    println!("git_folder_changes\t{changes}");
    Ok(())
}

/// Whether the left panel's git marks came within [`MARKS_WITHIN`].
async fn marks(events: &mut Receiver<EngineEvent>) -> bool {
    let wait = async {
        loop {
            match events.recv().await {
                Ok(EngineEvent::Panel {
                    panel: PanelId::Left,
                    change: PanelChange::Git,
                }) => return true,
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return false,
            }
        }
    };
    tokio::time::timeout(MARKS_WITHIN, wait)
        .await
        .unwrap_or(false)
}

/// Every event waiting.
fn drain(events: &mut Receiver<EngineEvent>) {
    loop {
        match events.try_recv() {
            Ok(_) | Err(TryRecvError::Lagged(_)) => {}
            Err(TryRecvError::Empty | TryRecvError::Closed) => return,
        }
    }
}

/// `repo`, which must not exist, as a git working tree with folders `a` and `b` of [`FILES`]
/// files each, none of them committed.
fn make(repo: &Path) -> Result<(), Box<dyn Error>> {
    std::fs::create_dir_all(repo)?;
    let status = std::process::Command::new("git")
        .arg("init")
        .arg("-q")
        .arg(repo)
        .no_console_window()
        .status()?;
    if !status.success() {
        return Err(format!("git init failed: {status}").into());
    }
    for folder in ["a", "b"] {
        let folder = repo.join(folder);
        std::fs::create_dir(&folder)?;
        for index in 0..FILES {
            std::fs::write(folder.join(format!("f{index:04}.txt")), b"x")?;
        }
    }
    Ok(())
}
