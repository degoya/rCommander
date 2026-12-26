use std::{
    fs,
    io::Write as _,
    path::Path,
    pin::Pin,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    task::{Context, Poll},
    time::{Duration, SystemTime},
};

use rc_vfs::{LocalFs, ReadStream};
use tempfile::TempDir;
use tokio::io::{AsyncRead, ReadBuf};

use super::*;
use crate::viewer::{
    BLOCK_SIZE, CACHE_BLOCKS, Direction, LineIndex, Match, Needle, SearchOutcome, TextEncoding,
    detect_growing, search,
    test_support::{StreamOnly, file, local},
    text,
};

/// The local disk as a server is: no seeking, a read starts at an offset, every byte
/// counted; out of reach while `down`.
#[derive(Default)]
struct Server {
    local: LocalFs,
    read: Arc<AtomicU64>,
    down: AtomicBool,
}

impl Server {
    /// The bytes read since the last call.
    fn take_read(&self) -> u64 {
        self.read.swap(0, Ordering::Relaxed)
    }

    fn reachable(&self, path: &Path) -> rc_vfs::Result<()> {
        if self.down.load(Ordering::Relaxed) {
            return Err(VfsError::Io {
                path: path.to_path_buf(),
                source: std::io::ErrorKind::ConnectionAborted.into(),
            });
        }
        Ok(())
    }

    fn counted(&self, inner: ReadStream) -> ReadStream {
        Box::new(Counted {
            inner,
            read: Arc::clone(&self.read),
        })
    }
}

#[async_trait::async_trait]
impl rc_vfs::testing::Forward for Server {
    fn inner(&self) -> &dyn Vfs {
        &self.local
    }

    async fn stat(&self, path: &Path) -> rc_vfs::Result<Entry> {
        self.reachable(path)?;
        self.local.stat(path).await
    }

    async fn open_read(&self, path: &Path) -> rc_vfs::Result<ReadStream> {
        self.reachable(path)?;
        Ok(self.counted(self.local.open_read(path).await?))
    }

    async fn open_read_at(&self, path: &Path, offset: u64) -> rc_vfs::Result<ReadStream> {
        self.reachable(path)?;
        Ok(self.counted(self.local.open_read_at(path, offset).await?))
    }
}

struct Counted {
    inner: ReadStream,
    read: Arc<AtomicU64>,
}

impl AsyncRead for Counted {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let answer = Pin::new(&mut self.inner).poll_read(cx, buf);
        let read = buf.filled().len() - before;
        self.read.fetch_add(read as u64, Ordering::Relaxed);
        answer
    }
}

/// A server with one log of `bytes`, followed.
async fn followed(bytes: &[u8]) -> (TempDir, PathBuf, Arc<Server>, Follower) {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = file(dir.path(), "app.txt", bytes);
    let server = Arc::new(Server::default());
    let follower = Follower::open(through(&server), &path).await.expect("open");
    server.take_read();
    (dir, path, server, follower)
}

fn through(server: &Arc<Server>) -> Arc<dyn Vfs> {
    Arc::clone(server) as Arc<dyn Vfs>
}

fn append(path: &Path, bytes: &[u8]) {
    fs::OpenOptions::new()
        .append(true)
        .open(path)
        .expect("open")
        .write_all(bytes)
        .expect("append");
}

/// `bytes` in place of the file at `path`, written `seconds` from now.
fn replace(path: &Path, bytes: &[u8], seconds: u64) {
    fs::remove_file(path).expect("remove");
    fs::write(path, bytes).expect("write");
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .expect("open")
        .set_modified(SystemTime::now() + Duration::from_secs(seconds))
        .expect("mtime");
}

async fn grown(follower: &Follower, server: &Arc<Server>) -> Follower {
    match follower.step(through(server)).await.expect("step") {
        Followed::Grown(next) => next,
        other => panic!("not grown: {other:?}"),
    }
}

async fn restarted(follower: &Follower, server: &Arc<Server>) -> Follower {
    match follower.step(through(server)).await.expect("step") {
        Followed::Restarted(next) => next,
        other => panic!("not started over: {other:?}"),
    }
}

async fn all(follower: &Follower) -> Vec<u8> {
    let window = follower.window();
    let size = usize::try_from(window.size()).expect("small");
    window.read_at(0, size).await.expect("read")
}

