//! The virus check and archives (RC-130-65): encrypted ones are "not checked", entries are checked
//! one by one on request, and a hostile archive neither fills the memory nor writes anywhere.

use std::{path::Path, sync::Arc};

use rc_ops::{FoundBy, JobState, ReadGuard, ReadGuards, ScanReport, ScanResult};
use rc_scan::{Reason, Scanned, testing::FakeScanner};
use rc_vfs::{ArchiveFormat, ArchiveLimits, BackendId, MemoryFs, Vfs, VfsPath};

use crate::support::{
    flaky::Flaky,
    mem,
    odd::Odd,
    read,
    scans::{answering, check_of, report, result, started, started_on},
    write,
};

/// The files of `tree.zip`.
const TREE_FILES: usize = 8;

/// The archive backend's fixtures `names`, in `/dir`.
async fn fixtures(names: &[&str]) -> Odd {
    let odd = Odd::new(&[]);
    for name in names {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../rc-vfs/tests/fixtures/archives")
            .join(name);
        let bytes = std::fs::read(path).expect("the fixture");
        write(&odd.fs, &format!("/dir/{name}"), &bytes).await;
    }
    odd
}

/// The results of the entries of archives, each with the path inside.
fn entries(report: &ScanReport) -> Vec<(String, &ScanResult)> {
    report
        .lines
        .iter()
        .filter(|line| matches!(line.path.backend, BackendId::Archive { .. }))
        .map(|line| (line.path.path.to_string_lossy().into_owned(), &line.result))
        .collect()
}

#[tokio::test]
async fn an_encrypted_archive_is_not_checked_and_a_finding_stays() {
    let names = [
        "encrypted-aes.zip",
        "encrypted-zipcrypto.zip",
        "encrypted.7z",
        "encrypted-header.7z",
        "tree.zip",
        "tree.7z",
    ];
    let odd = fixtures(&names).await;
    let (harness, _switch) = started(&Arc::new(FakeScanner::default()), &odd);
    let job = harness.run(check_of(vec![mem(1, "/dir")], false)).await;
    let report_ = report(&job);
    for name in &names[..4] {
        assert_eq!(result(report_, name), &Reason::Encrypted.into(), "{name}");
    }
    for name in &names[4..] {
        assert_eq!(result(report_, name), &ScanResult::Clear, "{name}");
    }
    // Looked into from memory: every file was opened once.
    assert_eq!(odd.opened().len(), names.len());

    let found = Scanned::found("Test.Name");
    let scanner = FakeScanner::default()
        .answer("encrypted-aes.zip", found.clone())
        .answer("encrypted.7z", found);
    let (harness, _switch) = started(&Arc::new(scanner), &odd);
    let job = harness.run(check_of(vec![mem(1, "/dir")], false)).await;
    let report_ = report(&job);
    for name in ["encrypted-aes.zip", "encrypted.7z"] {
        assert!(matches!(
            result(report_, name),
            ScanResult::Found {
                by: FoundBy::Scanner,
                ..
            }
        ));
    }
    assert_eq!(report_.counts.of(Reason::Encrypted), 2);
}

/// Without UnRAR nobody can see whether a RAR archive holds encrypted files. What the scanner
/// found in it stays.
#[tokio::test]
async fn a_rar_archive_nobody_looked_into_is_not_no_finding() {
    let odd = fixtures(&[]).await;
    for name in ["a.rar", "b.rar"] {
        let head = b"Rar!\x1A\x07\x01\x00\x33\x92\xB5\xE5\x0A\x01\x05\x06";
        write(&odd.fs, &format!("/dir/{name}"), head).await;
    }
    let scanner = FakeScanner::default().answer("b.rar", Scanned::found("Test.Name"));
    let (harness, _switch) = started(&Arc::new(scanner), &odd);
    let job = harness.run(check_of(vec![mem(1, "/dir")], false)).await;
    let report = report(&job);
    assert_eq!(result(report, "a.rar"), &Reason::NotLookedInto.into());
    assert!(matches!(result(report, "b.rar"), ScanResult::Found { .. }));
    assert_eq!(report.counts.clear, 0);
}

