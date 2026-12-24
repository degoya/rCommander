//! Packing with a packer plugin (RC-120-40): the archive is written by the plugin and listed again
//! before it gets its name; whatever the plugin does wrong, no archive and no temporary file is
//! left, an archive that was there stays, and a move keeps its sources.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::support::{
    Harness, exists,
    flaky::wait_until,
    jobs_on_tree::{codes, in_tree, serve, whole},
    packer::{Fake, Flaw, Rec, format, stored},
    payload, read,
    slow::Slow,
    write,
};
use rc_ops::{
    Backend, ErrorPolicy, JobKind, JobOptions, JobSpec, JobState, PackFormat, PackSettings,
    ReadGuard, ReadGuards, Written,
};
use rc_vfs::{ArchiveFormat, BackendId, FILE_CHANGED, MemoryFs, Vfs, VfsPath};

fn settings() -> PackSettings {
    PackSettings {
        format: PackFormat::Plugin { format: format() },
        ..PackSettings::default()
    }
}

fn pack(sources: Vec<VfsPath>, target: &Path, settings: PackSettings) -> JobSpec {
    JobSpec {
        kind: JobKind::Pack {
            sources,
            target: VfsPath::local(target),
            settings,
            there: Default::default(),
        },
        options: JobOptions {
            on_error: ErrorPolicy::Cancel,
            ..JobOptions::default()
        },
    }
}

