//! A server's own copy (RC-130-87) against the in-process server, which counts the contents that
//! crossed the line, takes its time, refuses and loses the connection in the middle.

use rc_vfs::Vfs;

use super::*;
use crate::{
    sftp::{SftpLimits, vfs::tests::Fixture},
    testkit::{SftpFaults, SftpServe},
};

const MIB: u64 = 1 << 20;

async fn copying() -> (Fixture, SftpFaults) {
    copying_with(|_| {}).await
}

async fn copying_with(adjust: impl FnOnce(&mut SftpServe)) -> (Fixture, SftpFaults) {
    let mut faults = SftpFaults::default();
    let fixture = Fixture::start(|serve| {
        serve.copy_data = true;
        adjust(serve);
        faults = serve.faults.clone();
    })
    .await;
    (fixture, faults)
}

/// `len` bytes that repeat in no piece.
fn contents(len: u64) -> Vec<u8> {
    (0..len)
        .map(|at| u8::try_from((at ^ (at >> 11)) % 251).unwrap_or(0))
        .collect()
}

async fn copy(vfs: &SftpVfs, from: &str, to: &str) -> Result<u64> {
    let watch = Arc::new(CopyWatch::new());
    vfs.copy_file(Path::new(from), Path::new(to), watch).await
}

fn milliseconds(count: u64) -> Duration {
    Duration::from_millis(count)
}

#[test]
fn a_quick_server_gets_larger_pieces_up_to_the_bound() {
    let mut pace = Pace::new();
    pace.answered(milliseconds(1));
    let mut sizes = vec![pace.piece];
    for _ in 0..8 {
        pace.copied(milliseconds(5));
        sizes.push(pace.piece);
    }
    let expected = [1, 2, 4, 8, 16, 32, 32, 32, 32].map(|size| size * MIB);
    assert_eq!(sizes, expected);
}

#[test]
fn a_slow_server_gets_smaller_pieces_and_never_an_empty_one() {
    let mut pace = Pace::new();
    pace.answered(milliseconds(0));
    pace.copied(milliseconds(1000));
    assert_eq!(pace.piece, MIB / 4, "a quarter in the time meant");
    pace.copied(milliseconds(200));
    assert_eq!(pace.piece, MIB / 4, "within the aim it stays");
    for _ in 0..10 {
        pace.copied(Duration::from_secs(20));
    }
    assert_eq!(pace.piece, STEP);
    pace.copied(Duration::from_secs(u64::MAX));
    assert_eq!(pace.piece, STEP);
}

/// The way there and back is not the server's work: a far server gets large pieces too.
#[test]
fn a_long_way_to_the_server_does_not_make_pieces_small() {
    let mut pace = Pace::new();
    pace.answered(milliseconds(400));
    pace.copied(milliseconds(410));
    assert_eq!(pace.piece, 2 * MIB);
}

#[test]
fn a_request_is_two_handles_and_three_numbers() {
    let data = request(&"ab".into(), 5, 7, &"c".into());
    let expected = [
        &[0, 0, 0, 2, b'a', b'b'][..],
        &5_u64.to_be_bytes(),
        &7_u64.to_be_bytes(),
        &[0, 0, 0, 1, b'c'],
        &5_u64.to_be_bytes(),
    ]
    .concat();
    assert_eq!(data, expected);
}

#[tokio::test]
async fn the_server_copies_and_no_contents_cross_the_line() {
    let (fixture, faults) = copying().await;
    let bytes = contents(5 * MIB + 17);
    std::fs::write(fixture.local("big.bin"), &bytes).expect("source");
    let (vfs, _session) = fixture.vfs().await;

    let watch = Arc::new(CopyWatch::new());
    let copied = vfs
        .copy_file(
            Path::new("/big.bin"),
            Path::new("/copy.bin"),
            Arc::clone(&watch),
        )
        .await
        .expect("copied");

    assert_eq!(copied, bytes.len() as u64);
    assert_eq!(watch.copied(), copied);
    assert!(std::fs::read(fixture.local("copy.bin")).expect("copy") == bytes);
    assert_eq!(faults.contents(), (0, 0), "nothing was read or written");
    let pieces = faults.pieces();
    assert_eq!(pieces[0], (0, FIRST_PIECE), "a small one first");
    let mut end = 0;
    for (offset, length) in &pieces {
        assert_eq!(*offset, end, "one after the other: {pieces:?}");
        assert!((1..=MAX_PIECE).contains(length), "{pieces:?}");
        end += length;
    }
    assert_eq!(end, copied, "never more than there is, nor the open end");
}