#[tokio::test]
async fn each_entry_has_a_line_with_its_archive() {
    let odd = fixtures(&["tree.zip", "tree.tar.gz"]).await;
    let scanner = Arc::new(FakeScanner::default().answer("data.bin", Scanned::found("Test.Name")));
    let (harness, _switch) = started(&scanner, &odd);
    let job = harness.run(check_of(vec![mem(1, "/dir")], true)).await;
    assert_eq!(job.state, JobState::Completed, "{job:?}");
    let report = report(&job);
    let entries = entries(report);
    assert_eq!(entries.len(), 2 * TREE_FILES, "{entries:?}");
    let found = entries
        .iter()
        .filter(|(_, result)| matches!(result, ScanResult::Found { .. }));
    let found: Vec<&str> = found.map(|(path, _)| path.as_str()).collect();
    assert_eq!(
        found.len(),
        2,
        "the archives themselves show nothing: {found:?}"
    );
    assert_eq!(
        report.counts.total(),
        2 * TREE_FILES as u64 + 2,
        "the archives have their own lines"
    );
    assert_eq!(job.progress.files_done, job.progress.files_total);

    // The entries of one archive follow each other under one number.
    let asked = scanner.asked();
    let units: Vec<u64> = asked.iter().map(|asked| asked.unit).collect();
    let mut runs = units.clone();
    runs.dedup();
    assert_eq!(runs.len(), 4, "{units:?}");
}

#[tokio::test]
async fn encrypted_entries_are_not_checked_one_by_one_either() {
    let odd = fixtures(&["encrypted-aes.zip"]).await;
    let (harness, _switch) = started(&Arc::new(FakeScanner::default()), &odd);
    let job = harness.run(check_of(vec![mem(1, "/dir")], true)).await;
    let report = report(&job);
    let encrypted = ScanResult::from(Reason::Encrypted);
    assert_eq!(result(report, "encrypted-aes.zip"), &encrypted);
    assert_eq!(entries(report), [("/secret.txt".to_owned(), &encrypted)]);
    assert_eq!(report.counts.clear, 0);
}

/// The limits hold before anything is unpacked: the ratio of an entry and of a stream, entries
/// that share their data. What the scanner is given stays under its limit.
#[tokio::test]
async fn a_bomb_is_too_large_and_never_unpacked() {
    const LIMIT: u64 = 32 << 20;
    let names = ["bomb.zip", "bomb.tar.gz", "overlapping.zip"];
    let odd = fixtures(&names).await;
    let scanner = Arc::new(FakeScanner::default().limit(LIMIT));
    let (harness, _switch) = started(&scanner, &odd);
    harness.queue.set_archive_limits(ArchiveLimits {
        max_ratio: 10,
        ratio_threshold: 1 << 20,
        ..ArchiveLimits::default()
    });
    let job = harness.run(check_of(vec![mem(1, "/dir")], true)).await;
    assert_eq!(job.state, JobState::Completed, "{job:?}");
    let report = report(&job);
    let too_large = ScanResult::from(Reason::TooLarge);
    for name in ["bomb.tar.gz", "overlapping.zip"] {
        assert_eq!(result(report, name), &too_large, "{name}");
    }
    assert_eq!(result(report, "zeros.bin"), &too_large);
    let files = scanner.asked();
    assert_eq!(files.len(), names.len(), "only the files as they are");
    assert!(files.iter().all(|asked| asked.len < 1 << 20), "{files:?}");
}

/// An entry over the scanner's limit is never opened, whatever its archive's size is.
#[tokio::test]
async fn an_entry_over_the_limit_is_not_unpacked() {
    let odd = fixtures(&["bomb.zip"]).await;
    let scanner = Arc::new(FakeScanner::default());
    let (harness, _switch) = started(&scanner, &odd);
    let job = harness.run(check_of(vec![mem(1, "/dir")], true)).await;
    assert_eq!(result(report(&job), "zeros.bin"), &Reason::TooLarge.into());
    assert_eq!(scanner.asked().len(), 1);
}

