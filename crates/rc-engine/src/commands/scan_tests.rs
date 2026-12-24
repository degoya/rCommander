use std::{fs, path::Path, sync::Arc, time::Duration};

use rc_ops::{JobSnapshot, JobState, ScanReport, ScanResult};
use rc_scan::{Reason, Scanned, Scanner, testing::FakeScanner};
use rc_vfs::{ArchiveFormat, BackendId, VfsPath};
use serde_json::json;
use tempfile::TempDir;

use crate::{
    Command, ConnectionId, CursorTarget, Engine, EngineError, Outcome, PanelId, ScanOutcome,
    settings::SCAN_ENABLED_KEY, test_support::engine_with_db,
};

/// An engine on a folder with `entries` that asks `scanner`, the virus check switched on.
async fn checking(
    entries: &[(&str, &str)],
    scanner: FakeScanner,
) -> (TempDir, Engine, Arc<FakeScanner>) {
    let (root, engine) = engine_with_db(entries).await;
    let scanner = Arc::new(scanner);
    assert!(engine.use_scanner(Arc::clone(&scanner) as Arc<dyn Scanner>));
    switch(&engine, true).await;
    (root, engine, scanner)
}

async fn switch(engine: &Engine, on: bool) {
    engine
        .set_protected_setting(SCAN_ENABLED_KEY, &json!(on))
        .await
        .expect("stored");
}

fn check(paths: &[&str]) -> Command {
    Command::ScanFiles {
        panel: Some(PanelId::Left),
        paths: paths.iter().map(|path| (*path).to_owned()).collect(),
        archives: false,
    }
}

fn code<T: std::fmt::Debug>(result: Result<T, EngineError>) -> &'static str {
    match result {
        Ok(value) => panic!("refused, not {value:?}"),
        Err(error) => error.code(),
    }
}

/// The finished job of `outcome` and its report.
async fn finished(
    engine: &Engine,
    outcome: Result<Outcome, EngineError>,
) -> (JobSnapshot, ScanReport) {
    let Ok(Outcome::Job(job)) = outcome else {
        panic!("a job, not {outcome:?}");
    };
    let job = engine.inner.ops.wait(job.id).await.expect("job");
    let Some(crate::JobReport::Scanned { report }) = job.report.clone() else {
        panic!("a report, not {job:?}");
    };
    (job, *report)
}

fn names(scanner: &FakeScanner) -> Vec<String> {
    scanner
        .asked()
        .into_iter()
        .map(|asked| asked.name)
        .collect()
}

/// Without paths the selection, else the entry under the cursor, else `no_sources`.
#[tokio::test]
async fn without_paths_it_takes_what_the_panel_marks() {
    let entries = [("a.txt", "a"), ("b.txt", "b"), ("c.txt", "c")];
    let (_root, engine, scanner) = checking(&entries, FakeScanner::default()).await;
    let cursor = Command::SetCursor {
        panel: Some(PanelId::Left),
        target: CursorTarget::Name("c.txt".into()),
    };
    engine.dispatch(cursor).await.expect("cursor");
    finished(&engine, engine.dispatch(check(&[])).await).await;
    assert_eq!(names(&scanner), ["c.txt"]);

    for picked in ["a.txt", "b.txt"] {
        let mut state = engine.state();
        state
            .panel_mut(PanelId::Left)
            .selection
            .insert(picked.to_owned());
    }
    finished(&engine, engine.dispatch(check(&[])).await).await;
    assert_eq!(names(&scanner), ["c.txt", "a.txt", "b.txt"]);

    let (_root, engine, scanner) = checking(&[], FakeScanner::default()).await;
    assert_eq!(code(engine.dispatch(check(&[])).await), "no_sources");
    assert!(!scanner.touched());
}

/// The scanner gets the marked files and nothing else: nobody tries it unasked, and the report says
/// that it was not tried.
#[tokio::test]
async fn a_check_without_a_trial_hands_over_the_marked_files_only() {
    let (_root, engine, scanner) = checking(
        &[("a.txt", "text"), ("b.txt", "text")],
        FakeScanner::default(),
    )
    .await;
    let (_, report) = finished(&engine, engine.dispatch(check(&["a.txt"])).await).await;
    assert_eq!(report.trial, None);
    assert_eq!(report.counts.clear, 1);
    assert_eq!(names(&scanner), ["a.txt"]);

    let tested = engine.dispatch(Command::TestScanner {}).await;
    let Ok(Outcome::Scan(tested)) = tested else {
        panic!("a trial, not {tested:?}");
    };
    let ScanOutcome::Tested(test) = *tested else {
        panic!("a trial, not {tested:?}");
    };
    assert_eq!(test.trial.map(|trial| trial.detects), Some(true));
    let (_, report) = finished(&engine, engine.dispatch(check(&["b.txt"])).await).await;
    assert_eq!(report.trial, test.trial, "in every report from now on");
}

