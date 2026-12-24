//! Jobs that stand for a comparison (RC-130-26): they delete and replace what was seen, as it was
//! seen, and leave everything else to the person.

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime},
};

use async_trait::async_trait;
use rc_ops::{
    Answer, Backend, ConflictChoice, DEFAULT_LIST, DeleteMode, ErrorPolicy, JobChange, JobKind,
    JobOptions, JobSnapshot, JobSpec, JobState, SeenFiles,
};
use rc_vfs::{BackendId, Entry, MemoryFs, Vfs, VfsPath};

use crate::support::{BinTrash, Harness, exists, mem, read, set_mtime, write};

/// Notes the entry at `path` of `Memory(n)` as it is now.
async fn note(seen: &mut SeenFiles, n: u32, vfs: &MemoryFs, path: &str) {
    let entry = vfs.stat(Path::new(path)).await.expect("there");
    seen.note(
        mem(n, path),
        entry.is_dir_like(),
        entry.size,
        entry.modified,
    );
}

async fn run(
    harness: &Harness,
    kind: JobKind,
    seen: SeenFiles,
    options: JobOptions,
) -> JobSnapshot {
    let spec = JobSpec {
        kind,
        options: JobOptions {
            as_seen: true,
            ..options
        },
    };
    let jobs = harness
        .queue
        .submit_seen(vec![spec], Arc::new(seen), DEFAULT_LIST)
        .expect("accepted");
    harness.finish(jobs[0].id).await
}

fn skipping() -> JobOptions {
    JobOptions {
        on_error: ErrorPolicy::Skip,
        ..JobOptions::default()
    }
}

fn failures(done: &JobSnapshot) -> Vec<(&str, &Path)> {
    done.failures
        .iter()
        .map(|failure| (failure.code.as_str(), failure.path.path.as_path()))
        .collect()
}

const CHANGED: &str = "changed_since_compared";

/// `Memory(1)` with a bin and the folders `/r/known`, `/r/grown`, `/r/edited`, `/r/paired` of one
/// file each, `Memory(2)` empty: the files and what a comparison saw of them.
async fn four_folders(harness: &Harness) -> (MemoryFs, MemoryFs, SeenFiles) {
    let right = MemoryFs::new();
    let trash = Arc::new(BinTrash(right.clone()));
    harness.queue.register(
        BackendId::Memory(1),
        Backend::new(Arc::new(right.clone())).with_trash(Some(trash)),
    );
    let left = harness.memory(2);
    let mut seen = SeenFiles::default();
    for name in ["known", "grown", "edited", "paired"] {
        let (folder, file) = (format!("/r/{name}"), format!("/r/{name}/a.txt"));
        write(&right, &file, b"a").await;
        note(&mut seen, 1, &right, &folder).await;
        note(&mut seen, 1, &right, &file).await;
        let counterpart = mem(2, &format!("/l/{name}"));
        seen.beside(mem(1, &folder), Arc::new(left.clone()), counterpart);
    }
    (right, left, seen)
}

/// Deletes the four folders after a file was added to one, another's edited, and the counterpart of
/// the third appeared: only the untouched one goes.
async fn only_the_known_goes(mode: DeleteMode) {
    let harness = Harness::start();
    let (right, left, seen) = four_folders(&harness).await;
    write(&right, "/r/grown/sub/new.txt", b"new").await;
    write(&right, "/r/edited/a.txt", b"b").await;
    set_mtime(&right, "/r/edited/a.txt", 4_000_000_000).await;
    write(&left, "/l/paired/a.txt", b"a").await;
    let sources = ["known", "grown", "edited", "paired"]
        .map(|name| mem(1, &format!("/r/{name}")))
        .to_vec();
    let kind = JobKind::Delete { sources, mode };
    let done = run(&harness, kind, seen, skipping()).await;
    assert_eq!(done.state, JobState::Completed);
    assert_eq!(
        failures(&done),
        [
            (CHANGED, Path::new("/r/grown")),
            (CHANGED, Path::new("/r/edited")),
            (CHANGED, Path::new("/r/paired")),
        ]
    );
    assert!(!exists(&right, "/r/known").await);
    assert_eq!(read(&right, "/r/grown/a.txt").await, b"a");
    assert_eq!(read(&right, "/r/grown/sub/new.txt").await, b"new");
    assert_eq!(read(&right, "/r/edited/a.txt").await, b"b");
    assert_eq!(read(&right, "/r/paired/a.txt").await, b"a");
}

#[tokio::test]
async fn the_bin_takes_only_a_folder_that_is_as_it_was_seen() {
    only_the_known_goes(DeleteMode::Trash).await;
}

#[tokio::test]
async fn a_permanent_delete_takes_only_a_folder_that_is_as_it_was_seen() {
    only_the_known_goes(DeleteMode::Permanent).await;
}

