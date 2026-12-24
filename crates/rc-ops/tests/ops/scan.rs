//! The virus check as a job (RC-130-62): each file with its result, and nothing that failed taken for
//! "no finding". How it stops is `scan_stop.rs`.

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use rc_ops::{Backend, FoundBy, JobState, MAX_REPORT_LINES, ReadGuard, ReadGuards, ScanResult};
use rc_scan::{Info, Reason, Sample, Scanned, Scanner, test_pattern, testing::FakeScanner};
use rc_vfs::BackendId;

use crate::support::{
    Harness,
    odd::{Odd, Oddity},
    scans::{Switch, check, report, result, started},
    write,
};

#[tokio::test]
async fn each_file_of_a_folder_has_its_own_result() {
    let odd = Odd::new(&[
        ("link", Oddity::Link),
        ("pipe", Oddity::Pipe),
        ("cloud.doc", Oddity::CloudOnly),
        ("cloud", Oddity::CloudOnly),
        ("closed.txt", Oddity::Unreadable),
        ("gone.txt", Oddity::Gone),
        ("touched.txt", Oddity::Touched),
        ("short.txt", Oddity::Short),
        ("touched-bad.txt", Oddity::Touched),
    ]);
    for name in [
        "link",
        "pipe",
        "cloud.doc",
        "cloud/inside.txt",
        "closed.txt",
        "gone.txt",
        "touched.txt",
        "short.txt",
        "good.txt",
        "sub/deep.txt",
    ] {
        write(&odd.fs, &format!("/dir/{name}"), b"harmless").await;
    }
    for name in ["bad.txt", "touched-bad.txt"] {
        write(&odd.fs, &format!("/dir/{name}"), &test_pattern()).await;
    }
    write(&odd.fs, "/dir/large.bin", &[7; 200]).await;
    let scanner = Arc::new(FakeScanner::default().limit(100));
    let (harness, _switch) = started(&scanner, &odd);

    let job = harness.run(check(&["/dir"])).await;

    assert_eq!(job.state, JobState::Completed, "{job:?}");
    assert!(job.failures.is_empty(), "{job:?}");
    let report = report(&job);
    let found = ScanResult::Found {
        name: Some("Test-Pattern".to_owned()),
        by: FoundBy::Scanner,
    };
    // A finding stays one, though the file changed while it was read.
    for name in ["bad.txt", "touched-bad.txt"] {
        assert_eq!(result(report, name), &found, "{name}");
    }
    for name in ["good.txt", "deep.txt"] {
        assert_eq!(result(report, name), &ScanResult::Clear, "{name}");
    }
    for (name, reason) in [
        ("link", Reason::Link),
        ("pipe", Reason::NotAFile),
        ("cloud.doc", Reason::CloudOnly),
        ("cloud", Reason::CloudOnly),
        ("closed.txt", Reason::Unreadable),
        ("gone.txt", Reason::Vanished),
        ("touched.txt", Reason::Changed),
        ("short.txt", Reason::Changed),
        ("large.bin", Reason::TooLarge),
    ] {
        assert_eq!(result(report, name), &reason.into(), "{name}");
    }
    let counts = &report.counts;
    assert_eq!((counts.found, counts.clear, counts.unchecked), (2, 2, 9));
    assert_eq!((report.lines.len(), report.omitted), (13, 0));
    assert_eq!(report.scanner.as_ref().map(|info| info.limit), Some(100));
    assert_eq!((report.stopped, report.trial), (None, None));

    let opened = odd.opened();
    for name in ["link", "pipe", "cloud.doc", "inside.txt", "large.bin"] {
        assert!(!opened.contains(&name.to_owned()), "{name} was opened");
    }
    assert!(!odd.listed().contains(&"cloud".to_owned()), "was fetched");
    assert_eq!(job.progress.files_done, job.progress.files_total);
    assert_eq!(scanner.closes(), 1, "nothing is left open");
    // The scanner gets the name alone, no folder.
    assert!(
        scanner
            .asked()
            .iter()
            .all(|asked| !asked.name.contains('/'))
    );
}

