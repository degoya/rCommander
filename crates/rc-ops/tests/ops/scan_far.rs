//! The virus check of files on a server or a plugin's drive (RC-130-65): nothing is loaded before
//! the question about the amount is answered, and nothing read in part is "no finding".

use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use rc_ops::{
    Backend, JobChange, JobState, OpsError, Question, ReadGuard, ReadGuards, Reconnect,
    RetryPolicy, ScanResult,
};
use rc_scan::{Reason, testing::FakeScanner};
use rc_vfs::{BackendId, Entry, MemoryFs, ReadStream, Vfs, VfsError, VfsPath};
use tokio::io::AsyncReadExt as _;

use crate::support::{
    Harness,
    flaky::Flaky,
    odd::{Odd, Oddity},
    scans::{answering, check_of, report, result, started_on},
    write,
};

const SERVER: BackendId = BackendId::sftp(1);

fn at(id: &BackendId, path: &str) -> VfsPath {
    VfsPath {
        backend: id.clone(),
        path: path.into(),
    }
}

/// `/dir` with two small files, one over the limit of 100 bytes and a link.
async fn folder() -> Odd {
    let odd = Odd::new(&[("link", Oddity::Link)]);
    write(&odd.fs, "/dir/a.txt", &[1; 30]).await;
    write(&odd.fs, "/dir/b.txt", &[2; 50]).await;
    write(&odd.fs, "/dir/large.bin", &[3; 200]).await;
    write(&odd.fs, "/dir/link", &[4; 10]).await;
    odd
}

#[tokio::test]
async fn the_question_names_files_and_bytes_and_no_loads_nothing() {
    for load in [false, true] {
        let odd = folder().await;
        let scanner = Arc::new(FakeScanner::default().limit(100));
        let (harness, _switch) = started_on(SERVER, &scanner, Arc::new(odd.clone()));
        let asked = answering(&harness, load);
        let job = harness
            .run(check_of(vec![at(&SERVER, "/dir")], false))
            .await;

        let asked = asked.lock().expect("asked").clone();
        assert_eq!(asked.len(), 1);
        let volume = &asked[0];
        assert_eq!(volume.place, at(&SERVER, "/dir"));
        assert_eq!((volume.files, volume.bytes), (2, 80));
        assert_eq!((volume.unsized_files, volume.limit), (0, 100));
        assert_eq!((volume.larger_files, volume.larger_bytes), (1, 200));
        assert!(!volume.archives);

        let report = report(&job);
        assert_eq!(result(report, "link"), &Reason::Link.into());
        if load {
            assert_eq!(job.state, JobState::Completed);
            assert_eq!(odd.opened(), ["a.txt", "b.txt"]);
            assert_eq!(result(report, "large.bin"), &Reason::TooLarge.into());
            assert_eq!(report.counts.clear, 2);
        } else {
            assert_eq!(job.state, JobState::Cancelled);
            assert!(odd.opened().is_empty(), "{:?}", odd.opened());
            assert!(scanner.asked().is_empty());
            assert_eq!(report.counts.clear, 0);
            assert_eq!(report.counts.of(Reason::Cancelled), 3);
        }
    }
}

#[tokio::test]
async fn switching_off_closes_the_question_and_loads_nothing() {
    let odd = folder().await;
    let scanner = Arc::new(FakeScanner::default().limit(100));
    let (harness, _switch) = started_on(SERVER, &scanner, Arc::new(odd.clone()));
    harness.on_event(|queue, event| {
        if let JobChange::Question { question, .. } = &event.change {
            assert!(matches!(question, Question::ScanVolume(_)));
            queue.stop_scans();
        }
    });
    let job = harness
        .run(check_of(vec![at(&SERVER, "/dir")], false))
        .await;
    assert_eq!(job.state, JobState::Cancelled);
    assert!(job.question.is_none());
    let report = report(&job);
    assert_eq!(report.stopped, Some(Reason::SwitchedOff));
    assert_eq!(report.counts.of(Reason::SwitchedOff), 3);
    assert!(odd.opened().is_empty());
}

