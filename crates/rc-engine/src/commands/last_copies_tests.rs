//! A delete out of a duplicate result, through the engine's own commands: what stays decides
//! whether it runs at once or is refused with `last_copies` (RC-130-53). The looks a real disk
//! cannot show - an answer that never comes, a server's times - go through [`Check`] itself.

use std::{fs, sync::OnceLock};

use async_trait::async_trait;
use rc_ops::{DeleteMode, ErrorPolicy, JobOptions, JobState, PackSettings};
use rc_vfs::MemoryFs;
use tempfile::TempDir;

use super::*;
use crate::test_support::{self, expect_jobs};
use crate::{Command, DeleteRequest, Outcome, read_guard::as_mcp};

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

/// Writes `text` into `name` with the time `seconds`.
fn write(root: &TempDir, name: &str, text: &str, seconds: u64) {
    let path = root.path().join(name);
    fs::write(&path, text).expect("write");
    fs::File::options()
        .write(true)
        .open(path)
        .expect("open")
        .set_modified(at(seconds))
        .expect("time");
}

/// Two groups: `a/one.txt` with `b/one.txt`, and `a/two.txt` with `b/two.txt`; `alone.txt` is in
/// none.
fn tree() -> TempDir {
    let root = test_support::tree(&[("a/", ""), ("b/", "")]);
    for (name, text) in [
        ("a/one.txt", "1"),
        ("b/one.txt", "1"),
        ("a/two.txt", "22"),
        ("b/two.txt", "22"),
        ("alone.txt", "333"),
    ] {
        write(&root, name, text, 1000);
    }
    root
}

fn full(root: &TempDir, name: &str) -> String {
    root.path().join(name).display().to_string()
}

fn seen(size: u64, seconds: u64) -> SeenCopy {
    SeenCopy {
        size,
        modified: Some(at(seconds)),
    }
}

/// Feeds the left panel the files `names` with their `groups`, and waits until it lists them.
async fn feed(
    engine: &Engine,
    root: &TempDir,
    names: &[&str],
    groups: Vec<u32>,
    seen: Vec<SeenCopy>,
) {
    engine
        .dispatch(Command::FeedPaths {
            panel: Some(PanelId::Left),
            root: None,
            paths: names.iter().map(|name| full(root, name)).collect(),
            groups,
            seen,
        })
        .await
        .expect("feed");
    settled(engine).await;
}