/// `/src/a.txt` and `/src/b.txt` over the same names in `/dst`, seen, then `/dst/b.txt` replaced
/// by somebody.
async fn two_files(harness: &Harness) -> (MemoryFs, SeenFiles, JobKind) {
    let (from, to) = (harness.memory(1), harness.memory(2));
    let mut seen = SeenFiles::default();
    for name in ["a.txt", "b.txt"] {
        let (source, target) = (format!("/src/{name}"), format!("/dst/{name}"));
        write(&from, &source, b"new").await;
        write(&to, &target, b"old").await;
        note(&mut seen, 1, &from, &source).await;
        note(&mut seen, 2, &to, &target).await;
    }
    write(&to, "/dst/b.txt", b"somebody's").await;
    let kind = JobKind::Copy {
        sources: vec![mem(1, "/src/a.txt"), mem(1, "/src/b.txt")],
        target: mem(2, "/dst"),
    };
    (to, seen, kind)
}

#[tokio::test]
async fn a_copy_asks_before_it_replaces_a_file_that_is_not_the_one_seen() {
    let harness = Harness::start();
    let (to, seen, kind) = two_files(&harness).await;
    harness.on_event(|queue, event| {
        if let JobChange::Question { .. } = &event.change {
            let skip = Answer::Conflict {
                choice: ConflictChoice::Skip,
                for_all: false,
            };
            queue.answer(event.job, skip).expect("a conflict");
        }
    });
    let options = JobOptions {
        on_conflict: Some(ConflictChoice::Overwrite),
        ..JobOptions::default()
    };
    let done = run(&harness, kind, seen, options).await;
    assert_eq!(done.state, JobState::Completed);
    let asked = harness
        .changes(done.id)
        .iter()
        .filter(|change| matches!(change, JobChange::Question { .. }))
        .count();
    assert_eq!(asked, 1, "about the changed one only");
    assert_eq!(read(&to, "/dst/a.txt").await, b"new");
    assert_eq!(read(&to, "/dst/b.txt").await, b"somebody's");
}

#[tokio::test]
async fn a_copy_that_cannot_ask_leaves_a_file_that_is_not_the_one_seen() {
    let harness = Harness::start();
    let (to, seen, kind) = two_files(&harness).await;
    let options = JobOptions {
        on_conflict: Some(ConflictChoice::Overwrite),
        ..skipping()
    };
    let done = run(&harness, kind, seen, options).await;
    let codes: Vec<&str> = failures(&done).iter().map(|(code, _)| *code).collect();
    assert_eq!(codes, [CHANGED]);
    assert_eq!(read(&to, "/dst/a.txt").await, b"new");
    assert_eq!(read(&to, "/dst/b.txt").await, b"somebody's");
}

/// An FTP server whose listing cuts the times to the minute; `lists` are the listings it was asked
/// for.
struct ByTheMinute {
    fs: MemoryFs,
    lists: AtomicUsize,
}

#[async_trait]
impl rc_vfs::testing::Forward for ByTheMinute {
    fn inner(&self) -> &dyn Vfs {
        &self.fs
    }
    async fn list(&self, dir: &Path) -> rc_vfs::Result<Vec<Entry>> {
        self.lists.fetch_add(1, Ordering::SeqCst);
        let mut entries = Vfs::list(&self.fs, dir).await?;
        for entry in &mut entries {
            entry.modified = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(60));
        }
        Ok(entries)
    }
}

/// From one FTP server to another, a file's time alone is finer than the listing the comparison
/// saw. Each side's listing is remembered: a folder's files do not cost one each.
#[tokio::test]
async fn both_sides_are_listed_again_once_for_a_folder() {
    let harness = Harness::start();
    let mut seen = SeenFiles::default();
    let mut sides = Vec::new();
    for (id, folder, content) in [(1, "/src", b"new"), (2, "/dst", b"old")] {
        let backend = BackendId::Ftp { connection_id: id };
        let fs = MemoryFs::new();
        for n in 0..6 {
            let path = format!("{folder}/{n}.txt");
            write(&fs, &path, content).await;
            set_mtime(&fs, &path, 90).await;
            let place = VfsPath {
                backend: backend.clone(),
                path: path.into(),
            };
            let listed = SystemTime::UNIX_EPOCH + Duration::from_secs(60);
            seen.note(place, false, 3, Some(listed));
        }
        let server = Arc::new(ByTheMinute {
            fs,
            lists: AtomicUsize::new(0),
        });
        let vfs = Arc::clone(&server) as Arc<dyn Vfs>;
        harness.queue.register(backend.clone(), Backend::new(vfs));
        sides.push((backend, server));
    }
    let place = |side: usize, path: &str| VfsPath {
        backend: sides[side].0.clone(),
        path: path.into(),
    };
    let kind = JobKind::Copy {
        sources: (0..6).map(|n| place(0, &format!("/src/{n}.txt"))).collect(),
        target: place(1, "/dst"),
    };
    let options = JobOptions {
        on_conflict: Some(ConflictChoice::Overwrite),
        ..skipping()
    };
    let done = run(&harness, kind, seen, options).await;
    assert_eq!(done.state, JobState::Completed);
    assert!(done.failures.is_empty(), "{:?}", done.failures);
    for n in 0..6 {
        let copied = read(&sides[1].1.fs, &format!("/dst/{n}.txt")).await;
        assert_eq!(copied, b"new");
    }
    for (backend, server) in &sides {
        let lists = server.lists.load(Ordering::SeqCst);
        assert!((1..=2).contains(&lists), "{backend:?}: {lists} listings");
    }
}