/// The lines of the file as the text view shows them.
async fn lines(follower: &Follower) -> Vec<String> {
    let head = all(follower).await;
    let detected = detect_growing(&head, false);
    text::read_lines(follower.window(), detected, 0, 100)
        .await
        .expect("lines")
        .lines
        .into_iter()
        .map(|line| line.text)
        .collect()
}

#[tokio::test]
async fn only_what_was_added_is_read() {
    let (_dir, path, server, follower) = followed(&vec![b'a'; 3 * 1024 * 1024]).await;
    assert!(matches!(
        follower.step(through(&server)).await,
        Ok(Followed::Same)
    ));
    assert_eq!(server.take_read(), 0, "nothing new, nothing read");

    append(&path, b"one more line\n");
    let next = grown(&follower, &server).await;
    assert_eq!(next.window().size(), 3 * 1024 * 1024 + 14);
    assert_eq!(server.take_read(), PRINT_BYTES as u64 + 14);
    assert_eq!(
        follower.window().size(),
        3 * 1024 * 1024,
        "the window a search began with stays as it is"
    );

    // Again and again: the cost is the growth's, not the file's.
    let mut follower = next;
    for _ in 0..50 {
        append(&path, b"line\n");
        follower = grown(&follower, &server).await;
    }
    assert_eq!(server.take_read(), 50 * (PRINT_BYTES as u64 + 5));
}

#[tokio::test]
async fn the_cached_end_of_the_file_is_never_an_old_one() {
    // The last block is half full, cached, and completed over its end into the next one.
    let bytes = |len: usize| -> Vec<u8> { (0..len).map(|i| (i % 251) as u8).collect() };
    let whole = bytes(3 * BLOCK_SIZE + 77);
    let (_dir, path, server, mut follower) = followed(&whole[..BLOCK_SIZE + 5000]).await;
    let mut size = BLOCK_SIZE + 5000;
    assert_eq!(all(&follower).await, whole[..size]);
    server.take_read();
    for more in [1, 700, BLOCK_SIZE, whole.len()] {
        let to = (size + more).min(whole.len());
        append(&path, &whole[size..to]);
        size = to;
        follower = grown(&follower, &server).await;
        server.take_read();
        assert!(all(&follower).await == whole[..size], "at {size}");
        assert_eq!(server.take_read(), 0, "at {size}: from the cache alone");
    }
    assert_eq!(size, whole.len());
}

#[tokio::test]
async fn a_large_growth_is_read_at_its_end_only() {
    let (_dir, path, server, follower) = followed(b"start\n").await;
    let more = vec![b'x'; 9 * 1024 * 1024];
    append(&path, &more);
    append(&path, b"\nlast\n");
    let next = grown(&follower, &server).await;
    assert!(server.take_read() <= MAX_GROWTH + PRINT_BYTES as u64);
    let size = next.window().size();
    assert_eq!(size, 6 + 9 * 1024 * 1024 + 6);
    let end = next.window().read_at(size - 5, 5).await.expect("read");
    assert_eq!(end, b"last\n");
    let start = next.window().read_at(0, 8).await.expect("read");
    assert_eq!(
        start, b"start\nxx",
        "the rest is read where it is asked for"
    );
}

#[tokio::test]
async fn memory_stays_bounded_over_a_long_time() {
    let (_dir, path, server, mut follower) = followed(b"").await;
    let more = vec![b'l'; 700 * 1024];
    for _ in 0..20 {
        append(&path, &more);
        follower = grown(&follower, &server).await;
        assert!(follower.window().cached_bytes() <= CACHE_BLOCKS * BLOCK_SIZE);
        assert!(follower.print.len() <= PRINT_BYTES);
    }
    assert_eq!(follower.window().size(), 20 * 700 * 1024);
}

#[tokio::test]
async fn a_shortened_file_is_shown_anew() {
    let (_dir, path, server, follower) = followed(b"one\ntwo\nthree\n").await;
    fs::write(&path, b"").expect("truncate");
    let empty = restarted(&follower, &server).await;
    assert_eq!(empty.window().size(), 0);
    append(&path, b"new\n");
    assert_eq!(all(&grown(&empty, &server).await).await, b"new\n");
}

#[tokio::test]
async fn a_replaced_file_is_told_from_a_grown_one() {
    let old = b"the old log, line one\nline two\n";
    let same_size = b"the new log, line ONE\nline two\n";
    assert_eq!(old.len(), same_size.len());
    let mut larger = b"another log altogether\n".repeat(20);
    larger.extend_from_slice(old);
    for (new, what) in [
        (&same_size[..], "as large"),
        (&larger[..], "larger"),
        (&b"short\n"[..], "smaller"),
    ] {
        let (_dir, path, server, follower) = followed(old).await;
        replace(&path, new, 5);
        let next = restarted(&follower, &server).await;
        assert_eq!(all(&next).await, new, "{what}");
    }
}

