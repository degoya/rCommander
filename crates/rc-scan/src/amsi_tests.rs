use std::{
    collections::HashMap,
    sync::{Mutex as StdMutex, mpsc},
    time::Instant,
};

use super::*;

const APP: &str = "rCommander 1.0";
const INVALID: Failure = Failure::Call {
    call: "AmsiScanBuffer",
    code: 0x8007_0057_u32.cast_signed(),
};

/// What was called, in order.
type Log = Arc<StdMutex<Vec<String>>>;

/// A stand-in for `amsi.dll`: numbers by the content's name, everything else is 1, "not detected".
struct Fake {
    log: Log,
    provider: Result<bool, Failure>,
    open: Result<(), Failure>,
    session: Result<(), Failure>,
    answers: HashMap<String, Result<i32, Failure>>,
    /// A content named `slow` waits here for a word of the test.
    gate: Arc<StdMutex<mpsc::Receiver<()>>>,
}

impl Fake {
    fn new() -> (Self, Log, mpsc::Sender<()>) {
        let log = Log::default();
        let (word, gate) = mpsc::channel();
        let fake = Self {
            log: log.clone(),
            provider: Ok(true),
            open: Ok(()),
            session: Ok(()),
            answers: HashMap::new(),
            gate: Arc::new(StdMutex::new(gate)),
        };
        (fake, log, word)
    }

    fn answer(mut self, name: &str, answer: Result<i32, Failure>) -> Self {
        self.answers.insert(name.to_owned(), answer);
        self
    }

    fn scanner(self) -> Amsi {
        self.scanner_with(Times::default())
    }

    fn scanner_with(self, times: Times) -> Amsi {
        Amsi::with_library(APP, 100, Arc::new(self), times)
    }
}

fn note(log: &Log, what: impl Into<String>) {
    log.lock().expect("no test panicked").push(what.into());
}

fn noted(log: &Log) -> Vec<String> {
    log.lock().expect("no test panicked").clone()
}

impl Library for Fake {
    fn has_provider(&self) -> Result<bool, Failure> {
        self.provider
    }

    fn open(&self, app: &str) -> Result<Box<dyn Context>, Failure> {
        note(&self.log, format!("initialize {app}"));
        self.open?;
        Ok(Box::new(FakeContext {
            log: self.log.clone(),
            session: self.session,
            answers: self.answers.clone(),
            gate: self.gate.clone(),
        }))
    }
}

struct FakeContext {
    log: Log,
    session: Result<(), Failure>,
    answers: HashMap<String, Result<i32, Failure>>,
    gate: Arc<StdMutex<mpsc::Receiver<()>>>,
}

impl Context for FakeContext {
    fn open_session(&mut self) -> Result<(), Failure> {
        note(&self.log, "open session");
        self.session
    }

    fn close_session(&mut self) {
        note(&self.log, "close session");
    }

    fn scan(&mut self, name: &str, _bytes: &[u8]) -> Result<i32, Failure> {
        note(&self.log, format!("scan {name}"));
        if name == "slow" {
            let gate = self.gate.lock().expect("no test panicked");
            // The end of the test counts as the word.
            let _ = gate.recv();
        }
        self.answers.get(name).copied().unwrap_or(Ok(1))
    }
}

impl Drop for FakeContext {
    fn drop(&mut self) {
        note(&self.log, "uninitialize");
    }
}

fn sample(name: &str, unit: u64) -> Sample {
    Sample {
        name: name.to_owned(),
        unit,
        bytes: Arc::new(b"content".to_vec()),
    }
}