async fn settled(engine: &Engine) {
    for _ in 0..500 {
        let state = engine.panel(PanelId::Left);
        if state.flat.is_some_and(|flat| !flat.loading) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the flat view did not finish");
}

/// The two groups fed as the find-files window feeds them.
async fn fed(root: &TempDir) -> Engine {
    let engine = test_support::headless(root.path()).await;
    let names = ["a/one.txt", "b/one.txt", "a/two.txt", "b/two.txt"];
    let found = vec![seen(1, 1000), seen(1, 1000), seen(2, 1000), seen(2, 1000)];
    feed(&engine, root, &names, vec![0, 0, 1, 1], found).await;
    engine
}

fn delete(root: &TempDir, names: &[&str], delete_last_copies: bool) -> Command {
    Command::OpsDelete(DeleteRequest {
        panel: Some(PanelId::Left),
        sources: names.iter().map(|name| full(root, name)).collect(),
        mode: DeleteMode::Permanent,
        on_error: ErrorPolicy::Skip,
        queue: None,
        delete_last_copies,
    })
}

/// `command` runs, and its jobs with it.
async fn runs(engine: &Engine, command: Command) {
    for job in expect_jobs(engine.dispatch(command).await.expect("submitted")) {
        let done = tokio::time::timeout(Duration::from_secs(20), engine.ops().wait(job.id))
            .await
            .expect("in time")
            .expect("known");
        assert_eq!(done.state, JobState::Completed, "{done:?}");
    }
}

/// `command` is refused, with nothing submitted: how many groups, and the names.
async fn refused(engine: &Engine, command: Command) -> (usize, Vec<String>) {
    let before = engine.ops().jobs().len();
    let answer = engine.dispatch(command).await;
    assert_eq!(engine.ops().jobs().len(), before, "nothing submitted");
    lost_in(answer)
}

fn lost_in(answer: Result<Outcome, EngineError>) -> (usize, Vec<String>) {
    match answer {
        Err(error @ EngineError::LastCopies { .. }) => {
            assert_eq!(error.code(), "last_copies");
            let EngineError::LastCopies { groups, names } = error else {
                unreachable!("matched above");
            };
            (groups, names)
        }
        other => panic!("expected last_copies: {other:?}"),
    }
}

fn rel(folder: &str, name: &str) -> String {
    Path::new(folder).join(name).display().to_string()
}

#[tokio::test]
async fn with_an_untouched_copy_left_the_delete_runs_at_once() {
    let root = tree();
    let engine = fed(&root).await;
    runs(&engine, delete(&root, &["a/one.txt", "b/two.txt"], false)).await;
    assert!(!root.path().join("a/one.txt").exists());
    assert!(root.path().join("b/one.txt").exists());
}

#[tokio::test]
async fn a_copy_that_changed_is_no_copy() {
    // Another size, another time, gone, and a folder in its place.
    for change in ["size", "time", "gone", "folder"] {
        let root = tree();
        let engine = fed(&root).await;
        let left = root.path().join("b/one.txt");
        match change {
            "size" => write(&root, "b/one.txt", "other", 1000),
            "time" => write(&root, "b/one.txt", "2", 1007),
            "gone" => fs::remove_file(&left).expect("remove"),
            _ => {
                fs::remove_file(&left).expect("remove");
                fs::create_dir(&left).expect("mkdir");
            }
        }
        let lost = refused(&engine, delete(&root, &["a/one.txt", "a/two.txt"], false)).await;
        assert_eq!(lost, (1, vec![rel("a", "one.txt")]), "{change}");
        assert!(root.path().join("a/one.txt").exists(), "{change}");
        assert!(root.path().join("a/two.txt").exists(), "{change}");
    }
}

#[tokio::test]
async fn a_whole_group_goes_only_when_it_is_said_so() {
    let root = tree();
    let engine = fed(&root).await;
    let all = ["a/one.txt", "b/one.txt", "a/two.txt", "b/two.txt"];
    let lost = refused(&engine, delete(&root, &all, false)).await;
    assert_eq!(lost, (2, vec![rel("a", "one.txt"), rel("a", "two.txt")]));
    runs(&engine, delete(&root, &all, true)).await;
    assert!(!root.path().join("b/two.txt").exists());
}

/// The panel read again shows the copy as it is now; what the search compared still counts. The
/// same for a result fed without sizes and times, as the panel first read it.
#[tokio::test]
async fn a_refresh_does_not_make_a_changed_copy_the_known_one() {
    let names = ["a/one.txt", "b/one.txt"];
    for found in [vec![seen(1, 1000), seen(1, 1000)], Vec::new()] {
        let root = tree();
        let engine = test_support::headless(root.path()).await;
        feed(&engine, &root, &names, vec![0, 0], found).await;
        write(&root, "b/one.txt", "changed", 2000);
        engine
            .dispatch(Command::Reread {
                panel: Some(PanelId::Left),
            })
            .await
            .expect("refresh");
        settled(&engine).await;
        let lost = refused(&engine, delete(&root, &["a/one.txt"], false)).await;
        assert_eq!(lost.0, 1);
    }
}

/// A copy replaced between the search and the feed is not the one that was compared.
#[tokio::test]
async fn what_the_search_saw_counts_not_what_the_panel_found() {
    let root = tree();
    let engine = test_support::headless(root.path()).await;
    let names = ["a/one.txt", "b/one.txt"];
    let found = vec![seen(1, 1000), seen(1, 500)];
    feed(&engine, &root, &names, vec![0, 0], found).await;
    assert_eq!(
        refused(&engine, delete(&root, &["a/one.txt"], false))
            .await
            .0,
        1
    );
}

/// The copy that would stay lies below a folder that goes too, or is spelled another way.
#[tokio::test]
async fn a_folder_and_another_spelling_take_the_copy_with_them() {
    let root = tree();
    let engine = fed(&root).await;
    for with in ["b", "b/../b/one.txt", "./b/one.txt"] {
        let lost = refused(&engine, delete(&root, &["a/one.txt", with], false)).await;
        assert!(lost.0 >= 1, "{with}");
    }
}

/// A delete that still waits takes its files: the next one does not count on them.
#[tokio::test]
async fn a_copy_in_a_waiting_delete_does_not_stay() {
    let root = tree();
    let engine = fed(&root).await;
    engine
        .ops()
        .pause_list(crate::DEFAULT_LIST)
        .expect("stopped");
    let waiting = Command::OpsDelete(DeleteRequest {
        panel: Some(PanelId::Left),
        sources: vec![full(&root, "a/one.txt")],
        mode: DeleteMode::Permanent,
        on_error: ErrorPolicy::Skip,
        queue: Some(crate::DEFAULT_LIST),
        delete_last_copies: false,
    });
    engine.dispatch(waiting).await.expect("waits");
    let lost = refused(&engine, delete(&root, &["b/one.txt"], false)).await;
    assert_eq!(lost, (1, vec![rel("b", "one.txt")]));
}

#[cfg(unix)]
#[tokio::test]
async fn another_name_of_the_same_file_is_no_copy() {
    // A hard link.
    let root = tree();
    let engine = fed(&root).await;
    let (gone, link) = (root.path().join("a/one.txt"), root.path().join("b/one.txt"));
    fs::remove_file(&link).expect("remove");
    fs::hard_link(&gone, &link).expect("link");
    assert_eq!(
        refused(&engine, delete(&root, &["a/one.txt"], false))
            .await
            .0,
        1
    );

    // The same folder reached through a link.
    let root = tree();
    std::os::unix::fs::symlink(root.path().join("a"), root.path().join("c")).expect("link");
    let engine = test_support::headless(root.path()).await;
    let names = ["a/one.txt", "c/one.txt"];
    feed(&engine, &root, &names, vec![0, 0], Vec::new()).await;
    assert_eq!(
        refused(&engine, delete(&root, &["a/one.txt"], false))
            .await
            .0,
        1
    );
}

/// Files outside the groups, and a panel that shows a folder, are deleted as ever.
#[tokio::test]
async fn files_in_no_group_are_not_asked_about() {
    let root = tree();
    let engine = fed(&root).await;
    runs(&engine, delete(&root, &["alone.txt"], false)).await;
    let engine = test_support::headless(root.path()).await;
    runs(&engine, delete(&root, &["a/one.txt", "b/one.txt"], false)).await;
    assert!(!root.path().join("b/one.txt").exists());
}

/// An agent names the other panel, or another folder: the shown result counts all the same.
#[tokio::test]
async fn an_agent_does_not_pass_the_result_by_with_the_other_panel() {
    let root = tree();
    let engine = fed(&root).await;
    let sources = [full(&root, "a/one.txt"), full(&root, "b/one.txt")];
    let how = (DeleteMode::Permanent, ErrorPolicy::Skip);
    let answer = as_mcp(engine.ops_delete(Some(PanelId::Right), &sources, how, None, false)).await;
    assert_eq!(lost_in(answer).0, 1);
    assert!(engine.ops().jobs().is_empty());
}

/// F8 inside an archive goes by `archive.delete`.
#[tokio::test]
async fn entries_of_an_archive_are_held_to_the_same() {
    let root = tree();
    let engine = test_support::headless(root.path()).await;
    let pack = Command::ArchivePack {
        panel: Some(PanelId::Left),
        sources: vec![full(&root, "a"), full(&root, "b")],
        target: Some(full(&root, "box.zip")),
        settings: PackSettings::default(),
        options: JobOptions::default(),
    };
    let job = test_support::expect_job(engine.dispatch(pack).await.expect("queued"));
    let packed = engine.ops().wait(job.id).await.expect("known");
    assert_eq!(packed.state, JobState::Completed, "{packed:?}");
    engine
        .dispatch(Command::Navigate {
            panel: Some(PanelId::Left),
            path: full(&root, "box.zip"),
        })
        .await
        .expect("into the archive");
    engine
        .dispatch(Command::FeedPaths {
            panel: Some(PanelId::Left),
            root: None,
            paths: vec!["/a/one.txt".into(), "/b/one.txt".into()],
            groups: vec![0, 0],
            seen: Vec::new(),
        })
        .await
        .expect("feed");
    settled(&engine).await;
    let delete = |names: &[&str], delete_last_copies| Command::ArchiveDelete {
        panel: Some(PanelId::Left),
        entries: names.iter().map(|name| (*name).to_owned()).collect(),
        options: JobOptions::default(),
        delete_last_copies,
    };
    let both = ["/a/one.txt", "/b/one.txt"];
    assert_eq!(refused(&engine, delete(&both, false)).await.0, 1);
    engine
        .dispatch(delete(&["/a/one.txt"], false))
        .await
        .expect("one stays");
}

/// The disk of a test on which every question about `path` stays without an answer.
struct Silent {
    inner: MemoryFs,
    asked: std::sync::atomic::AtomicUsize,
}

#[async_trait]
impl rc_vfs::testing::Forward for Silent {
    fn inner(&self) -> &dyn Vfs {
        &self.inner
    }

    async fn stat(&self, _path: &Path) -> rc_vfs::Result<Entry> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        std::future::pending().await
    }
}

