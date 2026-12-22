//! The case of RC-110-65 (`scripts/perf.sh --copy`): a copy from disk to disk through the
//! operating system's own call against the stream it replaced, each a copy job of the engine's
//! queue as F5 runs it - one large file, and many files just above the size from which a file
//! takes the system's copy (`rc-ops` `SYSTEM_COPY_MIN`, 1 MiB; a smaller file streams either way).
//!
//! `perf system-copy <work folder> <MiB> <files>` makes `big.bin` of `<MiB>` MiB and `many/` of
//! `<files>` files of [`MANY_FILE_MIB`] MiB there (kept for the next run), then copies each twice
//! into a new folder beside them: once with the queue's local backend streaming (its system copy
//! refused, so the queue streams as it does for a job that verifies, without the verification's
//! read-back), once with the system's copy (`copy_file_range` on Linux, `CopyFileExW` on
//! Windows). Each copy is timed to the job's end and again after every copied file was flushed
//! to the disk (`fsync`), so the page cache does not count as the disk. The sources are flushed
//! before and lie in the page cache (just written or read), as a file copied a second time does.
//!
//! It prints per payload `one` and `many` and way `stream` and `system`: `copy_<payload>_<way>`
//! and `copy_<payload>_<way>_flushed` in ms, `copy_<payload>_<way>_mb_s` (MB of 10^6 bytes a
//! second, to the flush), and `copy_<payload>_system_files`, the files the system's copy took -
//! fewer than the payload's files means it fell back to the stream. Then `copy_one_mib`,
//! `copy_many_files` and `copy_many_mib`. A job that does not complete is an error.

use std::{
    error::Error,
    fs::File,
    io::Write as _,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use rc_engine::Engine;
use rc_ops::{Backend, JobKind};
use rc_vfs::{
    BackendId, CopyWatch, LocalFs, ReadStream, Vfs, VfsError, VfsPath, WriteMode, WriteStream,
};

use super::archive::run_job;

/// The size of each file of the many, in MiB: above the system copy's 1 MiB.
const MANY_FILE_MIB: u64 = 2;

/// The block the files are written in.
const BLOCK: usize = 4 << 20;

/// The local disk with the system's copy on or refused, counting the files it copied.
struct Way {
    local: LocalFs,
    system: bool,
    copied: AtomicUsize,
}

#[async_trait]
impl rc_vfs::testing::Forward for Way {
    fn inner(&self) -> &dyn Vfs {
        &self.local
    }

    // The local disk's own calls, so the stream is the stream the queue runs on it.
    async fn open_read_at(&self, path: &Path, offset: u64) -> rc_vfs::Result<ReadStream> {
        Vfs::open_read_at(&self.local, path, offset).await
    }

    async fn open_write_sized(
        &self,
        path: &Path,
        mode: WriteMode,
        size: u64,
    ) -> rc_vfs::Result<WriteStream> {
        Vfs::open_write_sized(&self.local, path, mode, size).await
    }

    async fn rename_replacing(&self, from: &Path, to: &Path) -> rc_vfs::Result<()> {
        Vfs::rename_replacing(&self.local, from, to).await
    }

    async fn copy_file(
        &self,
        from: &Path,
        to: &Path,
        watch: Arc<CopyWatch>,
    ) -> rc_vfs::Result<u64> {
        if !self.system {
            return Err(VfsError::Unsupported {
                path: from.to_path_buf(),
                operation: "copying through the operating system (the stream is measured)",
            });
        }
        let copied = Vfs::copy_file(&self.local, from, to, watch).await?;
        self.copied.fetch_add(1, Ordering::Relaxed);
        Ok(copied)
    }
}

pub(super) async fn run(dir: &Path, mib: u64, files: usize) -> Result<(), Box<dyn Error>> {
    std::fs::create_dir_all(dir)?;
    let big = dir.join("big.bin");
    make_file(&big, mib << 20, 0)?;
    let many = dir.join("many");
    std::fs::create_dir_all(&many)?;
    for index in 0..files {
        make_file(
            &many.join(format!("m{index:05}.bin")),
            MANY_FILE_MIB << 20,
            index as u64 + 1,
        )?;
    }
    let engine = Engine::open(VfsPath::local(dir), VfsPath::local(dir)).await?;
    for (payload, source, count, bytes) in [
        ("one", &big, 1, mib << 20),
        ("many", &many, files, files as u64 * (MANY_FILE_MIB << 20)),
    ] {
        for system in [false, true] {
            let way = Arc::new(Way {
                local: LocalFs::new(),
                system,
                copied: AtomicUsize::new(0),
            });
            engine.ops().register(
                BackendId::Local,
                Backend::new(Arc::clone(&way) as Arc<dyn Vfs>),
            );
            let name = if system { "system" } else { "stream" };
            let target = dir.join(format!("out-{payload}-{name}"));
            if target.exists() {
                std::fs::remove_dir_all(&target)?;
            }
            std::fs::create_dir_all(&target)?;
            let started = Instant::now();
            let copy = JobKind::Copy {
                sources: vec![VfsPath::local(source)],
                target: VfsPath::local(&target),
            };
            run_job(&engine, copy).await?;
            let job = started.elapsed();
            flush_all(&target)?;
            let flushed = started.elapsed();
            println!("copy_{payload}_{name}\t{:.1}", ms(job));
            println!("copy_{payload}_{name}_flushed\t{:.1}", ms(flushed));
            let rate = bytes as f64 / flushed.as_secs_f64().max(f64::MIN_POSITIVE) / 1e6;
            println!("copy_{payload}_{name}_mb_s\t{rate:.1}");
            if system {
                let took = way.copied.load(Ordering::Relaxed);
                println!("copy_{payload}_system_files\t{took}");
                if took < count {
                    eprintln!(
                        "system-copy: {payload}: {took} of {count} files took the system's copy"
                    );
                }
            }
            std::fs::remove_dir_all(&target)?;
        }
    }
    println!("copy_one_mib\t{mib}");
    println!("copy_many_files\t{files}");
    println!("copy_many_mib\t{}", files as u64 * MANY_FILE_MIB);
    Ok(())
}

/// Writes `path` of `bytes` bytes, different blocks of noise, unless it is there at that size;
/// flushed either way, so no write-back runs while a copy is timed.
pub(super) fn make_file(path: &Path, bytes: u64, seed: u64) -> std::io::Result<()> {
    if std::fs::metadata(path).is_ok_and(|meta| meta.len() == bytes) {
        return File::open(path)?.sync_all();
    }
    let mut file = File::create(path)?;
    let mut state = 0x9e37_79b9_7f4a_7c15_u64 ^ seed.wrapping_mul(0x2545_f491_4f6c_dd1d);
    let mut block = vec![0_u8; BLOCK];
    let mut left = bytes;
    while left > 0 {
        for chunk in block.as_chunks_mut::<8>().0 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            *chunk = state.to_le_bytes();
        }
        // At most one block, so it fits a usize.
        let take = left.min(BLOCK as u64);
        file.write_all(&block[..take as usize])?;
        left -= take;
    }
    file.sync_all()
}

/// Flushes every file below `root` to the disk.
fn flush_all(root: &Path) -> std::io::Result<()> {
    let mut folders: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                folders.push(entry.path());
            } else {
                File::open(entry.path())?.sync_all()?;
            }
        }
    }
    Ok(())
}

fn ms(took: Duration) -> f64 {
    took.as_secs_f64() * 1000.0
}