#[tokio::test]
async fn an_empty_file_is_copied_without_a_piece() {
    let (fixture, faults) = copying().await;
    std::fs::write(fixture.local("empty"), b"").expect("source");
    let (vfs, _session) = fixture.vfs().await;
    assert_eq!(copy(&vfs, "/empty", "/copy").await.expect("copied"), 0);
    assert!(fixture.local("copy").exists());
    assert!(faults.pieces().is_empty());
}

#[tokio::test]
async fn a_server_without_it_is_unsupported_and_untouched() {
    let (fixture, faults) = copying_with(|serve| serve.copy_data = false).await;
    std::fs::write(fixture.local("a.bin"), contents(MIB)).expect("source");
    let (vfs, _session) = fixture.vfs().await;
    let refused = copy(&vfs, "/a.bin", "/b.bin").await;
    assert!(
        matches!(refused, Err(VfsError::Unsupported { .. })),
        "{refused:?}"
    );
    assert!(!fixture.local("b.bin").exists());
    assert!(faults.pieces().is_empty());
}

#[tokio::test]
async fn what_is_no_file_or_there_already_is_refused() {
    let (fixture, _faults) = copying().await;
    std::fs::write(fixture.local("a.bin"), contents(MIB)).expect("source");
    std::fs::write(fixture.local("there"), b"old").expect("target");
    std::fs::create_dir(fixture.local("dir")).expect("folder");
    let (vfs, _session) = fixture.vfs().await;

    let taken = copy(&vfs, "/a.bin", "/there").await;
    assert!(
        matches!(taken, Err(VfsError::AlreadyExists { .. })),
        "{taken:?}"
    );
    assert_eq!(std::fs::read(fixture.local("there")).expect("old"), b"old");
    // The source under its own name: the same refusal, so it is never its own target.
    let itself = copy(&vfs, "/a.bin", "/a.bin").await;
    assert!(
        matches!(itself, Err(VfsError::AlreadyExists { .. })),
        "{itself:?}"
    );
    assert!(std::fs::read(fixture.local("a.bin")).expect("whole") == contents(MIB));
    let missing = copy(&vfs, "/gone", "/new").await;
    assert!(
        matches!(missing, Err(VfsError::NotFound { .. })),
        "{missing:?}"
    );
    #[cfg(unix)]
    {
        let folder = copy(&vfs, "/dir", "/new").await;
        assert!(
            matches!(folder, Err(VfsError::IsADirectory { .. })),
            "{folder:?}"
        );
    }
    assert!(!fixture.local("new").exists());
}

/// A link under the target's name is not written through, wherever it leads.
#[cfg(unix)]
#[tokio::test]
async fn a_link_at_the_target_is_refused() {
    let (fixture, faults) = copying().await;
    std::fs::write(fixture.local("a.bin"), contents(MIB)).expect("source");
    std::os::unix::fs::symlink(fixture.local("a.bin"), fixture.local("link")).expect("link");
    std::os::unix::fs::symlink(fixture.local("gone"), fixture.local("dangling")).expect("link");
    let (vfs, _session) = fixture.vfs().await;
    for name in ["/link", "/dangling"] {
        let refused = copy(&vfs, "/a.bin", name).await;
        assert!(
            matches!(refused, Err(VfsError::AlreadyExists { .. })),
            "{refused:?}"
        );
    }
    assert!(!fixture.local("gone").exists());
    assert!(faults.pieces().is_empty());
}