/// A file another program holds has a line of its own, and the files beside it are checked. Only
/// Windows says that it is held; elsewhere it is one that cannot be read.
#[tokio::test]
async fn a_held_file_keeps_its_state_and_the_others_are_checked() {
    let odd = Odd::new(&[("held.txt", Oddity::Held)]);
    for name in ["a.txt", "held.txt", "z.txt"] {
        write(&odd.fs, &format!("/dir/{name}"), b"harmless").await;
    }
    let scanner = Arc::new(FakeScanner::default());
    let (harness, _switch) = started(&scanner, &odd);
    let job = harness.run(check(&["/dir"])).await;
    assert_eq!(job.state, JobState::Completed, "{job:?}");
    let report = report(&job);
    let reason = if cfg!(windows) {
        Reason::Locked
    } else {
        Reason::Unreadable
    };
    assert_eq!(result(report, "held.txt"), &reason.into());
    for name in ["a.txt", "z.txt"] {
        assert_eq!(result(report, name), &ScanResult::Clear, "{name}");
    }
    assert_eq!((report.counts.clear, report.counts.unchecked), (2, 1));
    let asked: Vec<String> = scanner.asked().into_iter().map(|had| had.name).collect();
    assert_eq!(asked, ["a.txt", "z.txt"]);
}

/// The same with a real file, opened as a program that shares it with nobody opens it.
#[cfg(windows)]
#[tokio::test]
async fn a_file_another_program_holds_is_locked() {
    use std::os::windows::fs::OpenOptionsExt as _;

    use crate::support::scans::{check_of, started_on};

    let dir = tempfile::tempdir().expect("temp dir");
    for name in ["a.txt", "held.txt"] {
        std::fs::write(dir.path().join(name), b"harmless").expect("write");
    }
    let held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(dir.path().join("held.txt"))
        .expect("held");
    let scanner = Arc::new(FakeScanner::default());
    let files = Arc::new(rc_vfs::LocalFs::new());
    let (harness, _switch) = started_on(BackendId::Local, &scanner, files);
    let marked = vec![rc_vfs::VfsPath::local(dir.path())];
    let job = harness.run(check_of(marked, false)).await;
    let report = report(&job);
    assert_eq!(result(report, "held.txt"), &Reason::Locked.into());
    assert_eq!(result(report, "a.txt"), &ScanResult::Clear);
    drop(held);
}

#[tokio::test]
async fn every_reason_the_scanner_gives_is_not_checked() {
    for reason in Reason::ALL {
        let odd = Odd::new(&[]);
        write(&odd.fs, "/a.txt", b"harmless").await;
        let scanner = FakeScanner::default().answer("a.txt", Scanned::Unchecked(reason));
        let (harness, _switch) = started(&Arc::new(scanner), &odd);
        let job = harness.run(check(&["/a.txt"])).await;
        let report = report(&job);
        assert_eq!(report.counts.clear, 0, "{reason:?}");
        assert_eq!(report.counts.of(reason), 1, "{reason:?}");
    }
}

#[tokio::test]
async fn a_check_without_a_scanner_fails_and_opens_nothing() {
    let odd = Odd::new(&[]);
    write(&odd.fs, "/a.txt", b"harmless").await;
    let harness = Harness::start();
    harness
        .queue
        .register(BackendId::Memory(1), Backend::new(Arc::new(odd.clone())));
    let refused = harness.queue.submit(check(&["/a.txt"]));
    assert_eq!(
        refused.map_err(|error| error.code()).err(),
        Some("scan_no_scanner")
    );

    let missing = Arc::new(FakeScanner::missing(Reason::ScannerRefused));
    let (harness, _switch) = started(&missing, &odd);
    let job = harness.run(check(&["/a.txt"])).await;
    assert_eq!(job.state, JobState::Failed);
    assert_eq!(job.failures[0].code, "scan_no_scanner");
    assert_eq!(job.failures[0].reason, Some(Reason::ScannerRefused));
    assert!(job.report.is_none());
    assert!(odd.opened().is_empty());
}

/// Answers a number of times, then fails for good; `info` keeps answering, or fails too.
struct Dying {
    answers: AtomicUsize,
    gone: bool,
    scans: AtomicUsize,
}

#[async_trait]
impl Scanner for Dying {
    async fn info(&self) -> Result<Info, Reason> {
        if self.gone && self.answers.load(Ordering::SeqCst) == 0 {
            return Err(Reason::NoScanner);
        }
        FakeScanner::default().info().await
    }

