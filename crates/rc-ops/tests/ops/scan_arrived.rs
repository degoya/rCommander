//! The check after unpacking and after a copy from a server (RC-130-66): which files it is about,
//! that it is a job of its own, and that it changes nothing of the copy's end.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use rc_ops::{
    Arrival, Arrived, ConflictChoice, DEFAULT_LIST, ExtractSettings, JobChange, JobId, JobKind,
    JobOptions, JobSnapshot, JobSpec, JobState, NewFiles, Queue, ReadGuard, ReadGuards, ScanResult,
};
use rc_scan::{Reason, Scanner, testing::FakeScanner};
use rc_vfs::{BackendId, VfsPath};
use tempfile::TempDir;

use crate::support::{
    Harness,
    flaky::wait_until,
    mem,
    scans::{Switch, report, result},
    write,
};

const SERVER: BackendId = BackendId::sftp(1);

/// Wants new files while `wanted`, and has them checked as the engine does.
struct Checks {
    wanted: AtomicBool,
    asked: Mutex<Vec<Arrival>>,
    queue: Queue,
    begun: Mutex<Vec<JobId>>,
}

#[async_trait]
impl NewFiles for Checks {
    async fn wanted(&self, how: Arrival) -> bool {
        self.asked.lock().expect("asked").push(how);
        self.wanted.load(Ordering::SeqCst)
    }

    async fn arrived(&self, arrived: Arrived) {
        let check = self.queue.check_arrived(arrived, DEFAULT_LIST);
        let id = check.expect("accepted").id;
        self.begun.lock().expect("begun").push(id);
    }
}

/// A queue with this computer's drives, the server `SERVER` in memory, a scanner, and a temporary
/// folder to write into.
struct Setting {
    harness: Harness,
    scanner: Arc<FakeScanner>,
    checks: Arc<Checks>,
    root: TempDir,
}

async fn setting(scanner: FakeScanner) -> Setting {
    let harness = Harness::start();
    harness.local();
    let server = harness.memory_as(SERVER);
    for name in ["a.txt", "b.txt", "secret.txt"] {
        write(&server, &format!("/pub/{name}"), b"harmless").await;
    }
    let scanner = Arc::new(scanner);
    harness
        .queue
        .set_scans(Switch::on(Arc::clone(&scanner) as Arc<dyn Scanner>));
    let checks = Arc::new(Checks {
        wanted: AtomicBool::new(true),
        asked: Mutex::default(),
        queue: harness.queue.clone(),
        begun: Mutex::default(),
    });
    harness
        .queue
        .set_new_files(Arc::clone(&checks) as Arc<dyn NewFiles>);
    Setting {
        harness,
        scanner,
        checks,
        root: tempfile::tempdir().expect("temp dir"),
    }
}

impl Setting {
    /// A copy of the server's files `names` into the temporary folder, one job per file.
    fn downloads(&self, names: &[&str]) -> Vec<JobSpec> {
        rc_ops::per_item(self.download(names))
    }

    fn download(&self, names: &[&str]) -> JobSpec {
        JobSpec {
            kind: JobKind::Copy {
                sources: names
                    .iter()
                    .map(|name| on_server(&format!("/pub/{name}")))
                    .collect(),
                target: VfsPath::local(self.root.path()),
            },
            options: JobOptions::default(),
        }
    }

    fn begun(&self) -> Vec<JobId> {
        self.checks.begun.lock().expect("begun").clone()
    }

    /// The finished check numbered `at`, from 0.
    async fn check(&self, at: usize) -> JobSnapshot {
        wait_until("the check begins", || self.begun().len() > at).await;
        self.harness.finish(self.begun()[at]).await
    }

    /// Whether no check but the first `count` begins.
    async fn no_more_than(&self, count: usize) -> bool {
        tokio::time::sleep(Duration::from_millis(100)).await;
        self.begun().len() == count
    }
}

fn on_server(path: &str) -> VfsPath {
    VfsPath {
        backend: SERVER,
        path: path.into(),
    }
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../rc-vfs/tests/fixtures/archives/tree.zip")
}

fn unpack(target: &Path, on_conflict: ConflictChoice) -> JobSpec {
    JobSpec {
        kind: JobKind::Extract {
            archives: vec![VfsPath::local(fixture())],
            target: VfsPath::local(target),
            settings: ExtractSettings::default(),
        },
        options: JobOptions {
            on_conflict: Some(on_conflict),
            ..JobOptions::default()
        },
    }
}

/// The names a check has lines for, sorted.
fn names(job: &JobSnapshot) -> Vec<String> {
    let mut names: Vec<String> = report(job)
        .lines
        .iter()
        .map(|line| {
            let name = line.path.path.file_name().expect("a name");
            name.to_string_lossy().into_owned()
        })
        .collect();
    names.sort();
    names
}

