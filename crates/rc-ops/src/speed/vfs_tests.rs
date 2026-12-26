//! The file system under the speed limit: which of its streams wait (RC-130-83).

use std::time::Duration;

use rc_vfs::MemoryFs;
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    time::Instant,
};

use super::*;

const RATE: u64 = 32 * 1024;

fn over(fs: &MemoryFs, written: bool) -> LimitedFs {
    let speed = SpeedLimit::default();
    speed.set(RATE);
    LimitedFs::new(
        Arc::new(fs.clone()),
        Arc::new(speed),
        Control::default(),
        written,
    )
}

async fn write(mut stream: WriteStream) -> Duration {
    let started = Instant::now();
    let bytes = vec![7_u8; 64 * 1024];
    stream.write_all(&bytes).await.expect("writes");
    stream.shutdown().await.expect("closes");
    started.elapsed()
}

async fn read(mut stream: ReadStream) -> Duration {
    let started = Instant::now();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.expect("reads");
    started.elapsed()
}

fn waited(took: Duration) -> bool {
    took > Duration::from_millis(900)
}

/// Every way to open a file goes through the limit: one left out would be a way round it.
#[tokio::test(start_paused = true)]
async fn every_way_to_open_a_file_is_under_the_limit() {
    let path = Path::new("/a.bin");
    for written in [true, false] {
        let fs = over(&MemoryFs::new(), written);
        let mode = WriteMode::Truncate;
        let stream = fs.open_write(path, mode).await.expect("opens");
        assert_eq!(waited(write(stream).await), written);
        let stream = fs.open_write_sized(path, mode, 65_536).await;
        assert_eq!(waited(write(stream.expect("opens")).await), written);
        let settled = Settled::default();
        let stream = fs.open_settled(Path::new("/b.bin"), settled).await;
        assert_eq!(waited(write(stream.expect("opens")).await), written);

        assert!(waited(read(fs.open_read(path).await.expect("opens")).await));
        let stream = fs.open_read_at(path, 1024).await.expect("opens");
        assert!(waited(read(stream).await));
    }
}

/// RC-130-87: a server's copy of its own files is no transfer. Its contents do not cross the line, so
/// it neither waits nor is refused.
#[tokio::test(start_paused = true)]
async fn a_copy_the_server_makes_itself_is_not_under_the_limit() {
    let copies = Copies(MemoryFs::new());
    let speed = SpeedLimit::default();
    speed.set(RATE);
    let fs = LimitedFs::new(Arc::new(copies), Arc::new(speed), Control::default(), true);
    let started = Instant::now();
    let watch = Arc::new(CopyWatch::new());
    let copied = fs.copy_file(Path::new("/a"), Path::new("/b"), watch).await;
    assert_eq!(copied.expect("forwarded"), 1 << 30);
    assert_eq!(started.elapsed(), Duration::ZERO);
}

/// A file system that copies by itself.
struct Copies(MemoryFs);

#[async_trait]
impl rc_vfs::testing::Forward for Copies {
    fn inner(&self) -> &dyn Vfs {
        &self.0
    }

    async fn copy_file(&self, _: &Path, _: &Path, _: Arc<CopyWatch>) -> Result<u64> {
        Ok(1 << 30)
    }
}

/// What the file system below says of itself is what is said here: the queue decides by it.
#[test]
fn it_answers_as_the_file_system_below() {
    let below = MemoryFs::new();
    let fs = over(&below, true);
    assert_eq!(
        fs.capabilities().case_sensitive,
        Vfs::capabilities(&below).case_sensitive
    );
    assert!(fs.versions().is_none());
    assert!(fs.attended().is_none());
    assert_eq!(fs.settles_new_files(), below.settles_new_files());
}