    async fn scan(&self, _sample: Sample) -> Scanned {
        self.scans.fetch_add(1, Ordering::SeqCst);
        let left = self.answers.load(Ordering::SeqCst);
        if left == 0 {
            return Scanned::Unchecked(Reason::ScannerAnswer);
        }
        self.answers.store(left - 1, Ordering::SeqCst);
        Scanned::Clear
    }
}

#[tokio::test]
async fn a_scanner_that_falls_silent_is_tried_anew_once_and_then_given_up() {
    // The daemon is gone: found out at the second file. Or it is there and only fails: asked again
    // for the second file, once for the third, never after that.
    for (gone, scans, reason) in [
        (true, 2, Reason::NoScanner),
        (false, 4, Reason::ScannerAnswer),
    ] {
        let odd = Odd::new(&[]);
        for name in ["1", "2", "3", "4", "5"] {
            write(&odd.fs, &format!("/dir/{name}"), b"harmless").await;
        }
        let dying = Arc::new(Dying {
            answers: AtomicUsize::new(1),
            gone,
            scans: AtomicUsize::new(0),
        });
        let harness = Harness::start();
        harness
            .queue
            .register(BackendId::Memory(1), Backend::new(Arc::new(odd.clone())));
        harness
            .queue
            .set_scans(Switch::on(Arc::clone(&dying) as Arc<dyn Scanner>));
        let job = harness.run(check(&["/dir"])).await;
        assert_eq!(job.state, JobState::Completed);
        let report = report(&job);
        assert_eq!((report.counts.clear, report.counts.unchecked), (1, 4));
        assert_eq!(report.counts.of(reason), 4, "{:?}", report.counts);
        assert_eq!(dying.scans.load(Ordering::SeqCst), scans, "gone: {gone}");
    }
}

/// Refuses every file named `id_rsa`, for every job.
struct NoKeys;

impl ReadGuards for NoKeys {
    fn applies(&self) -> bool {
        true
    }
    fn guard(&self, _backend: &BackendId) -> ReadGuard {
        Arc::new(|path: &Path| path.ends_with("id_rsa").then_some("a key"))
    }
}

#[tokio::test]
async fn an_agents_check_opens_no_file_kept_from_it() {
    let odd = Odd::new(&[]);
    for name in ["a.txt", "id_rsa"] {
        write(&odd.fs, &format!("/dir/{name}"), b"harmless").await;
    }
    let scanner = Arc::new(FakeScanner::default());
    let (harness, _switch) = started(&scanner, &odd);
    harness.queue.set_read_guards(Arc::new(NoKeys));
    let job = harness.run(check(&["/dir"])).await;
    let report = report(&job);
    assert_eq!(result(report, "id_rsa"), &Reason::KeptFromAgents.into());
    assert_eq!(report.counts.clear, 1);
    assert_eq!(odd.opened(), ["a.txt"]);
}

#[tokio::test]
async fn twenty_thousand_files_keep_ten_thousand_lines_with_every_finding() {
    const FILES: usize = 20_000;
    let odd = Odd::new(&[]);
    for at in 0..FILES {
        let bytes = if at % 5_000 == 4_999 {
            test_pattern()
        } else {
            b"harmless".to_vec()
        };
        write(&odd.fs, &format!("/dir/{at:05}"), &bytes).await;
    }
    let (harness, _switch) = started(&Arc::new(FakeScanner::default()), &odd);
    let id = harness.queue.submit(check(&["/dir"])).expect("accepted").id;
    let job = tokio::time::timeout(Duration::from_secs(120), harness.queue.wait(id))
        .await
        .expect("ends")
        .expect("known");
    let report = report(&job);
    assert_eq!(report.lines.len(), MAX_REPORT_LINES);
    let found = |line: &&rc_ops::ScanLine| matches!(line.result, ScanResult::Found { .. });
    assert_eq!(report.lines.iter().filter(found).count(), 4);
    assert_eq!(report.counts.found, 4);
    assert_eq!(report.counts.clear, FILES as u64 - 4);
    assert_eq!(report.omitted, (FILES - MAX_REPORT_LINES) as u64);
}