/// A result of `groups` groups of two files each, `/<group>a` and `/<group>b`.
fn plan(groups: u32) -> Arc<FlatPlan> {
    let mut plan = FlatPlan::default();
    for group in 0..groups {
        for copy in ["a", "b"] {
            plan.stat.push(format!("/{group}{copy}").into());
            plan.groups.push(group);
            plan.seen.push(OnceLock::from(seen(1, 1000)));
        }
    }
    Arc::new(plan)
}

/// What never answers is no copy, and is waited for once, not once for each group.
#[tokio::test(start_paused = true)]
async fn a_disk_that_never_answers_keeps_no_copy() {
    let silent = Arc::new(Silent {
        inner: MemoryFs::new(),
        asked: std::sync::atomic::AtomicUsize::new(0),
    });
    let backend = BackendId::Memory(1);
    let vfs: Arc<dyn Vfs> = silent.clone();
    let mut check = Check::new(vfs, backend.clone(), plan(100));
    let sources: Vec<VfsPath> = (0..100)
        .map(|group| VfsPath {
            backend: backend.clone(),
            path: format!("/{group}a").into(),
        })
        .collect();
    let touched = check.touched(&sources, &[]);
    assert_eq!(touched.len(), 100);
    let began = tokio::time::Instant::now();
    assert_eq!(check.lost(touched).await.len(), 100);
    assert!(began.elapsed() < PATIENCE * 2, "{:?}", began.elapsed());
    assert!(silent.asked.load(Ordering::Relaxed) <= AT_A_TIME);
}

#[test]
fn a_time_in_whole_seconds_is_compared_in_whole_seconds() {
    let now = |modified| Entry {
        modified,
        ..Entry::new("x".to_owned(), EntryKind::File)
    };
    let fine = at(1000) + Duration::from_millis(250);
    assert!(same_time(&seen(1, 1000), &now(Some(fine))));
    assert!(!same_time(&seen(1, 1000), &now(Some(at(1001)))));
    let exact = SeenCopy {
        size: 1,
        modified: Some(fine),
    };
    assert!(same_time(&exact, &now(Some(fine))));
    assert!(!same_time(&exact, &now(Some(at(1000)))));
    assert!(!same_time(&exact, &now(None)));
}

/// Names that differ in case only are one file where the backend says so.
#[test]
fn case_counts_where_the_disk_says_so() {
    let mut check = Check::new(Arc::new(MemoryFs::new()), BackendId::Memory(1), plan(1));
    let upper = [VfsPath {
        backend: BackendId::Memory(1),
        path: "/0A".into(),
    }];
    check.case_sensitive = true;
    assert!(check.touched(&upper, &[]).is_empty());
    check.case_sensitive = false;
    assert_eq!(check.touched(&upper, &[]).len(), 1);
}
