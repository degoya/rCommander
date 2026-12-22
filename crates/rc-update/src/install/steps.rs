//! The steps around the switch (RC-100-06): the artifact checked once more and unpacked from the
//! handle that was hashed (T-SWAP), the database copy put back after a failed start, and the
//! leftovers of a finished update.
//!
//! Copied and adapted from rDownloader's `crates/rd-update/src/install/steps.rs` at commit
//! 26c8592a6: no installer kept; the database copy is put back only while its BLAKE3 matches.

use std::fs;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};

use super::{
    InstallError, Journal, Phase, Plan,
    durable::{exists, remove_any, rename, sync_directory},
    process::UPDATER_DIR,
    trash, update_dir,
};
use crate::sign::hex;

/// 64 lowercase hexadecimal digits: a SHA-256 or a BLAKE3.
#[must_use]
pub fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Hashes the downloaded artifact again: it lay in the data directory between the check and
/// this use, and only what the signed manifest describes is ever installed.
///
/// # Errors
///
/// `update.digest_mismatch` when size or SHA-256 differ, `update.download_failed` when it is gone.
pub fn verify_artifact(plan: &Plan) -> Result<(), InstallError> {
    open_artifact(plan).map(drop)
}

/// The plan's artifact, opened and checked: the handle the switch unpacks from.
///
/// # Errors
///
/// As [`verify_artifact`].
pub fn open_artifact(plan: &Plan) -> Result<fs::File, InstallError> {
    open_checked(&plan.artifact, &plan.sha256, plan.size)
}

/// Opens `path`, checks its size and SHA-256 and returns the handle at the file's start: what is
/// read through it is what was hashed, where hashing one opening and using the path again would
/// let a file swapped in between be installed. On Windows the handle shares reading only, so
/// while it is open nobody writes, renames or removes the file.
///
/// # Errors
///
/// `update.digest_mismatch` or `update.download_failed`.
pub(crate) fn open_checked(path: &Path, sha256: &str, size: u64) -> Result<fs::File, InstallError> {
    let gone = |error: std::io::Error| {
        InstallError::new(
            "update.download_failed",
            format!("{}: {error}", path.display()),
        )
    };
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        const FILE_SHARE_READ: u32 = 0x0000_0001;
        options.share_mode(FILE_SHARE_READ);
    }
    let mut file = options.open(path).map_err(gone)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 1 << 16];
    let mut read_bytes: u64 = 0;
    loop {
        let read = file.read(&mut buffer).map_err(gone)?;
        if read == 0 {
            break;
        }
        read_bytes = read_bytes.saturating_add(read as u64);
        hasher.update(&buffer[..read]);
    }
    if size != read_bytes || hex(&hasher.finalize()) != sha256 {
        return Err(InstallError::new(
            "update.digest_mismatch",
            format!("{} is not the file that was checked", path.display()),
        ));
    }
    file.seek(SeekFrom::Start(0)).map_err(gone)?;
    Ok(file)
}

/// The BLAKE3 of a file, hex.
///
/// # Errors
///
/// When the file cannot be read.
pub fn blake3_of(path: &Path) -> Result<String> {
    let mut hasher = blake3::Hasher::new();
    let mut file = fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
    std::io::copy(&mut file, &mut hasher).with_context(|| format!("read {}", path.display()))?;
    Ok(hasher.finalize().to_hex().to_string())
}

/// Inside `<data>/update`: the database a roll-back took out of its place.
const REPLACED_DIR: &str = "replaced-database";
/// Inside [`REPLACED_DIR`]: what lay in the database's place when an earlier, stopped run had
/// already set the original aside.
const AGAIN_DIR: &str = "again";
/// The files of a database in the order they leave their place: the journals first, so the
/// database itself is missing between two renames only.
const PARTS: [&str; 3] = ["-wal", "-shm", ""];

/// `<data>/update/replaced-database`.
#[must_use]
pub(crate) fn replaced_dir(data: &Path) -> PathBuf {
    update_dir(data).join(REPLACED_DIR)
}

/// The path of the database with `suffix` appended to its name.
fn beside(database: &Path, suffix: &str) -> PathBuf {
    let mut path = database.as_os_str().to_owned();
    path.push(suffix);
    PathBuf::from(path)
}

/// Where the database's file with `suffix` goes inside `folder`.
fn part_in(folder: &Path, database: &Path, suffix: &str) -> PathBuf {
    let live = beside(database, suffix);
    folder.join(live.file_name().unwrap_or_default())
}

fn sync_parent(path: &Path) {
    if let Some(parent) = path.parent() {
        sync_directory(parent);
    }
}

/// Puts the database copy written before the update back in place: the new version was started
/// and may have migrated the database to a schema the old one cannot open. Returns whether a
/// copy was put back. The order (RC-120-91):
///
/// 1. The copy is written beside the database as `<name>.restoring`, synced, and held against
///    the journal's BLAKE3. Whatever fails here - a full disk above all - has moved nothing.
/// 2. The live files go to `<data>/update/replaced-database/`, `-wal` and `-shm` before the
///    database, and the folders are synced: a stale WAL beside the copy would be replayed into
///    it, so its leaving is durable before the copy arrives.
/// 3. The copy is renamed into the place. Only between the last rename of 2 and this one is no
///    database there.
///
/// A step that fails puts the original back. A run after a stop anywhere finishes: it never
/// writes over what an earlier run set aside - a database that appeared in the empty place
/// meanwhile goes to `replaced-database/again/`.
///
/// # Errors
///
/// When the copy is gone or changed, or a step fails.
pub fn restore_database(plan: &Plan) -> Result<bool> {
    let Some(copy) = plan.database_copy.as_ref() else {
        return Ok(false);
    };
    let restoring = beside(&plan.database, ".restoring");
    if let Err(error) = swap_in(plan, copy, &restoring) {
        // A half copy must not keep the disk full.
        let _ = fs::remove_file(&restoring);
        put_original_back(plan);
        return Err(error);
    }
    Ok(true)
}