/// Not wanted as the job begins, nothing is noted, handed over or checked - also when the wish
/// comes while it runs.
#[tokio::test]
async fn unwanted_files_are_not_noted() {
    let setting = setting(FakeScanner::default()).await;
    setting.checks.wanted.store(false, Ordering::SeqCst);
    let checks = Arc::clone(&setting.checks);
    setting.harness.on_event(move |_, event| {
        if matches!(event.change, JobChange::Progress { .. }) {
            checks.wanted.store(true, Ordering::SeqCst);
        }
    });
    let done = setting
        .harness
        .run(setting.download(&["a.txt", "b.txt"]))
        .await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert!(setting.no_more_than(0).await);
    assert_eq!(setting.checks.asked.lock().expect("asked").len(), 1);
    assert!(!setting.scanner.touched());
}

/// Into a folder with other files: what was unpacked is checked and nothing beside it, a renamed
/// file under its new name; a skipped one is not.
#[tokio::test]
async fn unpacking_checks_the_new_files_only() {
    for (choice, renamed) in [
        (ConflictChoice::Rename, true),
        (ConflictChoice::Skip, false),
    ] {
        let setting = setting(FakeScanner::default()).await;
        let root = setting.root.path();
        fs::write(root.join("hello.txt"), b"was here").expect("write");
        fs::write(root.join("older.txt"), b"was here").expect("write");
        let done = setting.harness.run(unpack(root, choice)).await;
        assert_eq!(done.state, JobState::Completed, "{done:?}");
        let check = setting.check(0).await;
        let names = names(&check);
        assert!(!names.iter().any(|name| name == "older.txt"), "{names:?}");
        assert!(!names.iter().any(|name| name == "hello.txt"), "{names:?}");
        assert_eq!(names.iter().any(|name| name == "hello (2).txt"), renamed);
        assert!(names.len() > 1, "the archive has more files: {names:?}");
        let JobKind::Scan {
            sources,
            written: Some(written),
            ..
        } = &check.kind
        else {
            panic!("a check of new files, not {:?}", check.kind);
        };
        assert_eq!(sources, &[VfsPath::local(root)]);
        assert_eq!(written.count, names.len());
        assert!(setting.no_more_than(1).await);
    }
}

/// From a server to this computer is checked, copied and moved; within this computer and to the
/// server is not, and nobody is even asked.
#[tokio::test]
async fn only_what_comes_from_a_server_is_checked() {
    let setting = setting(FakeScanner::default()).await;
    let root = setting.root.path();
    let here = root.join("here.txt");
    fs::write(&here, b"harmless").expect("write");
    let copy = |source: VfsPath, target: VfsPath| JobSpec {
        kind: JobKind::CopyAs { source, target },
        options: JobOptions::default(),
    };
    for spec in [
        copy(
            VfsPath::local(&here),
            VfsPath::local(root.join("again.txt")),
        ),
        copy(VfsPath::local(&here), on_server("/pub/up.txt")),
    ] {
        let done = setting.harness.run(spec).await;
        assert_eq!(done.state, JobState::Completed, "{done:?}");
    }
    assert!(setting.no_more_than(0).await);
    assert!(setting.checks.asked.lock().expect("asked").is_empty());

    let fetched = copy(
        on_server("/pub/a.txt"),
        VfsPath::local(root.join("new.txt")),
    );
    setting.harness.run(fetched).await;
    assert_eq!(names(&setting.check(0).await), ["new.txt"]);
    let moved = JobSpec {
        kind: JobKind::Move {
            sources: vec![on_server("/pub/b.txt")],
            target: VfsPath::local(root),
        },
        options: JobOptions::default(),
    };
    setting.harness.run(moved).await;
    assert_eq!(names(&setting.check(1).await), ["b.txt"]);
}

/// A finding is told and nothing else: the file stays as it is, and the copy has completed.
#[tokio::test]
async fn a_finding_changes_nothing() {
    let scanner = FakeScanner::default().answer("a.txt", rc_scan::Scanned::found("Some.Test"));
    let setting = setting(scanner).await;
    let done = setting.harness.run(setting.download(&["a.txt"])).await;
    let check = setting.check(0).await;
    assert_eq!(report(&check).counts.found, 1);
    let there = fs::read(setting.root.path().join("a.txt")).expect("still there");
    assert_eq!(there, b"harmless");
    let copy = setting.harness.queue.job(done.id).expect("known");
    assert_eq!(copy.state, JobState::Completed);
    assert!(copy.failures.is_empty());
}

/// Without a scanner the check fails; the copy stays completed.
#[tokio::test]
async fn a_missing_scanner_is_no_failure_of_the_copy() {
    let setting = setting(FakeScanner::missing(Reason::NoScanner)).await;
    let done = setting.harness.run(setting.download(&["a.txt"])).await;
    let check = setting.check(0).await;
    assert_eq!(check.state, JobState::Failed);
    assert_eq!(check.failures[0].reason, Some(Reason::NoScanner));
    let copy = setting.harness.queue.job(done.id).expect("known");
    assert_eq!(copy.state, JobState::Completed);
}