#[tokio::test]
async fn a_first_piece_refused_is_unsupported_and_leaves_nothing() {
    let (fixture, faults) = copying().await;
    std::fs::write(fixture.local("a.bin"), contents(2 * MIB)).expect("source");
    let (vfs, _session) = fixture.vfs().await;
    faults.refuse_copy_after(0);
    let refused = copy(&vfs, "/a.bin", "/b.bin").await;
    assert!(
        matches!(refused, Err(VfsError::Unsupported { .. })),
        "{refused:?}"
    );
    assert!(!fixture.local("b.bin").exists());
    assert!(!vfs.is_closed());
}

#[tokio::test]
async fn a_refusal_in_the_middle_is_an_error_and_leaves_nothing() {
    let (fixture, faults) = copying().await;
    std::fs::write(fixture.local("a.bin"), contents(5 * MIB)).expect("source");
    let (vfs, _session) = fixture.vfs().await;
    faults.refuse_copy_after(1);
    let refused = copy(&vfs, "/a.bin", "/b.bin").await;
    assert!(matches!(refused, Err(VfsError::Io { .. })), "{refused:?}");
    assert!(!fixture.local("b.bin").exists());
    assert!(!vfs.is_closed(), "the connection is fine");
    copy(&vfs, "/a.bin", "/b.bin").await.expect("the next one");
}

/// The old session is asked for nothing more: what it wrote is the caller's to remove.
#[tokio::test]
async fn a_lost_connection_leaves_its_start_to_the_caller() {
    let (fixture, faults) = copying().await;
    std::fs::write(fixture.local("a.bin"), contents(5 * MIB)).expect("source");
    let (vfs, _session) = fixture.vfs().await;
    faults.lose_copy_after(1);
    let lost = copy(&vfs, "/a.bin", "/b.bin").await.expect_err("lost");
    assert_eq!(
        SftpError::from_vfs(&lost).map(SftpError::code),
        Some("connection_lost")
    );
    assert!(vfs.is_closed());
    assert!(fixture.local("b.bin").exists());
}

/// Each piece has the request timeout for itself: a copy may take longer than that altogether.
#[tokio::test]
async fn a_copy_may_take_longer_than_one_request() {
    let (fixture, faults) = copying().await;
    std::fs::write(fixture.local("a.bin"), contents(4 * MIB)).expect("source");
    let limits = SftpLimits {
        request_timeout: Duration::from_secs(1),
        ..SftpLimits::default()
    };
    let (vfs, _session) = fixture.vfs_with(limits).await;
    faults.slow_copies(milliseconds(300));
    let begun = std::time::Instant::now();
    copy(&vfs, "/a.bin", "/b.bin").await.expect("copied");
    assert!(begun.elapsed() > Duration::from_secs(1));
    assert!(faults.pieces().len() > 3, "{:?}", faults.pieces());
}

/// Runs a copy of a source of `len` bytes on a server that takes a while for each piece, and
/// `meanwhile` as soon as the first is at work.
async fn changing(
    len: u64,
    meanwhile: impl FnOnce(&Fixture, &CopyWatch),
) -> (Fixture, SftpFaults, Result<u64>) {
    let (fixture, faults) = copying().await;
    std::fs::write(fixture.local("a.bin"), contents(len)).expect("source");
    let (vfs, _session) = fixture.vfs().await;
    faults.slow_copies(milliseconds(300));
    let watch = Arc::new(CopyWatch::new());
    let copying = vfs.copy_file(Path::new("/a.bin"), Path::new("/b.bin"), Arc::clone(&watch));
    let change = async {
        while faults.pieces().is_empty() {
            tokio::time::sleep(milliseconds(5)).await;
        }
        meanwhile(&fixture, &watch);
    };
    let (copied, ()) = tokio::join!(copying, change);
    (fixture, faults, copied)
}

#[tokio::test]
async fn a_source_that_grows_is_followed_to_its_end() {
    let (fixture, _faults, copied) = changing(2 * MIB, |fixture, _| {
        use std::io::Write as _;
        let mut source = std::fs::OpenOptions::new()
            .append(true)
            .open(fixture.local("a.bin"))
            .expect("source");
        source.write_all(b"and more").expect("grows");
    })
    .await;
    assert_eq!(copied.expect("copied"), 2 * MIB + 8);
    let (from, to) = (fixture.local("a.bin"), fixture.local("b.bin"));
    assert!(std::fs::read(from).expect("source") == std::fs::read(to).expect("copy"));
}