#[tokio::test]
async fn unsafe_names_are_read_and_nothing_is_written() {
    let odd = fixtures(&["unsafe.zip"]).await;
    let scanner = Arc::new(FakeScanner::default());
    let (harness, _switch) = started(&scanner, &odd);
    let job = harness.run(check_of(vec![mem(1, "/dir")], true)).await;
    let report = report(&job);
    for name in ["evil.txt", "escape.txt", "unc.txt", "safe.txt"] {
        assert_eq!(result(report, name), &ScanResult::Clear, "{name}");
    }
    assert_eq!(result(report, "link"), &Reason::Link.into());
    // `../safe.txt` hides behind `safe.txt`: one line at the archive's root.
    let hidden = entries(report)
        .into_iter()
        .find(|(path, _)| path == "/")
        .expect("a line");
    assert_eq!(hidden.1, &Reason::Unreadable.into());
    assert!(
        scanner
            .asked()
            .iter()
            .all(|asked| !asked.name.contains('/'))
    );

    let left = Vfs::list(&odd.fs, Path::new("/dir")).await.expect("list");
    assert_eq!(left.len(), 1, "{left:?}");
    let root = Vfs::list(&odd.fs, Path::new("/")).await.expect("list");
    assert_eq!(root.len(), 1, "{root:?}");
}

#[tokio::test]
async fn marked_entries_of_an_archive_are_read_from_it() {
    let odd = fixtures(&["tree.zip", "encrypted.7z"]).await;
    let scanner = Arc::new(FakeScanner::default());
    let (harness, _switch) = started(&scanner, &odd);
    let inside = |path| VfsPath::archive(mem(1, "/dir/tree.zip"), ArchiveFormat::Zip, path);
    let sources = vec![inside("/hello.txt"), inside("/conformance")];
    let job = harness.run(check_of(sources, false)).await;
    let report_ = report(&job);
    let mut names: Vec<String> = entries(report_).into_iter().map(|(path, _)| path).collect();
    names.sort();
    assert_eq!(
        names,
        ["/conformance/a.txt", "/conformance/b.bin", "/hello.txt"]
    );
    assert_eq!(report_.counts.clear, 3);

    let locked = VfsPath::archive(mem(1, "/dir/encrypted.7z"), ArchiveFormat::SevenZ, "/");
    let job = harness.run(check_of(vec![locked], false)).await;
    let report = report(&job);
    assert_eq!((report.counts.clear, report.counts.unchecked), (0, 1));
    assert_eq!(result(report, "secret.txt"), &Reason::Encrypted.into());
}

/// On a server the question comes before the first byte of an archive, also for its list.
#[tokio::test]
async fn an_archive_on_a_server_is_asked_about_first() {
    let server = BackendId::sftp(1);
    let archive = VfsPath {
        backend: server.clone(),
        path: "/dir/tree.zip".into(),
    };
    let inside = VfsPath::archive(archive.clone(), ArchiveFormat::Zip, "/hello.txt");
    let odd = fixtures(&["tree.zip"]).await;
    let size = Vfs::stat(&odd.fs, Path::new("/dir/tree.zip"))
        .await
        .expect("stat")
        .size;
    for source in [archive.clone(), inside] {
        for load in [false, true] {
            let odd = fixtures(&["tree.zip"]).await;
            let scanner = Arc::new(FakeScanner::default());
            let (harness, _switch) = started_on(server.clone(), &scanner, Arc::new(odd.clone()));
            let asked = answering(&harness, load);
            let job = harness.run(check_of(vec![source.clone()], true)).await;
            let volume = asked.lock().expect("asked")[0].clone();
            assert_eq!(volume.place, archive);
            assert_eq!((volume.files, volume.bytes), (1, size));
            assert!(volume.archives);
            if load {
                assert_eq!(job.state, JobState::Completed, "{job:?}");
                assert!(result(report(&job), "hello.txt") == &ScanResult::Clear);
            } else {
                assert_eq!(job.state, JobState::Cancelled);
                assert!(odd.opened().is_empty(), "{:?}", odd.opened());
                assert!(scanner.asked().is_empty());
            }
        }
    }
}