/// Cancelled at its second file, a copy's first one is there, and is checked.
#[tokio::test]
async fn a_cancelled_copy_checks_what_was_complete() {
    let setting = setting(FakeScanner::default()).await;
    fs::write(setting.root.path().join("b.txt"), b"was here").expect("write");
    setting.harness.on_event(|queue, event| {
        if matches!(event.change, JobChange::Question { .. }) {
            queue.cancel(event.job).expect("cancelled");
        }
    });
    let done = setting
        .harness
        .run(setting.download(&["a.txt", "b.txt"]))
        .await;
    assert_eq!(done.state, JobState::Cancelled);
    assert_eq!(names(&setting.check(0).await), ["a.txt"]);
}

/// The jobs of one operation have one check, after the last of them.
#[tokio::test]
async fn one_operation_has_one_check() {
    let setting = setting(FakeScanner::default()).await;
    let jobs = setting
        .harness
        .queue
        .submit_batch(setting.downloads(&["a.txt", "b.txt"]), DEFAULT_LIST)
        .expect("accepted");
    for job in &jobs {
        setting.harness.finish(job.id).await;
    }
    // Two that end at the same moment may have one each; together they are about both files.
    wait_until("a check", || !setting.begun().is_empty()).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let mut all = Vec::new();
    for at in 0..setting.begun().len() {
        all.extend(names(&setting.check(at).await));
    }
    all.sort();
    assert_eq!(all, ["a.txt", "b.txt"]);
}

/// A paused job of an operation holds up nobody: what the others brought is checked now, its own
/// files after its end.
#[tokio::test]
async fn a_paused_job_is_not_waited_for() {
    let setting = setting(FakeScanner::default()).await;
    let queued = Mutex::new(0);
    setting.harness.on_event(move |queue, event| {
        if event.change == JobChange::Queued {
            let mut queued = queued.lock().expect("queued");
            *queued += 1;
            if *queued == 2 {
                queue.pause(event.job).expect("paused");
            }
        }
    });
    let jobs = setting
        .harness
        .queue
        .submit_batch(setting.downloads(&["a.txt", "b.txt"]), DEFAULT_LIST)
        .expect("accepted");
    setting.harness.finish(jobs[0].id).await;
    assert_eq!(names(&setting.check(0).await), ["a.txt"]);
    setting.harness.queue.resume(jobs[1].id).expect("resumed");
    setting.harness.finish(jobs[1].id).await;
    assert_eq!(names(&setting.check(1).await), ["b.txt"]);
}

/// Applies while an MCP call is at work, and keeps `secret.txt` from it once `kept`.
#[derive(Default)]
struct Agent {
    at_work: AtomicBool,
    kept: Arc<AtomicBool>,
}

impl ReadGuards for Agent {
    fn applies(&self) -> bool {
        self.at_work.load(Ordering::SeqCst)
    }

    fn guard(&self, _backend: &BackendId) -> ReadGuard {
        let kept = Arc::clone(&self.kept);
        Arc::new(move |path: &Path| {
            (path.ends_with("secret.txt") && kept.load(Ordering::SeqCst)).then_some("a key")
        })
    }
}

/// The check of an agent's copy begins after its call and is guarded all the same: a file kept
/// from agents by then is not read, and the job says whose it is.
#[tokio::test]
async fn the_check_of_an_agents_copy_reads_what_agents_may() {
    let setting = setting(FakeScanner::default()).await;
    let agent = Arc::new(Agent::default());
    agent.at_work.store(true, Ordering::SeqCst);
    setting
        .harness
        .queue
        .set_read_guards(Arc::clone(&agent) as Arc<dyn ReadGuards>);
    let id = setting
        .harness
        .queue
        .submit(setting.download(&["a.txt", "secret.txt"]))
        .expect("accepted")
        .id;
    // The job has not run yet: the test's thread is the only one.
    agent.at_work.store(false, Ordering::SeqCst);
    let kept = Arc::clone(&agent.kept);
    setting.harness.on_event(move |_, event| {
        if matches!(event.change, JobChange::Finished { .. }) {
            kept.store(true, Ordering::SeqCst);
        }
    });
    let copy = setting.harness.finish(id).await;
    assert_eq!(copy.state, JobState::Completed, "{copy:?}");
    let check = setting.check(0).await;
    assert!(check.options.read_guarded);
    let report = report(&check);
    let kept = ScanResult::from(Reason::KeptFromAgents);
    assert_eq!(result(report, "secret.txt"), &kept);
    assert_eq!(report.counts.clear, 1);
    let asked: Vec<String> = setting
        .scanner
        .asked()
        .into_iter()
        .map(|asked| asked.name)
        .collect();
    assert_eq!(asked, ["a.txt"]);
}

/// A copy on no server and no computer is nobody's: the hook hears of this computer's files only.
#[tokio::test]
async fn a_copy_to_another_place_is_not_noted() {
    let setting = setting(FakeScanner::default()).await;
    setting.harness.memory(2);
    let copy = JobSpec {
        kind: JobKind::Copy {
            sources: vec![on_server("/pub/a.txt")],
            target: mem(2, "/out"),
        },
        options: JobOptions::default(),
    };
    let done = setting.harness.run(copy).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert!(setting.checks.asked.lock().expect("asked").is_empty());
}
