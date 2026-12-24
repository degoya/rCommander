use std::{path::Path, sync::Arc, time::Duration};

use rc_ops::{
    Answer, Backend, ConflictChoice, Failure, JobKind, JobOptions, JobSnapshot, JobSpec, JobState,
    Question, ScanReport, ScanVolume,
};
use rc_scan::{Reason, Scanner, testing::FakeScanner};
use rc_vfs::{BackendId, MemoryFs, Vfs, VfsPath, WriteMode};
use serde_json::json;
use tempfile::TempDir;
use tokio::io::AsyncWriteExt;

use super::without_files;
use crate::{
    Command, Engine, JobReport, Outcome, PanelId,
    settings::{SCAN_AFTER_DOWNLOAD_KEY, SCAN_AFTER_EXTRACT_KEY, SCAN_ENABLED_KEY},
    test_support::{engine_with_db, expect_job},
};

const SERVER: BackendId = BackendId::Ftp { connection_id: 1 };

/// An engine on a folder with `tree.zip`, a server with `/pub/a.txt`, and a scripted scanner; the
/// settings `on` are switched on.
async fn engine(scanner: FakeScanner, on: &[&str]) -> (TempDir, Engine, Arc<FakeScanner>) {
    let (root, engine) = engine_with_db(&[]).await;
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../rc-vfs/tests/fixtures/archives/tree.zip");
    std::fs::copy(fixture, root.path().join("tree.zip")).expect("copied");
    let server = MemoryFs::new();
    let mut file = server
        .open_write(Path::new("/a.txt"), WriteMode::Truncate)
        .await
        .expect("open");
    file.write_all(b"harmless").await.expect("written");
    file.shutdown().await.expect("whole");
    engine
        .ops()
        .register(SERVER, Backend::new(Arc::new(server)));
    let scanner = Arc::new(scanner);
    assert!(engine.use_scanner(Arc::clone(&scanner) as Arc<dyn Scanner>));
    for key in on {
        switch(&engine, key, true).await;
    }
    (root, engine, scanner)
}

async fn switch(engine: &Engine, key: &str, on: bool) {
    engine
        .set_protected_setting(key, &json!(on))
        .await
        .expect("stored");
}

/// `tree.zip` unpacked into `out` of the same folder.
fn unpack(root: &Path) -> Command {
    Command::ArchiveExtract {
        panel: Some(PanelId::Left),
        archives: vec!["tree.zip".into()],
        target: Some(root.join("out").to_string_lossy().into_owned()),
        settings: rc_ops::ExtractSettings::default(),
        options: JobOptions::default(),
    }
}

/// `/a.txt` of the server copied into `root`.
fn download(root: &Path) -> JobSpec {
    JobSpec {
        kind: JobKind::Copy {
            sources: vec![VfsPath {
                backend: SERVER,
                path: "/a.txt".into(),
            }],
            target: VfsPath::local(root),
        },
        options: JobOptions::default(),
    }
}

async fn completed(engine: &Engine, job: &JobSnapshot) {
    let done = engine.ops().wait(job.id).await.expect("known");
    assert_eq!(done.state, JobState::Completed, "{done:?}");
}

fn checks(engine: &Engine) -> Vec<JobSnapshot> {
    let mut jobs = engine.ops().jobs();
    jobs.retain(|job| matches!(job.kind, JobKind::Scan { .. }));
    jobs
}