#[tokio::test]
async fn a_file_over_the_limit_alone_is_too_large_without_a_question() {
    let odd = folder().await;
    let scanner = Arc::new(FakeScanner::default().limit(100));
    let (harness, _switch) = started_on(SERVER, &scanner, Arc::new(odd.clone()));
    let source = at(&SERVER, "/dir/large.bin");
    let job = harness.run(check_of(vec![source], false)).await;
    assert_eq!(job.state, JobState::Completed);
    let asked = harness
        .changes(job.id)
        .iter()
        .any(|change| matches!(change, JobChange::Question { .. }));
    assert!(!asked);
    assert_eq!(result(report(&job), "large.bin"), &Reason::TooLarge.into());
    assert!(odd.opened().is_empty());
}

/// States the size 0 for every file, as a plugin's drive that does not know it.
struct Unsaid {
    fs: MemoryFs,
    /// A reading from the start ends quietly after so many bytes.
    ends_after: u64,
    /// So does the second one, from there.
    says_more: bool,
}

fn unsaid(entry: Entry) -> Entry {
    Entry { size: 0, ..entry }
}

#[async_trait]
impl rc_vfs::testing::Forward for Unsaid {
    fn inner(&self) -> &dyn Vfs {
        &self.fs
    }
    async fn open_read(&self, path: &Path) -> rc_vfs::Result<ReadStream> {
        let whole = Vfs::open_read(&self.fs, path).await?;
        Ok(Box::new(whole.take(self.ends_after)))
    }
    async fn open_read_at(&self, path: &Path, offset: u64) -> rc_vfs::Result<ReadStream> {
        if self.says_more {
            return Vfs::open_read_at(&self.fs, path, offset).await;
        }
        Err(VfsError::Unsupported {
            path: path.to_path_buf(),
            operation: "reading from an offset",
        })
    }
    async fn list(&self, dir: &Path) -> rc_vfs::Result<Vec<Entry>> {
        let entries = Vfs::list(&self.fs, dir).await?;
        Ok(entries.into_iter().map(unsaid).collect())
    }
    async fn stat(&self, path: &Path) -> rc_vfs::Result<Entry> {
        Ok(unsaid(Vfs::stat(&self.fs, path).await?))
    }
}

#[tokio::test]
async fn without_a_size_the_question_says_so_and_the_reading_ends_at_the_limit() {
    let fs = MemoryFs::new();
    write(&fs, "/dir/large.bin", &[1; 20_000]).await;
    write(&fs, "/dir/small.txt", &[2; 40]).await;
    let drive = drive();
    let scanner = Arc::new(FakeScanner::default().limit(100));
    let unsaid = Unsaid {
        fs,
        ends_after: u64::MAX,
        says_more: true,
    };
    let (harness, _switch) = started_on(drive.clone(), &scanner, Arc::new(unsaid));
    let asked = answering(&harness, true);
    let job = harness.run(check_of(vec![at(&drive, "/dir")], false)).await;
    let volume = asked.lock().expect("asked")[0].clone();
    assert_eq!((volume.files, volume.unsized_files), (2, 2));
    assert_eq!(volume.bytes, 0);
    let report = report(&job);
    assert_eq!(result(report, "large.bin"), &Reason::TooLarge.into());
    assert_eq!(result(report, "small.txt"), &ScanResult::Clear);
}

fn drive() -> BackendId {
    BackendId::Plugin {
        plugin: "test".to_owned(),
        connection_id: None,
    }
}

/// A drive that knows no size and breaks off in the middle of a file as if it ended there: what is
/// behind is asked for, and a file with more, or a drive that cannot say, has no "no finding".
#[tokio::test]
async fn a_quiet_break_without_a_size_is_never_no_finding() {
    for (ends_after, says_more, expected) in [
        (20, true, ScanResult::from(Reason::Unreadable)),
        (40, false, Reason::Unreadable.into()),
        (40, true, ScanResult::Clear),
    ] {
        let fs = MemoryFs::new();
        write(&fs, "/dir/a.txt", &[2; 40]).await;
        let unsaid = Unsaid {
            fs,
            ends_after,
            says_more,
        };
        let scanner = Arc::new(FakeScanner::default());
        let (harness, _switch) = started_on(drive(), &scanner, Arc::new(unsaid));
        answering(&harness, true);
        let job = harness
            .run(check_of(vec![at(&drive(), "/dir")], false))
            .await;
        let case = format!("{ends_after}, {says_more}");
        assert_eq!(result(report(&job), "a.txt"), &expected, "{case}");
        assert_eq!(scanner.asked().len(), 1, "{case}");
    }
}