/// Waits until the calls are `expected`: the thread closes what it holds after the answer.
async fn calls(log: &Log, expected: &[&str]) {
    let started = Instant::now();
    while noted(log) != expected {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "expected {expected:?}, got {:?}",
            noted(log)
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Waits until the content `name` is with the scanner.
async fn reached(log: &Log, name: &str) {
    let call = format!("scan {name}");
    let started = Instant::now();
    while !noted(log).contains(&call) {
        assert!(started.elapsed() < Duration::from_secs(20), "no {call}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

const NOT_ANSWERED: Scanned = Scanned::Unchecked(Reason::ScannerAnswer);
const TIMED_OUT: Scanned = Scanned::Unchecked(Reason::ScannerTimeout);

#[test]
fn a_number_is_a_finding_a_rule_or_nothing_reported() {
    let detected = Scanned::Found {
        name: None,
        policy: false,
    };
    let blocked = Scanned::Found {
        name: None,
        policy: true,
    };
    for (number, expected) in [
        (0, Scanned::Clear),
        (1, Scanned::Clear),
        (16_383, Scanned::Clear),
        (16_384, blocked.clone()),
        (20_479, blocked),
        (20_480, Scanned::Clear),
        (32_767, Scanned::Clear),
        (32_768, detected.clone()),
        (i32::MAX, detected),
        // No number of AMSI's: the place for the result as it was before the call.
        (-1, NOT_ANSWERED),
        (i32::MIN, NOT_ANSWERED),
    ] {
        assert_eq!(verdict(number), expected, "{number}");
    }
}

#[test]
fn every_failure_is_not_checked() {
    for (failure, reason) in [
        (Failure::NoProvider, Reason::NoScanner),
        (Failure::NoLibrary, Reason::NoScanner),
        (Failure::Registry(5), Reason::ScannerAnswer),
        (INVALID, Reason::ScannerAnswer),
        (Failure::TooLarge, Reason::TooLarge),
        (Failure::Ended, Reason::ScannerAnswer),
    ] {
        assert_eq!(failure.reason(), reason, "{failure:?}");
        failure.log();
    }
}

#[tokio::test]
async fn one_context_and_a_session_for_each_marked_file() {
    let (fake, log, _word) = Fake::new();
    let amsi = fake.answer("b", Ok(32_768)).scanner();
    assert_eq!(amsi.scan(sample("a", 1)).await, Scanned::Clear);
    assert!(matches!(
        amsi.scan(sample("b", 1)).await,
        Scanned::Found { .. }
    ));
    assert_eq!(amsi.scan(sample("c", 2)).await, Scanned::Clear);
    amsi.close().await;
    let mut expected = vec![
        "initialize rCommander 1.0",
        "open session",
        "scan a",
        "scan b",
        "close session",
        "open session",
        "scan c",
        "close session",
        "uninitialize",
    ];
    calls(&log, &expected).await;
    // Closed is not the end: the next question starts anew, and dropping the scanner closes too.
    assert_eq!(amsi.scan(sample("d", 3)).await, Scanned::Clear);
    drop(amsi);
    expected.extend([
        "initialize rCommander 1.0",
        "open session",
        "scan d",
        "close session",
        "uninitialize",
    ]);
    calls(&log, &expected).await;
}

#[tokio::test]
async fn the_name_goes_without_its_folder() {
    let (fake, log, _word) = Fake::new();
    let amsi = fake.scanner();
    for name in [r"C:\private\a.txt", "sftp://host/private/b.txt", "c\0.txt"] {
        assert_eq!(amsi.scan(sample(name, 1)).await, Scanned::Clear);
    }
    let noted = noted(&log);
    assert_eq!(
        noted[2..],
        ["scan a.txt", "scan b.txt", "scan c\u{fffd}.txt"]
    );
}

#[tokio::test]
async fn nothing_is_touched_without_a_question_or_for_what_cannot_be_asked() {
    let (fake, log, _word) = Fake::new();
    let amsi = fake.scanner();
    amsi.close().await;
    let with = |length| Sample {
        bytes: Arc::new(vec![0; length]),
        ..sample("a", 1)
    };
    assert_eq!(
        amsi.scan(with(0)).await,
        Scanned::Unchecked(Reason::TooSmall)
    );
    assert_eq!(
        amsi.scan(with(101)).await,
        Scanned::Unchecked(Reason::TooLarge)
    );
    assert_eq!(noted(&log), Vec::<String>::new());
    assert_eq!(amsi.scan(with(100)).await, Scanned::Clear);
}

#[tokio::test]
async fn without_a_registered_protection_nothing_is_loaded() {
    let (mut fake, log, _word) = Fake::new();
    fake.provider = Ok(false);
    let amsi = fake.scanner();
    assert_eq!(amsi.info().await, Err(Reason::NoScanner));
    assert_eq!(
        amsi.scan(sample("a", 1)).await,
        Scanned::Unchecked(Reason::NoScanner)
    );
    // Not known is not "none", and no "no finding" either.
    let (mut fake, second, _word) = Fake::new();
    fake.provider = Err(Failure::Registry(5));
    let amsi = fake.scanner();
    assert_eq!(amsi.scan(sample("a", 1)).await, NOT_ANSWERED);
    for log in [log, second] {
        assert_eq!(noted(&log), Vec::<String>::new());
    }
}

#[tokio::test]
async fn info_opens_a_context_and_says_what_is_not_known() {
    let (fake, log, _word) = Fake::new();
    let amsi = fake.scanner();
    let info = amsi.info().await.expect("a scanner");
    assert_eq!(info.limit, 100);
    assert!(info.silent_limits);
    assert_eq!(noted(&log), ["initialize rCommander 1.0"]);
    // Anew each time.
    amsi.info().await.expect("a scanner");
    calls(
        &log,
        &[
            "initialize rCommander 1.0",
            "uninitialize",
            "initialize rCommander 1.0",
        ],
    )
    .await;
}

#[tokio::test]
async fn a_failure_closes_everything_and_the_next_file_starts_anew() {
    let (fake, log, _word) = Fake::new();
    let amsi = fake.answer("bad", Err(INVALID)).scanner();
    assert_eq!(amsi.scan(sample("bad", 1)).await, NOT_ANSWERED);
    let first = [
        "initialize rCommander 1.0",
        "open session",
        "scan bad",
        "close session",
        "uninitialize",
    ];
    // Closed before the answer.
    assert_eq!(noted(&log), first);
    assert_eq!(amsi.scan(sample("good", 1)).await, Scanned::Clear);
    assert_eq!(noted(&log).last().map(String::as_str), Some("scan good"));
}

#[tokio::test]
async fn a_context_without_a_session_is_closed() {
    let (mut fake, log, _word) = Fake::new();
    fake.session = Err(INVALID);
    let amsi = fake.scanner();
    assert_eq!(amsi.scan(sample("a", 1)).await, NOT_ANSWERED);
    assert_eq!(
        noted(&log),
        ["initialize rCommander 1.0", "open session", "uninitialize"]
    );
    let (mut fake, log, _word) = Fake::new();
    fake.open = Err(Failure::NoLibrary);
    let amsi = fake.scanner();
    assert_eq!(
        amsi.scan(sample("a", 1)).await,
        Scanned::Unchecked(Reason::NoScanner)
    );
    assert_eq!(noted(&log), ["initialize rCommander 1.0"]);
}

#[tokio::test]
async fn a_protection_that_does_not_answer_ends_the_waiting() {
    let (fake, log, word) = Fake::new();
    let amsi = fake.scanner_with(Times {
        answer: Duration::from_secs(2),
        free: Duration::from_millis(50),
    });
    assert_eq!(amsi.scan(sample("slow", 1)).await, TIMED_OUT);
    // Windows is still at it: nothing new is asked, and the second file does not wait again.
    assert_eq!(amsi.scan(sample("a", 2)).await, TIMED_OUT);
    assert!(amsi.turn.lock().await.given_up);
    assert_eq!(amsi.scan(sample("b", 3)).await, TIMED_OUT);
    let mut expected = vec!["initialize rCommander 1.0", "open session", "scan slow"];
    assert_eq!(noted(&log), expected);
    word.send(()).expect("the thread waits");
    expected.extend(["close session", "uninitialize"]);
    calls(&log, &expected).await;
    // The permit comes back right after.
    let started = Instant::now();
    while amsi.free.available_permits() == 0 {
        assert!(started.elapsed() < Duration::from_secs(20), "still busy");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(amsi.scan(sample("c", 4)).await, Scanned::Clear);
}

#[tokio::test]
async fn a_cancelled_question_closes_everything_after_the_call() {
    let (fake, log, word) = Fake::new();
    let amsi = fake.scanner();
    tokio::select! {
        scanned = amsi.scan(sample("slow", 1)) => panic!("answered {scanned:?}"),
        () = reached(&log, "slow") => {}
    }
    word.send(()).expect("the thread waits");
    let mut expected = vec![
        "initialize rCommander 1.0",
        "open session",
        "scan slow",
        "close session",
        "uninitialize",
    ];
    calls(&log, &expected).await;
    // The same marked file, but nothing is left of its session.
    assert_eq!(amsi.scan(sample("a", 1)).await, Scanned::Clear);
    expected.extend(["initialize rCommander 1.0", "open session", "scan a"]);
    assert_eq!(noted(&log), expected);
}

#[tokio::test]
async fn closing_does_not_wait_and_holds_for_the_file_at_work() {
    let (fake, log, word) = Fake::new();
    let amsi = fake.scanner();
    let (scanned, ()) = tokio::join!(amsi.scan(sample("slow", 1)), async {
        reached(&log, "slow").await;
        amsi.close().await;
        word.send(()).expect("the thread waits");
    });
    assert_eq!(scanned, Scanned::Clear);
    calls(
        &log,
        &[
            "initialize rCommander 1.0",
            "open session",
            "scan slow",
            "close session",
            "uninitialize",
        ],
    )
    .await;
}