fn swap_in(plan: &Plan, copy: &Path, restoring: &Path) -> Result<()> {
    let expected = plan
        .database_copy_blake3
        .as_deref()
        .context("the journal names no digest of the database copy")?;
    let database = plan.database.as_path();
    let aside = replaced_dir(&plan.data_dir);
    let original_kept = exists(&part_in(&aside, database, ""));
    // An earlier run stopped after its last rename: nothing is left to do.
    if original_kept
        && !exists(&beside(database, "-wal"))
        && blake3_of(database).is_ok_and(|digest| digest == expected)
    {
        sync_parent(database);
        return Ok(());
    }
    write_checked(copy, restoring, expected)?;
    sync_parent(database);
    fs::create_dir_all(&aside).with_context(|| format!("create {}", aside.display()))?;
    sync_directory(&update_dir(&plan.data_dir));
    // The original is aside and there is a database all the same: another one, kept apart.
    let another = original_kept && exists(database);
    for part in PARTS {
        let live = beside(database, part);
        if !exists(&live) {
            continue;
        }
        let mut kept = part_in(&aside, database, part);
        if another || exists(&kept) {
            let again = aside.join(AGAIN_DIR);
            fs::create_dir_all(&again).with_context(|| format!("create {}", again.display()))?;
            kept = part_in(&again, database, part);
        }
        rename(&live, &kept)?;
    }
    sync_directory(&aside);
    sync_parent(database);
    rename(restoring, database)?;
    sync_parent(database);
    Ok(())
}

/// Copies `copy` to `restoring`, makes it durable and checks what was written.
fn write_checked(copy: &Path, restoring: &Path, expected: &str) -> Result<()> {
    ensure!(
        copy.is_file(),
        "the database copy {} is gone",
        copy.display()
    );
    // A stopped run's half copy, or a link: never written through.
    let _ = fs::remove_file(restoring);
    fs::copy(copy, restoring)
        .with_context(|| format!("copy {} to {}", copy.display(), restoring.display()))?;
    fs::OpenOptions::new()
        .write(true)
        .open(restoring)
        .and_then(|file| file.sync_all())
        .with_context(|| format!("sync {}", restoring.display()))?;
    ensure!(
        blake3_of(restoring)? == expected,
        "the database copy {} is not the one written before the update",
        copy.display()
    );
    Ok(())
}

/// Whether the database is missing from its place while a roll-back's original lies aside: a
/// program that opened it now would create an empty one.
#[must_use]
pub(crate) fn original_is_aside(plan: &Plan) -> bool {
    !exists(&plan.database) && exists(&part_in(&replaced_dir(&plan.data_dir), &plan.database, ""))
}

/// After a failed step of [`restore_database`]: what it set aside goes back, the journals before
/// the database they belong to. With a database in place and the original aside these are two
/// databases, and neither gets the other's journals.
pub(crate) fn put_original_back(plan: &Plan) {
    let database = plan.database.as_path();
    let aside = replaced_dir(&plan.data_dir);
    if exists(database) && exists(&part_in(&aside, database, "")) {
        return;
    }
    for part in PARTS {
        let kept = part_in(&aside, database, part);
        let live = beside(database, part);
        if !exists(&kept) || exists(&live) {
            continue;
        }
        if let Err(error) = rename(&kept, &live) {
            tracing::error!(
                error = format!("{error:#}"),
                "a file of the database stays in update/replaced-database"
            );
            // The database without its journal would lose what the journal holds.
            break;
        }
    }
    sync_parent(database);
}

/// Removes what a finished update leaves beside the program - the staging, the files of a
/// rolled-back version and, after a proven update, `.previous/` - through the trash, and the
/// replaced database and the updater's copy in the data folder. The downloads and the database
/// copies stay for the retention (RC-100-07, `retention.rs`).
pub fn clean_up(journal: &Journal) {
    let install = &journal.plan.install_dir;
    let mut beside_program = vec![journal.staged_dir(), journal.failed_dir()];
    if journal.phase == Phase::Verified {
        beside_program.push(journal.previous_dir());
    }
    for leftover in beside_program {
        if let Err(error) = trash::discard(&leftover, install) {
            tracing::warn!(
                error = format!("{error:#}"),
                "an update leftover stays until a later start"
            );
        }
    }
    let update = update_dir(&journal.plan.data_dir);
    for leftover in [
        replaced_dir(&journal.plan.data_dir),
        update.join(UPDATER_DIR),
    ] {
        if let Err(error) = remove_any(&leftover) {
            tracing::warn!(%error, "an update leftover stays until a later start");
        }
    }
}

#[cfg(test)]
#[path = "steps_tests.rs"]
mod tests;
