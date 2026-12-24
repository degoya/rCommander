//! "Move to archive" removes only what went into the archive (RC-130-22): a source changed since
//! stays and is listed, the others go - for a new archive and for one that is added to, and on
//! backends whose times say little.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use crate::support::{Harness, exists, mem, read, set_mtime, write};
use rc_ops::{
    Backend, JobKind, JobOptions, JobSnapshot, JobSpec, JobState, PackSettings, UpdateSettings,
};
use rc_vfs::{BackendId, Entry, MemoryFs, ReadStream, Vfs, VfsPath, unix_seconds};

/// The time of every source, on no full minute.
const PACKED: u64 = 1_700_000_047;

/// What a listing tells of the times.
#[derive(Clone, Copy, PartialEq)]
enum Times {
    Exact,
    /// None, and neither does a look at one file.
    Unknown,
    /// Whole minutes in a time zone two hours ahead, as an FTP server's `LIST`.
    Minutes,
}

/// A backend on which another program rewrites `/src/a.txt` with these bytes and this time once it
/// was opened to be packed: the bytes read are the old ones.
struct Rewritten {
    fs: MemoryFs,
    times: Times,
    with: Option<(&'static [u8], u64)>,
}

#[async_trait::async_trait]
impl rc_vfs::testing::Forward for Rewritten {
    fn inner(&self) -> &dyn Vfs {
        &self.fs
    }
    async fn list(&self, dir: &Path) -> rc_vfs::Result<Vec<Entry>> {
        let mut entries = self.fs.list(dir).await?;
        for entry in &mut entries {
            entry.modified = match self.times {
                Times::Exact => entry.modified,
                Times::Unknown => None,
                Times::Minutes => entry.modified.and_then(unix_seconds).map(|secs| {
                    SystemTime::UNIX_EPOCH + Duration::from_secs(secs - secs % 60 + 7200)
                }),
            };
        }
        Ok(entries)
    }
    async fn stat(&self, path: &Path) -> rc_vfs::Result<Entry> {
        let mut entry = self.fs.stat(path).await?;
        if self.times == Times::Unknown {
            entry.modified = None;
        }
        Ok(entry)
    }
    async fn open_read(&self, path: &Path) -> rc_vfs::Result<ReadStream> {
        let stream = self.fs.open_read(path).await?;
        if path == Path::new("/src/a.txt")
            && let Some((bytes, time)) = self.with
        {
            write(&self.fs, "/src/a.txt", bytes).await;
            set_mtime(&self.fs, "/src/a.txt", time).await;
        }
        Ok(stream)
    }
}

/// `/src/a.txt` and `/src/b.txt` behind a [`Rewritten`] registered as `id`.
async fn sources(
    harness: &Harness,
    id: BackendId,
    times: Times,
    with: Option<(&'static [u8], u64)>,
) -> MemoryFs {
    let fs = MemoryFs::new();
    for path in ["/src/a.txt", "/src/b.txt"] {
        write(&fs, path, b"alpha").await;
        set_mtime(&fs, path, PACKED).await;
    }
    let backend = Rewritten {
        fs: fs.clone(),
        times,
        with,
    };
    harness.queue.register(id, Backend::new(Arc::new(backend)));
    fs
}

/// Moves `sources` into `target`; a question would keep the job from ending.
async fn pack_away(
    harness: &Harness,
    sources: Vec<VfsPath>,
    target: PathBuf,
    settings: PackSettings,
) -> JobSnapshot {
    let settings = PackSettings {
        delete_sources: true,
        ..settings
    };
    let kind = JobKind::Pack {
        sources,
        target: VfsPath::local(target),
        settings,
        there: Default::default(),
    };
    let options = JobOptions::default();
    let done = harness.run(JobSpec { kind, options }).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    done
}

/// `a.txt` stays with `bytes` and is the one failure, `b.txt` went.
async fn assert_kept(done: &JobSnapshot, fs: &MemoryFs, bytes: &[u8]) {
    let failed: Vec<(&str, &Path)> = done
        .failures
        .iter()
        .map(|failure| (failure.code.as_str(), failure.path.path.as_path()))
        .collect();
    assert_eq!(failed, [("source_changed", Path::new("/src/a.txt"))]);
    assert_eq!(read(fs, "/src/a.txt").await, bytes);
    assert!(!exists(fs, "/src/b.txt").await, "as it was packed");
}

/// Of the same size with another time, and longer.
const CHANGES: [(&[u8], u64); 2] = [(b"ALPHA", PACKED + 1), (b"alpha and more", PACKED)];

#[tokio::test]
async fn a_source_changed_after_it_was_packed_stays() {
    for change in CHANGES {
        let folder = tempfile::tempdir().expect("tempdir");
        let harness = Harness::start();
        harness.local();
        let fs = sources(&harness, BackendId::Memory(1), Times::Exact, Some(change)).await;
        let target = folder.path().join("moved.zip");
        let from = vec![mem(1, "/src")];
        let done = pack_away(&harness, from, target, PackSettings::default()).await;
        assert_kept(&done, &fs, change.0).await;
    }
}

#[tokio::test]
async fn a_source_changed_after_it_was_added_stays() {
    for change in CHANGES {
        let folder = tempfile::tempdir().expect("tempdir");
        let harness = Harness::start();
        harness.local();
        let seed = harness.memory(2);
        write(&seed, "/seed.txt", b"seed").await;
        let archive = folder.path().join("a.zip");
        let from = vec![mem(2, "/seed.txt")];
        pack_away(&harness, from, archive.clone(), PackSettings::default()).await;

        let fs = sources(&harness, BackendId::Memory(1), Times::Exact, Some(change)).await;
        let kind = JobKind::ArchiveUpdate {
            archive: VfsPath::local(&archive),
            add: vec![mem(1, "/src")],
            under: String::new(),
            remove: Vec::new(),
            stamp: None,
            settings: UpdateSettings {
                delete_sources: true,
                ..UpdateSettings::default()
            },
        };
        let options = JobOptions::default();
        let done = harness.run(JobSpec { kind, options }).await;
        assert_eq!(done.state, JobState::Completed, "{done:?}");
        assert_kept(&done, &fs, change.0).await;
    }
}

#[tokio::test]
async fn a_changed_source_with_an_archive_of_its_own_stays() {
    for change in CHANGES {
        let folder = tempfile::tempdir().expect("tempdir");
        let harness = Harness::start();
        harness.local();
        let fs = sources(&harness, BackendId::Memory(1), Times::Exact, Some(change)).await;
        let settings = PackSettings {
            each_own_archive: true,
            ..PackSettings::default()
        };
        let from = vec![mem(1, "/src/a.txt"), mem(1, "/src/b.txt")];
        let done = pack_away(&harness, from, folder.path().to_path_buf(), settings).await;
        assert_kept(&done, &fs, change.0).await;
    }
}

/// Without times the size decides: an unchanged folder goes whole, a longer file stays.
#[tokio::test]
async fn sources_without_a_time_go_by_their_size() {
    let longer: (&[u8], u64) = (b"alpha and more", PACKED);
    for change in [None, Some(longer)] {
        let folder = tempfile::tempdir().expect("tempdir");
        let harness = Harness::start();
        harness.local();
        let fs = sources(&harness, BackendId::Memory(1), Times::Unknown, change).await;
        let target = folder.path().join("moved.zip");
        let from = vec![mem(1, "/src")];
        let done = pack_away(&harness, from, target, PackSettings::default()).await;
        match change {
            Some((bytes, _)) => assert_kept(&done, &fs, bytes).await,
            None => {
                assert!(done.failures.is_empty(), "{done:?}");
                assert!(!exists(&fs, "/src").await, "moved whole");
            }
        }
    }
}

/// A server that lists minutes in its own time zone and answers seconds for one file: what did not
/// change goes, what did stays.
#[tokio::test]
async fn a_servers_coarse_listing_is_held_against_a_new_one() {
    let later: (&[u8], u64) = (b"ALPHA", PACKED + 60);
    for change in [None, Some(later)] {
        let folder = tempfile::tempdir().expect("tempdir");
        let harness = Harness::start();
        harness.local();
        let server = BackendId::Ftp { connection_id: 1 };
        let fs = sources(&harness, server.clone(), Times::Minutes, change).await;
        let target = folder.path().join("moved.zip");
        let from = vec![VfsPath {
            backend: server,
            path: PathBuf::from("/src"),
        }];
        let done = pack_away(&harness, from, target, PackSettings::default()).await;
        match change {
            Some((bytes, _)) => assert_kept(&done, &fs, bytes).await,
            None => {
                assert!(done.failures.is_empty(), "{done:?}");
                assert!(!exists(&fs, "/src").await, "moved whole");
            }
        }
    }
}

/// A backend on which `/src/b.txt` gets longer as `/src/a.txt` is removed.
struct LongerMeanwhile(Rewritten);

#[async_trait::async_trait]
impl rc_vfs::testing::Forward for LongerMeanwhile {
    fn inner(&self) -> &dyn Vfs {
        &self.0
    }
    async fn remove_file(&self, path: &Path) -> rc_vfs::Result<()> {
        self.0.fs.remove_file(path).await?;
        if path == Path::new("/src/a.txt") {
            write(&self.0.fs, "/src/b.txt", b"alpha and more").await;
        }
        Ok(())
    }
}

/// The new listing is read once for the folder, for its first file: one that gets longer after
/// that stays all the same.
#[tokio::test]
async fn a_file_that_grew_after_the_new_listing_stays() {
    let folder = tempfile::tempdir().expect("tempdir");
    let harness = Harness::start();
    harness.local();
    let server = BackendId::Ftp { connection_id: 1 };
    let fs = sources(&harness, server.clone(), Times::Minutes, None).await;
    let backend = LongerMeanwhile(Rewritten {
        fs: fs.clone(),
        times: Times::Minutes,
        with: None,
    });
    harness
        .queue
        .register(server.clone(), Backend::new(Arc::new(backend)));
    let target = folder.path().join("moved.zip");
    let from = vec![VfsPath {
        backend: server,
        path: PathBuf::from("/src"),
    }];
    let done = pack_away(&harness, from, target, PackSettings::default()).await;
    assert_eq!(done.failures.len(), 1, "{done:?}");
    assert_eq!(done.failures[0].code, "source_changed");
    assert_eq!(done.failures[0].path.path, Path::new("/src/b.txt"));
    assert_eq!(read(&fs, "/src/b.txt").await, b"alpha and more");
    assert!(!exists(&fs, "/src/a.txt").await, "as it was packed");
}

/// A link goes with the file it leads to, which is removed before it: stored as a link and packed
/// as that file.
#[cfg(unix)]
#[tokio::test]
async fn a_link_goes_after_its_target() {
    for store_links in [true, false] {
        let folder = tempfile::tempdir().expect("tempdir");
        let src = folder.path().join("src");
        std::fs::create_dir(&src).expect("mkdir");
        std::fs::write(src.join("a.txt"), b"alpha").expect("write");
        std::os::unix::fs::symlink("a.txt", src.join("link")).expect("link");
        let harness = Harness::start();
        harness.local();
        let settings = PackSettings {
            store_links,
            ..PackSettings::default()
        };
        let target = folder.path().join("moved.zip");
        let from = vec![VfsPath::local(&src)];
        let done = pack_away(&harness, from, target, settings).await;
        assert!(done.failures.is_empty(), "{done:?}");
        assert!(!src.exists(), "moved whole");
    }
}