#[tokio::test]
async fn a_touched_file_is_the_same_file() {
    let (_dir, path, server, follower) = followed(b"line\n").await;
    replace(&path, b"line\n", 5);
    let next = grown(&follower, &server).await;
    assert_eq!(next.window().size(), 5);
    assert!(matches!(
        next.step(through(&server)).await,
        Ok(Followed::Same)
    ));
}

#[tokio::test]
async fn a_deleted_file_is_missing_until_it_is_made_again() {
    let (_dir, path, server, follower) = followed(b"before the rotation\n").await;
    fs::remove_file(&path).expect("remove");
    let gone = follower
        .step(through(&server))
        .await
        .expect_err("no file there");
    assert_eq!(Trouble::of(&gone.into()), Trouble::Missing);
    fs::write(&path, b"after\n").expect("write");
    let next = restarted(&follower, &server).await;
    assert_eq!(all(&next).await, b"after\n");
}

#[tokio::test]
async fn a_lost_connection_costs_nothing_that_was_known() {
    let (_dir, path, server, follower) = followed(b"one\n").await;
    server.down.store(true, Ordering::Relaxed);
    let lost = follower
        .step(through(&server))
        .await
        .expect_err("out of reach");
    assert_eq!(Trouble::of(&lost.into()), Trouble::Lost);
    append(&path, b"two\n");

    // Back, as a new session of the same server.
    let again = Arc::new(Server::default());
    let next = grown(&follower, &again).await;
    assert_eq!(again.take_read(), 8, "the known end and the growth");
    assert!(next.window().reads_through(&through(&again)));
    assert_eq!(all(&next).await, b"one\ntwo\n");

    // Back without any growth: the views read through the new session all the same.
    let third = Arc::new(Server::default());
    let moved = grown(&next, &third).await;
    assert!(moved.window().reads_through(&through(&third)));
    assert_eq!(third.take_read(), 0);
}

#[test]
fn only_what_may_pass_is_asked_again() {
    let path = PathBuf::from("/var/log/app.txt");
    let ftp = |error: FtpError| {
        EngineError::from(VfsError::Io {
            path: "/log".into(),
            source: std::io::Error::other(error),
        })
    };
    for (error, trouble) in [
        (EngineError::BackendUnavailable, Trouble::Lost),
        (
            VfsError::PermissionDenied { path: path.clone() }.into(),
            Trouble::Lost,
        ),
        (
            VfsError::NotFound { path: path.clone() }.into(),
            Trouble::Missing,
        ),
        (VfsError::IsADirectory { path }.into(), Trouble::Final),
        (ftp(FtpError::Timeout), Trouble::Lost),
        (
            ftp(FtpError::Connect(
                std::io::ErrorKind::ConnectionRefused.into(),
            )),
            Trouble::Lost,
        ),
        (ftp(FtpError::LoginFailed), Trouble::Final),
        (ftp(FtpError::TlsRefused), Trouble::Final),
        (
            ftp(FtpError::TooManySessions("421".to_owned())),
            Trouble::Final,
        ),
    ] {
        assert_eq!(Trouble::of(&error), trouble, "{error}");
    }
}

#[tokio::test]
async fn a_file_that_can_only_be_read_from_its_start_is_not_followed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = file(dir.path(), "big.txt", &vec![b'a'; 8 * 1024]);
    let vfs: Arc<dyn Vfs> = Arc::new(StreamOnly(LocalFs::new()));
    let refused = Follower::open(vfs, &path).await.expect_err("refused");
    assert_eq!(Trouble::of(&refused.into()), Trouble::Final);
}

#[tokio::test]
async fn a_folder_in_the_files_place_ends_it() {
    let (_dir, path, server, follower) = followed(b"line\n").await;
    fs::remove_file(&path).expect("remove");
    fs::create_dir(&path).expect("folder");
    let error = follower.step(through(&server)).await.expect_err("a folder");
    assert_eq!(Trouble::of(&error.into()), Trouble::Final);
}