/// Three files on a server whose connection breaks in the middle of a file, `breaks` times.
async fn breaking(breaks: u32) -> (Harness, Flaky, Arc<FakeScanner>) {
    let server = Flaky::new(MemoryFs::new());
    for name in ["1", "2", "3"] {
        write(&server.fs, &format!("/dir/{name}"), &[7; 10_000]).await;
    }
    {
        let mut link = server.link();
        link.break_reads_after = Some(4096);
        link.read_breaks = breaks;
    }
    let scanner = Arc::new(FakeScanner::default());
    let (harness, _switch) = started_on(SERVER, &scanner, Arc::new(server.clone()));
    harness.queue.set_retry(RetryPolicy {
        attempts: 2,
        delay: Duration::from_millis(1),
    });
    answering(&harness, true);
    (harness, server, scanner)
}

#[tokio::test]
async fn a_break_in_the_middle_of_a_file_is_never_no_finding() {
    let (harness, server, scanner) = breaking(u32::MAX).await;
    let job = harness
        .run(check_of(vec![at(&SERVER, "/dir")], false))
        .await;
    assert_eq!(job.state, JobState::Completed, "{job:?}");
    let report = report(&job);
    assert_eq!(report.counts.clear, 0);
    assert_eq!(report.counts.of(Reason::Unreadable), 3);
    assert!(scanner.asked().is_empty(), "no half file is shown");
    // Three tries each for the first two, none for the third: the server is gone.
    assert_eq!(u32::MAX - server.link().read_breaks, 6);
}

#[tokio::test]
async fn after_a_break_the_file_is_read_again_from_its_start() {
    let (harness, _server, scanner) = breaking(2).await;
    let job = harness
        .run(check_of(vec![at(&SERVER, "/dir")], false))
        .await;
    assert_eq!(report(&job).counts.clear, 3);
    assert!(scanner.asked().iter().all(|asked| asked.len == 10_000));
    assert_eq!(job.progress.bytes_done, job.progress.bytes_total);
}

/// Opens another server than the one the check began on.
struct Moved(Mutex<bool>);

#[async_trait]
impl Reconnect for Moved {
    async fn reconnect(&self, _backend: &BackendId) -> Result<Arc<dyn Vfs>, OpsError> {
        *self.0.lock().expect("opened") = true;
        Ok(Arc::new(MemoryFs::new()))
    }
    fn server(&self, _backend: &BackendId) -> Option<String> {
        let opened = *self.0.lock().expect("opened");
        opened.then(|| "two".to_owned())
    }
}

#[tokio::test]
async fn a_server_that_is_another_one_ends_the_check_and_the_report_stays() {
    let (harness, server, _scanner) = breaking(1).await;
    harness.queue.register(
        SERVER,
        Backend::new(Arc::new(server)).on_server(Some("one".to_owned())),
    );
    harness
        .queue
        .set_reconnect(Arc::new(Moved(Mutex::new(false))));
    let job = harness
        .run(check_of(vec![at(&SERVER, "/dir")], false))
        .await;
    assert_eq!(job.state, JobState::Failed);
    assert_eq!(job.failures[0].code, "server_moved");
    let report = report(&job);
    assert_eq!(report.counts.of(Reason::Unreadable), 3);
    assert_eq!(report.counts.clear, 0);
}

/// Guards every job as an agent's and refuses nothing.
struct Agents;

impl ReadGuards for Agents {
    fn applies(&self) -> bool {
        true
    }
    fn guard(&self, _backend: &BackendId) -> ReadGuard {
        Arc::new(|_: &Path| None)
    }
}

#[tokio::test]
async fn an_agents_check_of_a_server_ends_without_a_question() {
    let odd = folder().await;
    let scanner = Arc::new(FakeScanner::default());
    let (harness, _switch) = started_on(SERVER, &scanner, Arc::new(odd.clone()));
    harness.queue.set_read_guards(Arc::new(Agents));
    let archive = VfsPath::archive(
        at(&SERVER, "/dir/a.zip"),
        rc_vfs::ArchiveFormat::Zip,
        "/x.txt",
    );
    for source in [at(&SERVER, "/dir"), archive] {
        let job = harness.run(check_of(vec![source], false)).await;
        assert_eq!(job.state, JobState::Failed);
        assert_eq!(job.failures[0].code, "unsupported");
    }
    assert!(odd.opened().is_empty() && odd.listed().is_empty());
    assert!(!scanner.touched());
}
