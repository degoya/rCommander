//! The virus check of a folder on a real SFTP server (RC-130-65): one file with a finding, one
//! without and one over the scanner's limit. The scanner is a scripted one, which reports the
//! harmless test pattern; the pattern is put together in memory and goes straight to the server.

use std::{fmt::Write as _, sync::Arc, time::Duration};

use rc_engine::{
    Command, Engine, FoundBy, JobReport, JobState, Outcome, PanelId, ScanLine, ScanReason,
    ScanResult,
};
use rc_ops::{Answer, Question};
use rc_scan::{Scanner, test_pattern, testing::FakeScanner};

use crate::live::{connect_trusting, connection, engine, finished, sftp, until, workdir};
use crate::live_or_skip;

const LIMIT: Duration = Duration::from_secs(60);
const LARGE: u64 = 3 * 1024 * 1024;
const TEXT: &str = "harmless text of a live test";

/// One check of `location` whose question is answered with `load`.
async fn checked(engine: &Engine, location: &str, load: bool) -> (JobState, Vec<ScanLine>) {
    let check = Command::ScanFiles {
        panel: Some(PanelId::Left),
        paths: vec![location.to_owned()],
        archives: false,
    };
    let queued = engine.dispatch(check).await;
    let Ok(Outcome::Job(job)) = queued else {
        panic!("a job, got {queued:?}");
    };
    let asking = until(engine, job.id, LIMIT, "asked", |job| {
        job.question.is_some() || job.state.is_finished()
    })
    .await;
    let Some(Question::ScanVolume(volume)) = asking.question else {
        panic!("the question about the amount, got {asking:?}");
    };
    let small = (test_pattern().len() + TEXT.len()) as u64;
    assert_eq!((volume.files, volume.bytes), (2, small));
    assert_eq!((volume.larger_files, volume.larger_bytes), (1, LARGE));

    let answer = Answer::ScanVolume { load };
    engine.ops().answer(job.id, answer).expect("answered");
    let done = finished(engine, job.id, LIMIT).await;
    let Some(JobReport::Scanned { report }) = done.report else {
        panic!("a report, got {:?}: {:?}", done.report, done.failures);
    };
    (done.state, report.lines)
}

/// The large file may be read by nobody but root: whoever asks for its content is refused, and it
/// would be "cannot be read" in the place of "too large".
#[tokio::test]
#[ignore = "needs the servers of scripts/live-servers/sftp/run.sh"]
async fn a_virus_check_loads_nothing_before_the_yes_and_nothing_over_the_limit() {
    let live = live_or_skip!();
    let dir = workdir();
    let (engine, _db) = engine(dir.path()).await;
    let id = connection(&engine, &live, "live-a", "a").await;
    connect_trusting(&engine, id).await;
    let mine = live.remote_dir("a", "t-scan");
    let pattern = test_pattern().iter().fold(String::new(), |mut text, byte| {
        write!(text, "\\0{byte:03o}").expect("a string takes it");
        text
    });
    live.ctl(&[
        "exec",
        "a",
        &format!(
            "cd '{mine}' && printf '%b' '{pattern}' > finding.txt \
             && printf '%s' '{TEXT}' > harmless.txt && head -c {LARGE} /dev/zero > large.bin \
             && chown tester:tester finding.txt harmless.txt && chmod 0600 large.bin"
        ),
    ]);

    let scanner = Arc::new(FakeScanner::default().limit(1024 * 1024));
    assert!(engine.use_scanner(Arc::clone(&scanner) as Arc<dyn Scanner>));
    engine
        .set_protected_setting("scan.enabled", &serde_json::json!(true))
        .await
        .expect("switched on");
    let folder = sftp("live-a", &mine);

    let (state, lines) = checked(&engine, &folder, false).await;
    assert_eq!(state, JobState::Cancelled);
    assert!(lines.iter().all(|line| line.result != ScanResult::Clear));
    assert!(scanner.asked().is_empty(), "nothing loaded after no");

    let (state, lines) = checked(&engine, &folder, true).await;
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
    assert_eq!(result("finding.txt"), &found);
    assert_eq!(result("harmless.txt"), &ScanResult::Clear);
    let too_large = ScanResult::from(ScanReason::TooLarge);
    assert_eq!(result("large.bin"), &too_large);
    let mut shown: Vec<_> = scanner
        .asked()
        .into_iter()
        .map(|asked| asked.name)
        .collect();
    shown.sort();
    assert_eq!(shown, ["finding.txt", "harmless.txt"]);
}