/// The one check, over.
async fn the_check(engine: &Engine) -> JobSnapshot {
    for _ in 0..1000 {
        if let [check] = &checks(engine)[..]
            && check.state.is_finished()
        {
            return check.clone();
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("no check: {:?}", engine.ops().jobs());
}

async fn no_check(engine: &Engine) -> bool {
    tokio::time::sleep(Duration::from_millis(100)).await;
    checks(engine).is_empty()
}

fn report(job: &JobSnapshot) -> &ScanReport {
    match &job.report {
        Some(JobReport::Scanned { report }) => report,
        other => panic!("a report, not {other:?}"),
    }
}

/// Each switch checks its own way and not the other; without the main switch neither does
/// anything, and nobody contacts the scanner.
#[tokio::test]
async fn each_switch_checks_its_own_way() {
    const MAIN: &str = SCAN_ENABLED_KEY;
    for (on, unpacked, downloaded) in [
        (&[][..], false, false),
        (&[MAIN][..], false, false),
        (
            &[SCAN_AFTER_EXTRACT_KEY, SCAN_AFTER_DOWNLOAD_KEY][..],
            false,
            false,
        ),
        (&[MAIN, SCAN_AFTER_EXTRACT_KEY][..], true, false),
        (&[MAIN, SCAN_AFTER_DOWNLOAD_KEY][..], false, true),
    ] {
        for (unpacks, checked) in [(true, unpacked), (false, downloaded)] {
            let (root, engine, scanner) = engine(FakeScanner::default(), on).await;
            let job = if unpacks {
                expect_job(engine.dispatch(unpack(root.path())).await.expect("queued"))
            } else {
                engine.ops().submit(download(root.path())).expect("queued")
            };
            completed(&engine, &job).await;
            if checked {
                let check = the_check(&engine).await;
                assert!(!check.options.read_guarded);
                assert!(report(&check).counts.total() > 0, "{on:?}");
            } else {
                assert!(no_check(&engine).await, "{on:?}, unpacks: {unpacks}");
                assert!(!scanner.touched(), "{on:?}");
            }
        }
    }
}

/// Switched off while the copy runs, the copy goes on and nothing is checked after it.
#[tokio::test]
async fn switched_off_during_the_copy_nothing_is_checked() {
    let on = [SCAN_ENABLED_KEY, SCAN_AFTER_DOWNLOAD_KEY];
    let (root, engine, scanner) = engine(FakeScanner::default(), &on).await;
    std::fs::write(root.path().join("a.txt"), b"was here").expect("write");
    let job = engine.ops().submit(download(root.path())).expect("queued");
    for _ in 0..1000 {
        if engine.ops().job(job.id).expect("known").question.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    switch(&engine, SCAN_ENABLED_KEY, false).await;
    let overwrite = Answer::Conflict {
        choice: ConflictChoice::Overwrite,
        for_all: false,
    };
    engine.ops().answer(job.id, overwrite).expect("answered");
    completed(&engine, &job).await;
    assert!(no_check(&engine).await);
    assert!(!scanner.touched());
    let there = std::fs::read(root.path().join("a.txt")).expect("read");
    assert_eq!(there, b"harmless");
}

/// Without a scanner the check fails with the reason, and the unpacking stays completed.
#[tokio::test]
async fn without_a_scanner_the_unpacking_stays_completed() {
    let on = [SCAN_ENABLED_KEY, SCAN_AFTER_EXTRACT_KEY];
    let scanner = FakeScanner::missing(Reason::ScannerRefused);
    let (root, engine, _scanner) = engine(scanner, &on).await;
    let job = expect_job(engine.dispatch(unpack(root.path())).await.expect("queued"));
    let check = the_check(&engine).await;
    assert_eq!(check.state, JobState::Failed);
    assert_eq!(check.failures[0].reason, Some(Reason::ScannerRefused));
    completed(&engine, &job).await;
}

/// What an agent sees with `ops.list` and the queue.
async fn seen_by_agent(engine: &Engine, id: rc_ops::JobId) -> [JobSnapshot; 2] {
    let listed = engine
        .dispatch_mcp(Command::OpsList { job: Some(id) })
        .await;
    let Ok(Outcome::Jobs { mut jobs }) = listed else {
        panic!("jobs, not {listed:?}");
    };
    let queue = engine.dispatch_mcp(Command::QueueList {}).await;
    let Ok(Outcome::Queue { entries }) = queue else {
        panic!("the queue, not {queue:?}");
    };
    let queued = entries.into_iter().find(|entry| entry.job.id == id);
    [jobs.remove(0), queued.expect("in the queue").job]
}

/// An agent's unpacking is checked as an agent's, and it sees the files. Of the check after a
/// person's it sees the counts and no file; the person sees both.
#[tokio::test]
async fn an_agent_sees_no_files_of_a_persons_check() {
    let on = [SCAN_ENABLED_KEY, SCAN_AFTER_EXTRACT_KEY];
    for agent in [true, false] {
        let (root, engine, _scanner) = engine(FakeScanner::default(), &on).await;
        assert!(engine.attach_read_judge(|_| None));
        let unpack = unpack(root.path());
        let queued = if agent {
            engine.dispatch_mcp(unpack).await
        } else {
            engine.dispatch(unpack).await
        };
        completed(&engine, &expect_job(queued.expect("queued"))).await;
        let check = the_check(&engine).await;
        assert_eq!(check.options.read_guarded, agent);
        let files = report(&check).lines.len();
        assert!(files > 0);
        for seen in seen_by_agent(&engine, check.id).await {
            let seen = report(&seen);
            assert_eq!(seen.counts, report(&check).counts);
            assert_eq!(seen.lines.len(), if agent { files } else { 0 });
            assert_eq!(seen.omitted, if agent { 0 } else { files as u64 });
        }
    }
}

/// The name of the file a running check is about.
const KEPT: &str = "kept-name.txt";

/// While a person's check runs an agent sees that it runs and how much there is, and no name.
#[tokio::test]
async fn an_agent_sees_no_name_of_a_running_check() {
    let scanner = FakeScanner::default().silent(KEPT);
    let (root, engine, scanner) = engine(scanner, &[SCAN_ENABLED_KEY]).await;
    std::fs::write(root.path().join(KEPT), b"harmless").expect("write");
    let check = Command::ScanFiles {
        panel: Some(PanelId::Left),
        paths: vec![KEPT.to_owned()],
        archives: false,
    };
    let job = expect_job(engine.dispatch(check).await.expect("queued"));
    for _ in 0..1000 {
        if !scanner.asked().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let running = engine.ops().job(job.id).expect("known");
    assert_eq!(running.state, JobState::Running);
    assert!(text(&running).contains(KEPT), "the person sees it");
    for seen in seen_by_agent(&engine, job.id).await {
        assert_eq!(seen.state, JobState::Running);
        assert_eq!(seen.progress.files_total, running.progress.files_total);
        assert!(!text(&seen).contains(KEPT), "{seen:?}");
    }
    engine.ops().cancel(job.id).expect("cancelled");
}

fn text(job: &JobSnapshot) -> String {
    serde_json::to_string(job).expect("writes")
}

/// No field of a person's check that can hold a name keeps it: the file at work, the marked ones,
/// a failure with its words, the place of either question.
#[tokio::test]
async fn no_field_of_a_persons_check_names_a_file() {
    let (root, engine, _scanner) = engine(FakeScanner::default(), &[SCAN_ENABLED_KEY]).await;
    std::fs::write(root.path().join(KEPT), b"harmless").expect("write");
    let check = Command::ScanFiles {
        panel: Some(PanelId::Left),
        paths: vec![KEPT.to_owned()],
        archives: false,
    };
    let job = expect_job(engine.dispatch(check).await.expect("queued"));
    let mut job = engine.ops().wait(job.id).await.expect("known");
    let at = VfsPath::local(root.path().join(KEPT));
    let failure = Failure {
        path: at.clone(),
        code: "io".to_owned(),
        message: format!("{KEPT}: broken"),
        target: Some(Box::new(at.clone())),
        said: None,
        reason: Some(Reason::NoScanner),
    };
    let volume = ScanVolume {
        place: at.clone(),
        files: 3,
        bytes: 40,
        unsized_files: 0,
        limit: 100,
        archives: false,
        larger_files: 0,
        larger_bytes: 0,
    };
    job.progress.current = Some(at);
    job.failures = vec![failure.clone()];
    for question in [Question::ScanVolume(volume), Question::Error(failure)] {
        job.question = Some(question);
        assert!(text(&job).contains(KEPT));
        let mut seen = job.clone();
        without_files(&mut seen);
        assert!(!text(&seen).contains(KEPT), "{seen:?}");
        assert!(seen.question.is_some());
        assert_eq!(seen.failures[0].code, "io");
        assert_eq!(seen.failures[0].reason, Some(Reason::NoScanner));
        assert_eq!(report(&seen).counts, report(&job).counts);

        // An agent's own check stays as it is.
        let mut own = job.clone();
        own.options.read_guarded = true;
        let before = own.clone();
        without_files(&mut own);
        assert_eq!(own, before);
    }
}