/// Off, both commands say so and nobody asks the scanner - not at the start, not by reading the
/// settings, not by a check.
#[tokio::test]
async fn switched_off_nothing_is_asked() {
    let (_root, engine, scanner) = checking(&[("a.txt", "text")], FakeScanner::default()).await;
    switch(&engine, false).await;
    assert_eq!(code(engine.dispatch(check(&["a.txt"])).await), "scan_off");
    assert_eq!(
        code(engine.dispatch(Command::TestScanner {}).await),
        "scan_off"
    );
    assert_eq!(
        code(engine.dispatch_mcp(check(&["a.txt"])).await),
        "scan_off"
    );
    engine.restore_transfers().await.expect("the start");
    engine.get_settings(None).await.expect("the settings");
    assert!(!scanner.touched());
}

#[tokio::test]
async fn without_a_scanner_no_job_begins() {
    let scanner = FakeScanner::missing(Reason::ScannerTimeout);
    let (_root, engine, _scanner) = checking(&[("a.txt", "text")], scanner).await;
    let refused = engine.dispatch(check(&["a.txt"])).await;
    let refused = refused.expect_err("no scanner");
    assert_eq!(refused.code(), "scan_no_scanner");
    assert_eq!(refused.scan_reason(), Some(Reason::ScannerTimeout));
    assert!(engine.inner.ops.jobs().is_empty());
}

/// Switched off while the scanner is at a file: the check ends as cancelled, what is done stays,
/// and a new one begins after switching on.
#[tokio::test]
async fn switching_off_ends_a_running_check() {
    let scanner = FakeScanner::default().silent("b.txt");
    let entries = [("a.txt", "a"), ("b.txt", "b"), ("c.txt", "c")];
    let (_root, engine, scanner) = checking(&entries, scanner).await;
    let started = engine.dispatch(check(&["a.txt", "b.txt", "c.txt"])).await;
    for _ in 0..1000 {
        if scanner.asked().len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(names(&scanner), ["a.txt", "b.txt"]);
    switch(&engine, false).await;
    let (job, report) = finished(&engine, started).await;
    assert_eq!(job.state, JobState::Cancelled);
    assert_eq!(report.stopped, Some(Reason::SwitchedOff));
    assert_eq!(report.counts.clear, 1);
    assert_eq!(report.counts.of(Reason::SwitchedOff), 2);

    switch(&engine, true).await;
    let (_, report) = finished(&engine, engine.dispatch(check(&["c.txt"])).await).await;
    assert_eq!((report.stopped, report.counts.clear), (None, 1));
}

fn ssh_is_secret(path: &Path) -> Option<&'static str> {
    path.components()
        .any(|part| part.as_os_str() == ".ssh")
        .then_some("a key")
}

/// An agent's check reads nothing the guard keeps: not named, not inside a marked folder and not
/// behind a link. A person may check whatever is marked.
#[tokio::test]
async fn an_agents_check_leaves_out_what_is_kept_from_agents() {
    let entries = [("home/a.txt", "a"), ("home/.ssh/id", "secret")];
    let (root, engine, scanner) = checking(&entries, FakeScanner::default()).await;
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.path().join("home/.ssh"), root.path().join("link"))
        .expect("link");
    assert!(engine.attach_read_judge(ssh_is_secret));

    let mut kept = vec!["home/.ssh/id"];
    if cfg!(unix) {
        kept.push("link/id");
    }
    for path in kept {
        assert_eq!(
            code(engine.dispatch_mcp(check(&[path])).await),
            "sensitive_path",
            "{path}"
        );
    }
    assert!(!scanner.touched());

    let (_, report) = finished(&engine, engine.dispatch_mcp(check(&["home"])).await).await;
    assert_eq!(names(&scanner), ["a.txt"]);
    assert_eq!(report.counts.of(Reason::KeptFromAgents), 1);

    finished(&engine, engine.dispatch(check(&["home"])).await).await;
    assert!(names(&scanner).contains(&"id".to_owned()));
    drop(root);
}

/// An agent names files of this computer only, and an archive lies where its file does. A person's
/// check goes to the server, whose connection is not known here.
#[tokio::test]
async fn a_servers_files_are_a_persons_alone() {
    let (_root, engine, scanner) = checking(&[("a.txt", "a")], FakeScanner::default()).await;
    engine.state().panel_mut(PanelId::Left).path = VfsPath {
        backend: BackendId::Ftp {
            connection_id: ConnectionId(7).0,
        },
        path: "/pub".into(),
    };
    assert_eq!(
        code(engine.dispatch_mcp(check(&["a.txt"])).await),
        "scan_local_only"
    );
    let server = engine.state().panel(PanelId::Left).path.clone();
    engine.state().panel_mut(PanelId::Left).path =
        VfsPath::archive(server.clone(), ArchiveFormat::Zip, "/");
    assert_eq!(
        code(engine.dispatch_mcp(check(&["a.txt"])).await),
        "scan_local_only"
    );
    assert!(!scanner.touched());
    for place in [
        VfsPath::archive(server.clone(), ArchiveFormat::Zip, "/"),
        server,
    ] {
        engine.state().panel_mut(PanelId::Left).path = place;
        assert_eq!(
            code(engine.dispatch(check(&["a.txt"])).await),
            "connection_not_found"
        );
    }
    assert!(scanner.asked().is_empty());
}

