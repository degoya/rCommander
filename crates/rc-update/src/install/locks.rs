//! The locks of an update (RC-100-06), released by the operating system with the process -
//! never a process id that may have been reused.
//!
//! * [`UpdaterLock`] on `<data>/update/updater.lock`: held by the updater for its whole life;
//!   whether an updater runs is whether it can be taken.
//! * [`InstanceLock`] on `<data>/update/instance.lock`: every window holds it shared while it
//!   runs (`rcommander mcp` does not, so a client's server never blocks an update); the updater
//!   waits until it can take it alone, which is when the last window has ended. A start of a
//!   version still to be proven takes its share before it opens the database (`recover.rs`,
//!   RC-120-91), so a second start tells one still at work from one that crashed.
//! * [`RecoveryLock`] on `<data>/update/recovery.lock`: held by a start while it acts on the
//!   journal; a second start waits its turn and then reads what the first one left.
//! * [`DatabaseLock`] on `<data>/update/database.lock`: held shared by `rcommander mcp` while it
//!   serves headless with the database open (RC-080-69). It never blocks the switch of the
//!   program files; a roll-back puts the database copy back only once neither a window nor such
//!   a server holds a share ([`database_free`]) - else the server's writes would go to a file
//!   moved aside (Unix), or the move would fail (Windows).
//! * [`DatabaseAlone`]: the instance and the database lock, both held alone while a start puts a
//!   restored database in place (RC-130-24). Windows and headless servers take their share
//!   before they open the database, and wait for it while that goes on.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use super::{DATABASE_LOCK_FILE, INSTANCE_LOCK_FILE, LOCK_FILE, RECOVERY_LOCK_FILE, update_dir};

fn open(data: &Path, name: &str) -> Result<fs::File> {
    let directory = update_dir(data);
    fs::create_dir_all(&directory).with_context(|| format!("create {}", directory.display()))?;
    let path = directory.join(name);
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .with_context(|| format!("open {}", path.display()))
}

/// The updater's lock, released with the process.
#[derive(Debug)]
pub struct UpdaterLock {
    _file: fs::File,
}

impl UpdaterLock {
    /// Takes the lock; `None` while another updater holds it.
    ///
    /// # Errors
    ///
    /// When the lock file cannot be opened or locked.
    pub fn acquire(data: &Path) -> Result<Option<Self>> {
        let file = open(data, LOCK_FILE)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { _file: file })),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(error)) => Err(error).context("lock the updater"),
        }
    }
}

/// Whether an updater runs for this data directory right now.
#[must_use]
pub fn updater_running(data: &Path) -> bool {
    if !update_dir(data).join(LOCK_FILE).exists() {
        return false;
    }
    matches!(UpdaterLock::acquire(data), Ok(None))
}

/// A start's turn at the journal and at a staged restore, let go when it is dropped.
#[derive(Debug)]
pub struct RecoveryLock {
    _file: fs::File,
}

impl RecoveryLock {
    /// Waits for the turn. Without a limit: every step the holder takes has its own, and the
    /// system frees the lock with the process.
    ///
    /// # Errors
    ///
    /// When the lock file cannot be opened or locked.
    pub fn wait(data: &Path) -> Result<Self> {
        let file = open(data, RECOVERY_LOCK_FILE)?;
        file.lock().context("lock the recovery")?;
        Ok(Self { _file: file })
    }
}

/// A window's share of the instance lock, held for its life.
#[derive(Debug)]
pub struct InstanceLock {
    _file: fs::File,
}

impl InstanceLock {
    /// Takes a share of the lock for this window. `None` while an updater holds it alone (it
    /// lets go within moments, once it saw the old window end): the window runs without one.
    ///
    /// # Errors
    ///
    /// When the lock file cannot be opened or locked.
    pub fn share(data: &Path) -> Result<Option<Self>> {
        Self::share_within(data, Duration::ZERO)
    }

    /// [`InstanceLock::share`], waiting up to `wait` while another process holds the lock alone.
    ///
    /// # Errors
    ///
    /// When the lock file cannot be opened or locked.
    pub fn share_within(data: &Path, wait: Duration) -> Result<Option<Self>> {
        let file = lock_within(data, INSTANCE_LOCK_FILE, wait, fs::File::try_lock_shared)?;
        Ok(file.map(|file| Self { _file: file }))
    }