/// A server that cannot seek, as FTP: the entries are checked all the same.
#[tokio::test]
async fn an_archive_on_a_server_without_seeking_is_looked_into() {
    let server = Flaky::new(MemoryFs::new());
    let local = fixtures(&["tree.zip"]).await;
    let bytes = read(&local.fs, "/dir/tree.zip").await;
    write(&server.fs, "/dir/tree.zip", &bytes).await;
    let id = BackendId::Ftp { connection_id: 1 };
    let scanner = Arc::new(FakeScanner::default());
    let (harness, _switch) = started_on(id.clone(), &scanner, Arc::new(server));
    answering(&harness, true);
    let source = VfsPath {
        backend: id,
        path: "/dir".into(),
    };
    let job = harness.run(check_of(vec![source], true)).await;
    assert_eq!(job.state, JobState::Completed, "{job:?}");
    let report = report(&job);
    assert_eq!(result(report, "tree.zip"), &ScanResult::Clear);
    assert_eq!(entries(report).len(), TREE_FILES);
    assert_eq!(report.counts.clear, TREE_FILES as u64 + 1);
    assert_eq!(job.progress.bytes_done, job.progress.bytes_total);
}

/// Keeps `kept` from every job.
struct Keeps(&'static str);

impl ReadGuards for Keeps {
    fn applies(&self) -> bool {
        true
    }
    fn guard(&self, _backend: &BackendId) -> ReadGuard {
        let kept = self.0;
        Arc::new(move |path: &Path| path.ends_with(kept).then_some("a key"))
    }
}

#[tokio::test]
async fn an_agent_gets_neither_a_kept_archive_nor_a_kept_entry() {
    let odd = fixtures(&["tree.zip"]).await;
    let whole = mem(1, "/dir");
    let inside = VfsPath::archive(mem(1, "/dir/tree.zip"), ArchiveFormat::Zip, "/");
    for source in [whole.clone(), inside] {
        let scanner = Arc::new(FakeScanner::default());
        let (harness, _switch) = started(&scanner, &odd);
        harness.queue.set_read_guards(Arc::new(Keeps("tree.zip")));
        let job = harness.run(check_of(vec![source], true)).await;
        let counts = &report(&job).counts;
        assert_eq!((counts.total(), counts.of(Reason::KeptFromAgents)), (1, 1));
        assert!(scanner.asked().is_empty());
    }
    assert!(odd.opened().is_empty());

    let scanner = Arc::new(FakeScanner::default());
    let (harness, _switch) = started(&scanner, &odd);
    harness.queue.set_read_guards(Arc::new(Keeps("hello.txt")));
    let job = harness.run(check_of(vec![whole], true)).await;
    let kept = ScanResult::from(Reason::KeptFromAgents);
    assert_eq!(result(report(&job), "hello.txt"), &kept);
    assert!(
        scanner
            .asked()
            .iter()
            .all(|asked| asked.name != "hello.txt")
    );
}

#[tokio::test]
async fn an_archive_in_an_archive_is_refused_as_a_place() {
    let (harness, _switch) = started(&Arc::new(FakeScanner::default()), &Odd::new(&[]));
    let outer = VfsPath::archive(mem(1, "/a.zip"), ArchiveFormat::Zip, "/b.zip");
    let nested = VfsPath::archive(outer, ArchiveFormat::Zip, "/c.txt");
    let refused = harness.queue.submit(check_of(vec![nested], false));
    assert_eq!(
        refused.map_err(|error| error.code()).err(),
        Some("unsupported")
    );
}