/// Off, a server is not contacted: the switch answers before the connection is looked for.
#[tokio::test]
async fn switched_off_no_server_is_opened() {
    let (_root, engine, scanner) = checking(&[], FakeScanner::default()).await;
    switch(&engine, false).await;
    engine.state().panel_mut(PanelId::Left).path = VfsPath {
        backend: BackendId::sftp(7),
        path: "/pub".into(),
    };
    assert_eq!(code(engine.dispatch(check(&["a.txt"])).await), "scan_off");
    assert!(!scanner.touched());
}

/// An agent may name an archive of this computer and what lies in one, but no key store in it, and
/// no archive that lies where the guard keeps everything.
#[tokio::test]
async fn an_agent_checks_an_archive_of_this_computer() {
    let entries = [("a.txt", "a"), (".ssh/", "")];
    let (root, engine, scanner) = checking(&entries, FakeScanner::default()).await;
    assert!(engine.attach_read_judge(ssh_is_secret));
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../rc-vfs/tests/fixtures/archives/tree.zip");
    fs::copy(&fixture, root.path().join("tree.zip")).expect("copied");
    fs::copy(&fixture, root.path().join(".ssh/tree.zip")).expect("copied");
    let place =
        |file: &Path| VfsPath::archive(VfsPath::local(file.to_owned()), ArchiveFormat::Zip, "/");

    engine.state().panel_mut(PanelId::Left).path = place(&root.path().join("tree.zip"));
    let started = engine.dispatch_mcp(check(&["hello.txt"])).await;
    let (_, report) = finished(&engine, started).await;
    assert_eq!(names(&scanner), ["hello.txt"]);
    assert_eq!(report.counts.clear, 1);
    assert_eq!(
        code(engine.dispatch_mcp(check(&[".ssh/id"])).await),
        "sensitive_path"
    );

    engine.state().panel_mut(PanelId::Left).path = place(&root.path().join(".ssh/tree.zip"));
    assert_eq!(
        code(engine.dispatch_mcp(check(&["hello.txt"])).await),
        "sensitive_path"
    );
    assert_eq!(names(&scanner), ["hello.txt"]);
}

/// The report goes into a new file, also after switching off; a file that is there stays.
#[tokio::test]
async fn a_saved_report_overwrites_nothing() {
    let scanner = FakeScanner::default().answer("bad.txt", Scanned::found("Test.Name"));
    let entries = [("bad.txt", "canary-content"), ("there.txt", "stays")];
    let (root, engine, _scanner) = checking(&entries, scanner).await;
    let (job, report) = finished(&engine, engine.dispatch(check(&["bad.txt"])).await).await;
    assert!(matches!(report.lines[0].result, ScanResult::Found { .. }));
    switch(&engine, false).await;

    let save = |job, path: &str| Command::SaveScanReport {
        job,
        path: path.to_owned(),
    };
    assert_eq!(
        code(engine.dispatch(save(job.id, "there.txt")).await),
        "scan_report_exists"
    );
    let there = root.path().join("there.txt");
    assert_eq!(fs::read_to_string(there).expect("read"), "stays");

    let saved = engine.dispatch(save(job.id, "report.txt")).await;
    assert!(matches!(saved, Ok(Outcome::Scan(_))), "{saved:?}");
    let text = fs::read_to_string(root.path().join("report.txt")).expect("saved");
    assert!(text.contains("FINDING Test.Name"), "{text}");
    assert!(text.contains("Findings: 1\n"), "{text}");
    assert!(!text.contains("canary"), "{text}");
    assert_eq!(
        code(engine.dispatch(save(job.id + 1, "other.txt")).await),
        "job_not_found"
    );
}

/// No content of a checked file in what a job answers.
#[tokio::test]
async fn the_answer_holds_no_content() {
    let entries = [("a.txt", "canary-7d1f")];
    let (_root, engine, _scanner) = checking(&entries, FakeScanner::default()).await;
    let (job, _) = finished(&engine, engine.dispatch_mcp(check(&["a.txt"])).await).await;
    let answer = serde_json::to_string(&job).expect("json");
    assert!(answer.contains("a.txt") && !answer.contains("canary"));
    assert!(!format!("{job:?}").contains("canary"));
}