/// The names in `dir`, sorted.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("list")
        .map(|entry| entry.expect("entry").file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// `src/a.txt` and `src/sub/b.txt` in `root`; the folder `src`.
fn tree(root: &Path) -> PathBuf {
    let src = root.join("src");
    fs::create_dir_all(src.join("sub")).expect("mkdir");
    fs::write(src.join("a.txt"), b"alpha").expect("write");
    fs::write(src.join("sub/b.txt"), payload(10_000, 3)).expect("write");
    src
}

/// Two files on a slow backend, as `Memory(7)`: the first takes seconds.
async fn slow_files(harness: &Harness) -> (Slow, Vec<VfsPath>) {
    let slow = Slow {
        fs: MemoryFs::new(),
        rate: 256 * 1024,
    };
    write(&slow.fs, "/first.bin", &payload(1 << 20, 4)).await;
    write(&slow.fs, "/second.bin", b"gone soon").await;
    harness
        .queue
        .register(BackendId::Memory(7), Backend::new(Arc::new(slow.clone())));
    let sources = ["/first.bin", "/second.bin"]
        .map(|name| VfsPath {
            backend: BackendId::Memory(7),
            path: PathBuf::from(name),
        })
        .to_vec();
    (slow, sources)
}

#[tokio::test]
async fn a_plugin_packs_files_and_folders() {
    let root = tempfile::tempdir().expect("tempdir");
    let src = tree(root.path());
    let harness = Harness::start();
    harness.local();
    let fake = Fake::default().install(&harness);
    let archive = root.path().join("out.tst");
    let done = harness
        .run(pack(
            vec![VfsPath::local(&src)],
            &archive,
            PackSettings {
                level: 9,
                ..settings()
            },
        ))
        .await;
    assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    assert_eq!(done.progress.bytes_done, done.progress.bytes_total);
    let recs = stored(&archive);
    let file = |name: &str| recs.iter().find(|rec| rec.name == name && !rec.dir);
    assert_eq!(file("src/a.txt").expect("a.txt").bytes, b"alpha");
    assert_eq!(
        file("src/sub/b.txt").expect("b.txt").bytes,
        payload(10_000, 3)
    );
    assert!(recs.iter().any(|rec| rec.dir && rec.name == "src/sub"));
    assert_eq!(*fake.levels.lock().expect("levels"), [9]);
    assert_eq!(names(root.path()), ["out.tst", "src"]);
}

/// Every flaw a plugin can have: the archive that was there stays byte for byte, a move keeps its
/// sources, nothing else is left.
#[tokio::test]
async fn a_flawed_plugin_costs_nothing() {
    for (flaw, code) in [
        (Flaw::Drops, "verify_failed"),
        (Flaw::Shortens, "verify_failed"),
        (Flaw::Adds, "verify_failed"),
        (Flaw::Corrupts, "verify_failed"),
        (Flaw::Fails, "archive_damaged"),
        (Flaw::Panics, "pack_failed"),
        (Flaw::Bloats, "archive_limit"),
    ] {
        let root = tempfile::tempdir().expect("tempdir");
        let src = tree(root.path());
        let archive = root.path().join("out.tst");
        fs::write(&archive, b"what was there").expect("write");
        let harness = Harness::start();
        harness.local();
        Fake::with(flaw).install(&harness);
        // Files only: the first entry has contents to corrupt.
        let sources = vec![
            VfsPath::local(src.join("a.txt")),
            VfsPath::local(src.join("sub/b.txt")),
        ];
        let moved = PackSettings {
            delete_sources: true,
            overwrite: true,
            ..settings()
        };
        let done = harness.run(pack(sources, &archive, moved)).await;
        assert_eq!(done.state, JobState::Failed, "{flaw:?}");
        assert_eq!(done.failures[0].code, code, "{flaw:?}");
        assert_eq!(
            fs::read(&archive).expect("read"),
            b"what was there",
            "{flaw:?}"
        );
        assert_eq!(names(root.path()), ["out.tst", "src"], "{flaw:?}");
        assert!(src.join("a.txt").is_file(), "{flaw:?}");
        assert!(src.join("sub/b.txt").is_file(), "{flaw:?}");
    }
}

#[tokio::test]
async fn a_move_removes_the_sources_of_a_sound_archive() {
    let root = tempfile::tempdir().expect("tempdir");
    let src = tree(root.path());
    let harness = Harness::start();
    harness.local();
    Fake::default().install(&harness);
    let archive = root.path().join("out.tst");
    let moved = PackSettings {
        delete_sources: true,
        ..settings()
    };
    let done = harness
        .run(pack(vec![VfsPath::local(&src)], &archive, moved))
        .await;
    assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    assert_eq!(names(root.path()), ["out.tst"]);
}

/// RC-130-28: an empty file goes by its version too: one that is written to right before it is
/// removed stays.
#[tokio::test]
async fn an_empty_file_that_changed_stays() {
    for late in [None, Some(b"late".to_vec())] {
        let root = tempfile::tempdir().expect("tempdir");
        let harness = Harness::start();
        harness.local();
        Fake::default().install(&harness);
        let files = serve(&harness, whole());
        write(&files.fs, "/empty.txt", b"").await;
        if late.is_some() {
            files.meanwhile("remove_version", "/empty.txt", late.clone());
        }
        let moved = PackSettings {
            delete_sources: true,
            ..settings()
        };
        let archive = root.path().join("out.tst");
        let source = vec![in_tree("/empty.txt")];
        let done = harness.run(pack(source, &archive, moved)).await;
        assert_eq!(stored(&archive), [Rec::file("empty.txt", b"")]);
        assert!(files.all_happened());
        if late.is_some() {
            assert_eq!(codes(&done), [FILE_CHANGED], "{done:?}");
            assert_eq!(read(&files.fs, "/empty.txt").await, b"late");
        } else {
            assert!(done.failures.is_empty(), "{done:?}");
            assert!(!exists(&files.fs, "/empty.txt").await, "moved");
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancel_stops_the_plugin_and_leaves_nothing() {
    let root = tempfile::tempdir().expect("tempdir");
    let src = tree(root.path());
    let harness = Harness::start();
    harness.local();
    Fake::with(Flaw::Hangs).install(&harness);
    let archive = root.path().join("out.tst");
    let id = harness
        .queue
        .submit(pack(vec![VfsPath::local(&src)], &archive, settings()))
        .expect("accepted")
        .id;
    let dir = root.path().to_path_buf();
    wait_until("the archive is being written", || {
        names(&dir).iter().any(|name| name.ends_with(".rcpart"))
    })
    .await;
    harness.queue.cancel(id).expect("cancelled");
    let done = harness.finish(id).await;
    assert_eq!(done.state, JobState::Cancelled);
    assert_eq!(names(root.path()), ["src"]);
}

/// A file gone by the time it is read fails the archive with that file's error, also where the
/// plugin says all went well.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lost_source_fails_the_archive() {
    for fake in [Fake::default(), Fake::with(Flaw::Hides)] {
        let root = tempfile::tempdir().expect("tempdir");
        let harness = Harness::start();
        harness.local();
        let (slow, sources) = slow_files(&harness).await;
        fake.install(&harness);
        let id = harness
            .queue
            .submit(pack(sources, &root.path().join("out.tst"), settings()))
            .expect("accepted")
            .id;
        let dir = root.path().to_path_buf();
        wait_until("the archive is being written", || !names(&dir).is_empty()).await;
        slow.fs
            .remove_file(Path::new("/second.bin"))
            .await
            .expect("removed");
        let done = harness.finish(id).await;
        assert_eq!(done.state, JobState::Failed);
        assert_eq!(done.failures[0].code, "not_found");
        assert!(names(root.path()).is_empty(), "{:?}", names(root.path()));
    }
}

#[tokio::test]
async fn a_format_nobody_packs_is_refused() {
    let root = tempfile::tempdir().expect("tempdir");
    let src = tree(root.path());
    let harness = Harness::start();
    harness.local();
    let archive = root.path().join("out.tst");
    let spec = || pack(vec![VfsPath::local(&src)], &archive, settings());
    let done = harness.run(spec()).await;
    assert_eq!(done.failures[0].code, "unsupported", "no plugin");
    let mut fake = Fake::default();
    fake.info.pack = false;
    fake.install(&harness);
    let done = harness.run(spec()).await;
    assert_eq!(done.failures[0].code, "packer_feature_missing");
    assert_eq!(names(root.path()), ["src"]);
}

/// RC-130-28: files that the same plugin would have to unpack meanwhile are refused at once, also
/// where an archive of another format lies between.
#[tokio::test]
async fn files_of_the_same_format_are_refused_at_once() {
    let root = tempfile::tempdir().expect("tempdir");
    let harness = Harness::start();
    harness.local();
    Fake::default().install(&harness);
    let own = ArchiveFormat::Plugin { format: format() };
    let direct = VfsPath::archive(VfsPath::local("/from.tst"), own, "/a.txt");
    let inner = VfsPath::archive(VfsPath::local("/from.tst"), own, "/in.zip");
    let nested = VfsPath::archive(inner, ArchiveFormat::Zip, "/a.txt");
    let other = VfsPath::archive(VfsPath::local("/from.zip"), ArchiveFormat::Zip, "/a.txt");
    for source in [&direct, &nested, &other] {
        let files = harness.memory_as(source.backend.clone());
        write(&files, "/a.txt", b"alpha").await;
    }
    let archive = root.path().join("out.tst");
    for source in [direct, nested] {
        let spec = pack(vec![source], &archive, settings());
        let refused = harness.queue.submit(spec).expect_err("refused");
        assert_eq!(refused.code(), "packer_same_format");
    }
    assert!(names(root.path()).is_empty());
    let done = harness.run(pack(vec![other], &archive, settings())).await;
    assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
}

/// Each source in an archive of its own gets the ending the plugin's manifest names.
#[tokio::test]
async fn archives_of_their_own_get_the_plugins_ending() {
    let root = tempfile::tempdir().expect("tempdir");
    let src = tree(root.path());
    let out = root.path().join("out");
    fs::create_dir(&out).expect("mkdir");
    let harness = Harness::start();
    harness.local();
    let mut fake = Fake::default();
    fake.info.extension = "tsx".to_owned();
    fake.install(&harness);
    let own = PackSettings {
        each_own_archive: true,
        ..settings()
    };
    let sources = vec![VfsPath::local(&src), VfsPath::local(src.join("sub"))];
    let done = harness.run(pack(sources, &out, own)).await;
    assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    assert_eq!(names(&out), ["src.tsx", "sub.tsx"]);
}

/// Guards that let a file pass the first time it is judged and refuse it from then on, and
/// refuse writing `kept.*`.
#[derive(Default)]
struct Late {
    seen: Arc<Mutex<HashMap<PathBuf, usize>>>,
    off: AtomicBool,
}

impl ReadGuards for Late {
    fn applies(&self) -> bool {
        !self.off.load(Ordering::SeqCst)
    }

    fn guard(&self, _backend: &BackendId) -> ReadGuard {
        let seen = Arc::clone(&self.seen);
        Arc::new(move |path: &Path| {
            let mut seen = seen.lock().expect("seen");
            let times = seen.entry(path.to_path_buf()).or_default();
            *times += 1;
            (path.ends_with("a.txt") && *times > 1).then_some("a key")
        })
    }

    fn write_guard(&self, _backend: &BackendId, _what: Written) -> Option<ReadGuard> {
        Some(Arc::new(|path: &Path| {
            let stem = path.file_stem()?;
            (stem == "kept").then_some("a protected place")
        }))
    }
}

/// An MCP job's file is judged again as the plugin opens it.
#[tokio::test]
async fn a_file_refused_at_the_last_moment_is_not_packed() {
    let root = tempfile::tempdir().expect("tempdir");
    let src = tree(root.path());
    let harness = Harness::start();
    harness.local();
    Fake::default().install(&harness);
    harness.queue.set_read_guards(Arc::new(Late::default()));
    let done = harness
        .run(pack(
            vec![VfsPath::local(&src)],
            &root.path().join("out.tst"),
            settings(),
        ))
        .await;
    assert_eq!(done.state, JobState::Failed);
    assert_eq!(done.failures[0].code, "sensitive_path");
    assert_eq!(names(root.path()), ["src"]);
}

/// An MCP job writes no archive where the write guard refuses it, whatever the format.
#[tokio::test]
async fn a_protected_target_is_not_written() {
    let root = tempfile::tempdir().expect("tempdir");
    let src = tree(root.path());
    let harness = Harness::start();
    harness.local();
    Fake::default().install(&harness);
    let guards = Arc::new(Late::default());
    harness
        .queue
        .set_read_guards(Arc::clone(&guards) as Arc<dyn ReadGuards>);
    let spec = |settings| {
        pack(
            vec![VfsPath::local(src.join("sub"))],
            &root.path().join("kept.any"),
            settings,
        )
    };
    for settings in [settings(), PackSettings::default()] {
        let done = harness.run(spec(settings)).await;
        assert_eq!(done.state, JobState::Failed);
        assert_eq!(done.failures[0].code, "protected_target");
        assert_eq!(names(root.path()), ["src"]);
    }
    guards.off.store(true, Ordering::SeqCst);
    let done = harness.run(spec(settings())).await;
    assert_eq!(done.state, JobState::Completed, "{:?}", done.failures);
    assert_eq!(
        stored(&root.path().join("kept.any"))
            .iter()
            .filter(|rec| !rec.dir)
            .cloned()
            .collect::<Vec<Rec>>(),
        [Rec::file("sub/b.txt", &payload(10_000, 3))]
    );
}
