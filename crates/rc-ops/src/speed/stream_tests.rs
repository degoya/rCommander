//! A stream under the speed limit: its slices, its pause and its cancel (RC-130-83).

use std::time::Duration;

use tokio::{
    io::{AsyncReadExt as _, AsyncSeekExt as _, AsyncWriteExt as _},
    time::Instant,
};

use super::*;

fn limited(rate: u64) -> Arc<SpeedLimit> {
    let speed = SpeedLimit::default();
    speed.set(rate);
    Arc::new(speed)
}

fn reader(
    bytes: usize,
    speed: &Arc<SpeedLimit>,
    control: &Control,
) -> Limited<io::Cursor<Vec<u8>>> {
    let bytes = (0..bytes).map(|at| (at % 251) as u8).collect();
    Limited::new(io::Cursor::new(bytes), Arc::clone(speed), control.clone())
}

/// A writer that takes a second for each write and then says it took all it was given at first.
struct Late {
    taken: Vec<u8>,
    under_way: Option<(Pin<Box<tokio::time::Sleep>>, usize)>,
}

impl AsyncWrite for Late {
    fn poll_write(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let (sleep, len) = this.under_way.get_or_insert_with(|| {
            let sleep = tokio::time::sleep(Duration::from_secs(1));
            (Box::pin(sleep), bytes.len())
        });
        ready!(sleep.as_mut().poll(context));
        let len = *len;
        this.under_way = None;
        this.taken.extend_from_slice(&bytes[..len]);
        Poll::Ready(Ok(len))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

#[tokio::test(start_paused = true)]
async fn a_read_moves_a_slice_and_the_whole_comes_through() {
    let speed = limited(32 * 1024);
    let control = Control::default();
    let mut reader = reader(64 * 1024, &speed, &control);
    let started = Instant::now();
    let mut first = [0_u8; 8192];
    let read = reader.read(&mut first).await.expect("reads");
    assert_eq!(read, 2048, "a sixteenth of a second's worth");
    let mut rest = Vec::new();
    reader.read_to_end(&mut rest).await.expect("reads");
    assert_eq!(read + rest.len(), 64 * 1024);
    assert_eq!(rest[0], (2048 % 251) as u8);
    let took = started.elapsed().as_secs_f64();
    assert!((1.7..=2.1).contains(&took), "{took}");
}

#[tokio::test(start_paused = true)]
async fn without_a_limit_a_read_takes_the_whole_buffer_at_once() {
    let speed = Arc::new(SpeedLimit::default());
    let mut reader = reader(64 * 1024, &speed, &Control::default());
    let mut all = vec![0_u8; 64 * 1024];
    assert_eq!(reader.read(&mut all).await.expect("reads"), all.len());
}

#[tokio::test(start_paused = true)]
async fn a_seek_goes_through() {
    let speed = limited(32 * 1024);
    let mut reader = reader(4096, &speed, &Control::default());
    let at = reader.seek(SeekFrom::Start(1000)).await.expect("seeks");
    assert_eq!(at, 1000);
    assert_eq!(reader.read_u8().await.expect("reads"), (1000 % 251) as u8);
}

/// The limit changes while a write is under way: the writer is offered the same bytes again, as it
/// may have taken them already.
#[tokio::test(start_paused = true)]
async fn a_write_under_way_keeps_its_size_through_a_change() {
    for (first, then) in [(0, 32 * 1024), (32 * 1024, 0), (1024 * 1024, 32 * 1024)] {
        let speed = limited(first);
        let late = Late {
            taken: Vec::new(),
            under_way: None,
        };
        let mut writer = Limited::new(late, Arc::clone(&speed), Control::default());
        let changer = Arc::clone(&speed);
        let change = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(500)).await;
            changer.set(then);
        });
        let bytes: Vec<u8> = (0..20_000).map(|at| (at % 251) as u8).collect();
        writer.write_all(&bytes).await.expect("writes");
        writer.shutdown().await.expect("closes");
        change.await.expect("set");
        assert!(writer.inner.taken == bytes, "{first} then {then}");
    }
}

/// Sixteen streams that each moved a large block without a limit wait no longer for the smallest
/// one than streams that began under it.
#[tokio::test(start_paused = true)]
async fn a_limit_set_midway_leaves_no_stream_silent_for_long() {
    let speed = limited(0);
    let streams: Vec<_> = (0..16)
        .map(|_| {
            let late = Late {
                taken: Vec::new(),
                under_way: None,
            };
            let mut writer = Limited::new(late, Arc::clone(&speed), Control::default());
            tokio::spawn(async move {
                let block = vec![7; 256 * 1024];
                assert_eq!(writer.write(&block).await.expect("writes"), block.len());
                let moved = Instant::now();
                writer.write_all(b"next").await.expect("writes");
                moved.elapsed()
            })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(500)).await;
    speed.set(32 * 1024);
    for stream in streams {
        // The writer itself takes a second for each write.
        let silent = stream.await.expect("moves") - Duration::from_secs(1);
        assert!(silent <= Duration::from_millis(1100), "{silent:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_paused_job_reads_nothing_until_it_goes_on() {
    let speed = limited(32 * 1024);
    let control = Control::default();
    let mut reader = reader(8192, &speed, &control);
    control.pause();
    let mut bytes = [0_u8; 1024];
    let read = reader.read(&mut bytes);
    tokio::time::timeout(Duration::from_secs(60), read)
        .await
        .expect_err("paused");
    control.resume();
    let started = Instant::now();
    assert_eq!(reader.read(&mut bytes).await.expect("reads"), 1024);
    assert!(started.elapsed() < Duration::from_millis(10));
}

/// A cancel ends the wait: what reads off the async threads sees it between two reads.
#[tokio::test(start_paused = true)]
async fn a_cancel_ends_the_wait() {
    let speed = limited(32 * 1024);
    let control = Control::default();
    let mut reader = reader(8192, &speed, &control);
    let mut bytes = [0_u8; 1024];
    reader.read_exact(&mut bytes).await.expect("reads");
    reader.due = speed.book(32 * 1024 * 60);
    let started = Instant::now();
    let canceller = control.clone();
    let cancel = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        canceller.cancel();
    });
    reader.read_exact(&mut bytes).await.expect("goes on");
    cancel.await.expect("cancelled");
    assert!(started.elapsed() < Duration::from_millis(150));
}
