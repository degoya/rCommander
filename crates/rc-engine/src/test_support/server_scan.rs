//! The virus check of a folder on a real server (RC-130-65), for the live tests of FTP and S3: one
//! file with a finding, one without and one over the scanner's limit. The scanner is a scripted one,
//! which reports the harmless test pattern; the pattern is put together in memory and goes straight
//! to the server.

use std::{path::Path, sync::Arc, time::Duration};

use rc_ops::{Answer, FoundBy, JobReport, JobState, Question, ScanLine, ScanResult};
use rc_scan::{Reason, Scanner, test_pattern, testing::FakeScanner};
use rc_vfs::{Vfs, WriteMode};
use serde_json::json;
use tokio::io::AsyncWriteExt as _;

use super::expect_job;
use crate::{Command, Engine, PanelId, settings::SCAN_ENABLED_KEY};

/// The largest file the scripted scanner takes.
const LIMIT: u64 = 1024 * 1024;
/// The size of [`LARGE`].
const LARGE_SIZE: usize = 3 * 1024 * 1024;
/// The file over the limit.
pub(crate) const LARGE: &str = "large.bin";
const FINDING: &str = "finding.txt";
const HARMLESS: &str = "harmless.txt";
const TEXT: &[u8] = b"harmless text of a live test\n";

/// Makes the folder `dir` on the server and puts the three files into it.
pub(crate) async fn put_files(vfs: &dyn Vfs, dir: &Path) {
    vfs.mkdir(dir, false).await.expect("a folder");
    let pattern = test_pattern();
    let large = vec![b'x'; LARGE_SIZE];
    for (name, bytes) in [
        (FINDING, pattern.as_slice()),
        (HARMLESS, TEXT),
        (LARGE, large.as_slice()),
    ] {
        let path = dir.join(name);
        let mut file = vfs
            .open_write(&path, WriteMode::Truncate)
            .await
            .expect("open");
        file.write_all(bytes).await.expect("written");
        file.shutdown().await.expect("whole");
    }
}

/// Checks the folder of [`put_files`], which lies at `location`: after "no" nothing was shown to the
/// scanner, after "yes" each file has its own result and the large one was not shown to it either.
pub(crate) async fn check_folder(engine: &Engine, location: &str) {
    let scanner = Arc::new(FakeScanner::default().limit(LIMIT));
    assert!(engine.use_scanner(Arc::clone(&scanner) as Arc<dyn Scanner>));
    engine
        .set_protected_setting(SCAN_ENABLED_KEY, &json!(true))
        .await
        .expect("switched on");

    let (state, lines) = checked(engine, location, false).await;
    assert_eq!(state, JobState::Cancelled);
    assert!(lines.iter().all(|line| line.result != ScanResult::Clear));
    assert!(scanner.asked().is_empty(), "nothing loaded after no");

    let (state, lines) = checked(engine, location, true).await;
    assert_eq!(state, JobState::Completed, "{lines:?}");
    let result = |name: &str| {
        let line = lines.iter().find(|line| line.path.path.ends_with(name));
        &line.unwrap_or_else(|| panic!("no line for {name}")).result
    };
    let found = ScanResult::Found {
        name: Some("Test-Pattern".to_owned()),
        by: FoundBy::Scanner,
    };
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert_eq!(result(FINDING), &found);
    assert_eq!(result(HARMLESS), &ScanResult::Clear);
    assert_eq!(result(LARGE), &ScanResult::from(Reason::TooLarge));
    let mut shown: Vec<_> = scanner
        .asked()
        .into_iter()
        .map(|asked| (asked.name, asked.len))
        .collect();
    shown.sort();
    assert_eq!(
        shown,
        [
            (FINDING.to_owned(), test_pattern().len()),
            (HARMLESS.to_owned(), TEXT.len()),
        ]
    );
}

/// One check of `location` whose question is answered with `load`.
async fn checked(engine: &Engine, location: &str, load: bool) -> (JobState, Vec<ScanLine>) {
    let check = Command::ScanFiles {
        panel: Some(PanelId::Left),
        paths: vec![location.to_owned()],
        archives: false,
    };
    let id = expect_job(engine.dispatch(check).await.expect("queued")).id;
    let mut question = None;
    for _ in 0..3000 {
        let job = engine.ops().job(id).expect("known");
        assert!(!job.state.is_finished(), "over without a question: {job:?}");
        question = job.question;
        if question.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let Some(Question::ScanVolume(volume)) = question else {
        panic!("the question about the amount, not {question:?}");
    };
    let small = (test_pattern().len() + TEXT.len()) as u64;
    assert_eq!((volume.files, volume.bytes), (2, small));
    assert_eq!(volume.unsized_files, 0);
    assert_eq!(volume.larger_files, 1);
    assert_eq!(volume.larger_bytes, LARGE_SIZE as u64);

    let answer = Answer::ScanVolume { load };
    engine.ops().answer(id, answer).expect("answered");
    let done = tokio::time::timeout(Duration::from_secs(60), engine.ops().wait(id));
    let done = done.await.expect("in time").expect("known");
    let Some(JobReport::Scanned { report }) = done.report else {
        panic!("a report, not {:?}: {:?}", done.report, done.failures);
    };
    (done.state, report.lines)
}