    /// Waits up to `wait` until no window holds a share; whether none does. The lock is let go
    /// again at once: the new version takes its own share when it starts.
    ///
    /// # Errors
    ///
    /// When the lock file cannot be opened or locked.
    pub fn wait_until_free(data: &Path, wait: Duration) -> Result<bool> {
        wait_alone(data, INSTANCE_LOCK_FILE, wait)
    }
}

/// A headless server's share of the database lock, held while it has the database open.
#[derive(Debug)]
pub struct DatabaseLock {
    _file: fs::File,
}

impl DatabaseLock {
    /// Takes a share of the lock for this process. `None` while a roll-back holds it alone (for
    /// the moment it checks): the server runs without one.
    ///
    /// # Errors
    ///
    /// When the lock file cannot be opened or locked.
    pub fn share(data: &Path) -> Result<Option<Self>> {
        Self::share_within(data, Duration::ZERO)
    }

    /// [`DatabaseLock::share`], waiting up to `wait` while another process holds the lock alone.
    ///
    /// # Errors
    ///
    /// When the lock file cannot be opened or locked.
    pub fn share_within(data: &Path, wait: Duration) -> Result<Option<Self>> {
        let file = lock_within(data, DATABASE_LOCK_FILE, wait, fs::File::try_lock_shared)?;
        Ok(file.map(|file| Self { _file: file }))
    }
}

/// The database for this process alone: no window and no headless server has it open, and none
/// opens it before this is dropped (RC-130-24). A share this process holds itself counts like
/// any other and must be let go first.
#[derive(Debug)]
pub struct DatabaseAlone {
    _instance: fs::File,
    _database: fs::File,
}

impl DatabaseAlone {
    /// Waits up to `wait` until no window and no headless server holds a share, and keeps both
    /// locks; `None` while one still does.
    ///
    /// # Errors
    ///
    /// When a lock file cannot be opened or locked.
    pub fn acquire(data: &Path, wait: Duration) -> Result<Option<Self>> {
        let started = Instant::now();
        let alone = fs::File::try_lock;
        let Some(instance) = lock_within(data, INSTANCE_LOCK_FILE, wait, alone)? else {
            return Ok(None);
        };
        let left = wait.saturating_sub(started.elapsed());
        let database = lock_within(data, DATABASE_LOCK_FILE, left, alone)?;
        Ok(database.map(|database| Self {
            _instance: instance,
            _database: database,
        }))
    }
}

/// Waits up to `wait` until no window and no headless server holds a share of its lock; whether
/// none does. A roll-back puts the database copy back only then.
///
/// # Errors
///
/// When a lock file cannot be opened or locked.
pub fn database_free(data: &Path, wait: Duration) -> Result<bool> {
    let started = Instant::now();
    if !wait_alone(data, INSTANCE_LOCK_FILE, wait)? {
        return Ok(false);
    }
    wait_alone(
        data,
        DATABASE_LOCK_FILE,
        wait.saturating_sub(started.elapsed()),
    )
}

/// Waits up to `wait` until the lock `name` can be taken alone, and lets it go at once.
fn wait_alone(data: &Path, name: &str, wait: Duration) -> Result<bool> {
    let Some(file) = lock_within(data, name, wait, fs::File::try_lock)? else {
        return Ok(false);
    };
    file.unlock().with_context(|| format!("unlock {name}"))?;
    Ok(true)
}

/// Takes the lock `name` with `lock` - shared or alone - trying for up to `wait`; `None` while
/// others hold it against that.
fn lock_within(
    data: &Path,
    name: &str,
    wait: Duration,
    lock: fn(&fs::File) -> Result<(), fs::TryLockError>,
) -> Result<Option<fs::File>> {
    let file = open(data, name)?;
    let started = Instant::now();
    loop {
        match lock(&file) {
            Ok(()) => return Ok(Some(file)),
            Err(fs::TryLockError::WouldBlock) if started.elapsed() < wait => {
                std::thread::sleep(Duration::from_millis(200));
            }
            Err(fs::TryLockError::WouldBlock) => return Ok(None),
            Err(fs::TryLockError::Error(error)) => {
                return Err(error).with_context(|| format!("lock {name}"));
            }
        }
    }
}

#[cfg(test)]
#[path = "locks_tests.rs"]
mod tests;