#[tokio::test]
async fn half_a_line_is_whole_with_the_next_growth() {
    let (_dir, path, server, follower) = followed(b"one\ntw").await;
    assert_eq!(lines(&follower).await, ["one", "tw"]);
    append(&path, b"o\r");
    let follower = grown(&follower, &server).await;
    assert_eq!(lines(&follower).await, ["one", "two"]);
    // The LF belongs to the CR before it: one break, no empty line between.
    append(&path, b"\nthree");
    let follower = grown(&follower, &server).await;
    assert_eq!(lines(&follower).await, ["one", "two", "three"]);
}

#[tokio::test]
async fn half_a_character_is_whole_with_the_next_growth() {
    // UTF-8: a character of three bytes, cut after each of them.
    let text = "price: 5 \u{20ac}\n".as_bytes();
    let cut = text.len() - 3;
    let (_dir, path, server, mut follower) = followed(&text[..cut]).await;
    for byte in &text[cut..] {
        append(&path, &[*byte]);
        follower = grown(&follower, &server).await;
        let head = all(&follower).await;
        assert_eq!(detect_growing(&head, false).encoding, TextEncoding::Utf8);
    }
    assert_eq!(lines(&follower).await, ["price: 5 \u{20ac}"]);

    // UTF-16 with its mark: a code unit cut in two, then a pair of them.
    let mut bytes = vec![0xFF, 0xFE];
    for unit in "log \u{1f4c4}\r\nend".encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    for cut in [11, 12, 13, 15, 17] {
        let (_dir, path, server, follower) = followed(&bytes[..cut]).await;
        append(&path, &bytes[cut..]);
        let follower = grown(&follower, &server).await;
        assert_eq!(
            lines(&follower).await,
            ["log \u{1f4c4}", "end"],
            "cut at {cut}"
        );
    }
}

#[tokio::test]
async fn search_and_line_index_reach_what_was_added() {
    let (_dir, path, server, follower) = followed(b"one\ntwo\n").await;
    let detected = detect_growing(b"one\ntwo\n", false);
    append(&path, b"three\nfour\n");
    let follower = grown(&follower, &server).await;
    let window = follower.window();

    let needle = Needle::text("four", true, detected).expect("needle");
    let cancel = AtomicBool::new(false);
    let found = search(window, &needle, 0, Direction::Forward, &cancel, &mut |_| {})
        .await
        .expect("search");
    assert_eq!(found, SearchOutcome::Found(Match { offset: 14, len: 4 }));

    let mut index = LineIndex::new(detected);
    while !index.step(window, 1024).await.expect("index") {}
    assert_eq!(index.line_count(), 4);
    assert_eq!(index.line_at(window, 14).await.expect("line"), Some(3));
}

#[tokio::test]
async fn the_local_disk_is_followed_by_seeking() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = file(dir.path(), "app.txt", &vec![b'a'; 5000]);
    let vfs = local();
    let follower = Follower::open(Arc::clone(&vfs), &path).await.expect("open");
    append(&path, b"end\n");
    let Followed::Grown(next) = follower.step(vfs).await.expect("step") else {
        panic!("not grown");
    };
    assert_eq!(
        next.window().read_at(4998, 10).await.expect("read"),
        b"aaend\n"
    );
}

/// Another program renames or deletes the log while it is read, as a rotation does. On Windows
/// both need the reader's handle to allow them.
#[tokio::test]
async fn a_log_is_renamed_and_deleted_while_it_is_read() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = file(dir.path(), "app.txt", b"before the rotation\n");
    let vfs = local();
    let follower = Follower::open(Arc::clone(&vfs), &path).await.expect("open");

    let mut reading = vfs.open_read(&path).await.expect("open");
    let mut start = [0; 6];
    reading.read_exact(&mut start).await.expect("read");
    fs::rename(&path, dir.path().join("app.1.txt")).expect("rename while it is read");
    fs::write(&path, b"after\n").expect("write");
    let Followed::Restarted(next) = follower.step(Arc::clone(&vfs)).await.expect("step") else {
        panic!("not started over");
    };
    assert_eq!(all(&next).await, b"after\n");
    let mut rest = Vec::new();
    reading.read_to_end(&mut rest).await.expect("the old file");
    assert_eq!(rest, b" the rotation\n");

    let reading = vfs.open_read(&path).await.expect("open");
    fs::remove_file(&path).expect("delete while it is read");
    let gone = next
        .step(Arc::clone(&vfs))
        .await
        .expect_err("no file there");
    assert_eq!(Trouble::of(&gone.into()), Trouble::Missing);
    drop(reading);
}
