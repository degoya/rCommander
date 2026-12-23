//! The archive update case of RC-110-05 (`scripts/perf.sh --cases`): 1 MiB added to a large zip
//! by the queue's archive update job, as F5 into an archive does, against `cp` of the same
//! archive on the same disk. The update writes the whole archive anew beside the old one - every
//! old entry copied raw - and flushes it to disk, so `cp` with a flush of its copy is the floor
//! it is held to (at most 1.5 times its time) and its memory may rise by at most 64 MiB.
//!
//! `perf archive-add <work folder>` takes `<work folder>/big.zip` (made by `scripts/lib/perf.py
//! make-zip`), makes the file `add.bin` of [`ADD_BYTES`] beside it, then prints `archive_add_cp`
//! (`cp --reflink=never` of the archive and a flush of the copy, in ms; the copy is removed
//! again), `archive_add` (the update job from its submission to its end, in ms, the check of the
//! new archive with `archive.verify_after_update` on included, as by default),
//! `archive_add_percent_of_cp`, `archive_add_zip_mib`, `archive_add_entries` (the zip's entries
//! before), and, on Linux, `rss_before_add_kib` (resident before the job),
//! `rss_peak_add_kib` (the peak during the job, taken anew before it) and `rss_rise_add_kib`.
//! The archive must have grown by the added file, else it is an error. `cp` is GNU coreutils'
//! (`--reflink=never`, so a file system that shares blocks still copies them).

use std::{
    error::Error,
    fs::File,
    io::{Read as _, Seek as _, SeekFrom},
    path::Path,
    time::{Duration, Instant},
};

use rc_engine::Engine;
use rc_ops::{JobKind, UpdateSettings};
use rc_process::NoConsoleWindow as _;
use rc_vfs::VfsPath;

use super::{
    archive::{reset_peak, run_job},
    memory_kib,
};

/// The bytes added to the archive.
const ADD_BYTES: usize = 1 << 20;

pub(super) async fn run(dir: &Path) -> Result<(), Box<dyn Error>> {
    let zip = dir.join("big.zip");
    let before = std::fs::metadata(&zip)?.len();
    let entries = zip_entries(&zip)?;
    let add = dir.join("add.bin");
    std::fs::write(&add, noise(ADD_BYTES))?;
    // Nothing of the making still waits to be written while either is timed.
    File::open(&zip)?.sync_all()?;
    let cp = copy_and_flush(&zip, &dir.join("copy.zip"))?;
    println!("archive_add_cp\t{:.1}", ms(cp));
    std::fs::remove_file(dir.join("copy.zip"))?;

    let engine = Engine::open(VfsPath::local(dir), VfsPath::local(dir)).await?;
    let rss_before = memory_kib("VmRSS");
    reset_peak();
    let update = JobKind::ArchiveUpdate {
        archive: VfsPath::local(&zip),
        add: vec![VfsPath::local(&add)],
        under: String::new(),
        remove: Vec::new(),
        stamp: None,
        settings: UpdateSettings::default(),
    };
    let started = Instant::now();
    run_job(&engine, update).await?;
    let took = started.elapsed();
    println!("archive_add\t{:.1}", ms(took));
    let percent = took.as_secs_f64() * 100.0 / cp.as_secs_f64().max(f64::MIN_POSITIVE);
    println!("archive_add_percent_of_cp\t{percent:.0}");
    println!("archive_add_zip_mib\t{}", before >> 20);
    println!("archive_add_entries\t{entries}");
    if let Some(rss) = rss_before {
        println!("rss_before_add_kib\t{rss}");
    }
    if let Some(peak) = memory_kib("VmHWM") {
        println!("rss_peak_add_kib\t{peak}");
        if let Some(rss) = rss_before {
            println!("rss_rise_add_kib\t{}", peak.saturating_sub(rss));
        }
    }
    let after = std::fs::metadata(&zip)?.len();
    if after < before + ADD_BYTES as u64 {
        return Err(
            format!("the archive has {after} bytes after the update, {before} before").into(),
        );
    }
    Ok(())
}

/// `cp --reflink=never` of `from` to `to`, then `to` flushed to disk, as the update flushes its
/// new archive: the time of both.
fn copy_and_flush(from: &Path, to: &Path) -> Result<Duration, Box<dyn Error>> {
    let started = Instant::now();
    let status = std::process::Command::new("cp")
        .arg("--reflink=never")
        .arg(from)
        .arg(to)
        .no_console_window()
        .status()?;
    if !status.success() {
        return Err(format!("cp failed: {status}").into());
    }
    File::open(to)?.sync_all()?;
    Ok(started.elapsed())
}

/// The entry count of the zip `path`, from its end of central directory record; 0 when the
/// record does not hold it (a zip64 archive of 65 535 entries or more keeps it elsewhere).
fn zip_entries(path: &Path) -> std::io::Result<u64> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    // The record is 22 bytes; perf.py writes no comment after it.
    file.seek(SeekFrom::Start(length.saturating_sub(22)))?;
    let mut record = [0_u8; 22];
    file.read_exact(&mut record)?;
    if record[..4] != [0x50, 0x4b, 0x05, 0x06] {
        return Ok(0);
    }
    let count = u16::from_le_bytes([record[10], record[11]]);
    Ok(if count == u16::MAX {
        0
    } else {
        u64::from(count)
    })
}

/// `bytes` bytes that do not compress (xorshift), so the added file costs what a real one does.
fn noise(bytes: usize) -> Vec<u8> {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut out = Vec::with_capacity(bytes + 8);
    while out.len() < bytes {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        out.extend_from_slice(&state.to_le_bytes());
    }
    out.truncate(bytes);
    out
}

fn ms(took: Duration) -> f64 {
    took.as_secs_f64() * 1000.0
}