#[tokio::test]
async fn a_source_that_gets_shorter_fails_the_copy() {
    let (fixture, _faults, copied) = changing(3 * MIB, |fixture, _| {
        let source = std::fs::OpenOptions::new()
            .write(true)
            .open(fixture.local("a.bin"))
            .expect("source");
        source.set_len(MIB / 2).expect("shorter");
    })
    .await;
    assert!(matches!(copied, Err(VfsError::Io { .. })), "{copied:?}");
    assert!(!fixture.local("b.bin").exists());
}

#[tokio::test]
async fn a_cancel_ends_it_after_the_piece_at_work_and_leaves_nothing() {
    let (fixture, faults, copied) = changing(8 * MIB, |_, watch| watch.cancel()).await;
    assert!(
        matches!(copied, Err(VfsError::Cancelled { .. })),
        "{copied:?}"
    );
    assert_eq!(faults.pieces().len(), 1);
    assert!(!fixture.local("b.bin").exists());
}

/// Given up without a word - its future dropped - a copy still closes and removes what it made.
#[tokio::test]
async fn a_copy_let_go_removes_its_start() {
    let (fixture, faults) = copying().await;
    std::fs::write(fixture.local("a.bin"), contents(8 * MIB)).expect("source");
    let (vfs, _session) = fixture.vfs().await;
    faults.slow_copies(milliseconds(200));
    let given_up = tokio::time::timeout(milliseconds(300), copy(&vfs, "/a.bin", "/b.bin")).await;
    assert!(given_up.is_err(), "still at it");
    for _ in 0..200 {
        if !fixture.local("b.bin").exists() {
            return;
        }
        tokio::time::sleep(milliseconds(20)).await;
    }
    panic!("the start of the copy stayed");
}

#[cfg(unix)]
#[tokio::test]
async fn it_is_owner_only_until_it_is_complete_and_no_more_than_the_watch_allows() {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = |path: std::path::PathBuf| {
        let found = std::fs::metadata(path).expect("there").permissions();
        found.mode() & 0o7777
    };
    let mut during = 0;
    let (fixture, _faults, copied) = changing(MIB, |fixture, _| {
        during = mode(fixture.local("b.bin"));
    })
    .await;
    copied.expect("copied");
    assert_eq!(during, UPLOAD_MODE);
    assert_eq!(mode(fixture.local("b.bin")), 0o644, "as an upload");

    let (vfs, _session) = fixture.vfs().await;
    let private = Arc::new(CopyWatch::made_with(Some(0o600)));
    vfs.copy_file(Path::new("/a.bin"), Path::new("/private"), private)
        .await
        .expect("copied");
    assert_eq!(mode(fixture.local("private")), 0o600);
}

/// RC-130-87: a rename onto another file system of the server says that it is one, so that a move
/// copies; a server that does not tell them apart answers as before.
#[tokio::test]
async fn a_rename_onto_another_file_system_says_so() {
    for told in [true, false] {
        let (fixture, _faults) = copying_with(|serve| {
            serve.mounted = told.then(|| "/disk".to_owned());
        })
        .await;
        std::fs::create_dir(fixture.local("disk")).expect("mount");
        std::fs::write(fixture.local("a.bin"), b"a").expect("source");
        std::fs::write(fixture.local("disk/there"), b"old").expect("target");
        let (vfs, _session) = fixture.vfs().await;
        let moved = vfs
            .rename(Path::new("/a.bin"), Path::new("/disk/b.bin"))
            .await;
        if !told {
            moved.expect("one file system");
            continue;
        }
        assert!(
            matches!(&moved, Err(VfsError::Io { source, .. })
                if source.kind() == std::io::ErrorKind::CrossesDevices),
            "{moved:?}"
        );
        let taken = vfs
            .rename(Path::new("/a.bin"), Path::new("/disk/there"))
            .await;
        assert!(
            matches!(taken, Err(VfsError::AlreadyExists { .. })),
            "{taken:?}"
        );
        assert!(fixture.local("a.bin").exists(), "nothing moved");
    }
}
