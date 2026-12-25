//! The account of the speed limit on tokio's paused clock (RC-130-83).

use std::sync::Arc;

use super::*;

const KIB: u64 = 1024;

/// Moves `bytes` in slices through `speed`; the longest wait between two of them.
async fn mover(speed: Arc<SpeedLimit>, bytes: usize) -> Duration {
    let (mut left, mut longest, mut last) = (bytes, Duration::ZERO, Instant::now());
    while left > 0 {
        let slice = speed.slice().unwrap_or(left).min(left);
        left -= slice;
        longest = longest.max(last.elapsed());
        last = Instant::now();
        if let Some(due) = speed.book(slice) {
            speed.settled(due).await;
        }
    }
    longest
}

fn limited(rate: u64) -> Arc<SpeedLimit> {
    let speed = SpeedLimit::default();
    speed.set(rate);
    Arc::new(speed)
}

#[tokio::test(start_paused = true)]
async fn without_a_limit_nothing_is_booked() {
    let speed = SpeedLimit::default();
    assert_eq!(speed.rate(), 0);
    assert_eq!(speed.slice(), None);
    assert!(speed.book(usize::MAX).is_none());
}

#[test]
fn a_limit_too_small_is_raised_and_none_stays_none() {
    let speed = SpeedLimit::default();
    speed.set(1);
    assert_eq!(speed.rate(), MIN_SPEED_LIMIT);
    speed.set(0);
    assert_eq!(speed.rate(), 0);
}

#[tokio::test(start_paused = true)]
async fn bytes_take_the_time_the_limit_gives_them() {
    let speed = limited(100 * KIB);
    let started = Instant::now();
    mover(speed, 1000 * 1024).await;
    let took = started.elapsed().as_secs_f64();
    assert!((9.7..=10.2).contains(&took), "{took}");
}

/// The bound the servers' time limits rest on: at the smallest limit each of sixteen streams moves
/// something about every second, and all of them end about together.
#[tokio::test(start_paused = true)]
async fn at_the_smallest_limit_no_stream_waits_long_and_none_starves() {
    let speed = limited(MIN_SPEED_LIMIT);
    let started = Instant::now();
    let movers: Vec<_> = (0..16)
        .map(|_| tokio::spawn(mover(Arc::clone(&speed), 64 * 1024)))
        .collect();
    for mover in movers {
        let longest = mover.await.expect("moves");
        assert!(longest <= Duration::from_millis(1100), "{longest:?}");
    }
    // 16 times 64 KiB at 32 KiB a second.
    let took = started.elapsed().as_secs_f64();
    assert!((31.0..=32.5).contains(&took), "{took}");
}

#[tokio::test(start_paused = true)]
async fn a_rest_saves_up_no_more_than_the_credit() {
    let speed = limited(100 * KIB);
    mover(Arc::clone(&speed), 1024).await;
    tokio::time::sleep(Duration::from_secs(3600)).await;
    let started = Instant::now();
    mover(speed, 100 * 1024).await;
    let took = started.elapsed();
    let least = Duration::from_millis(990) - CREDIT;
    assert!(took >= least, "{took:?}");
}

/// Who waits for what the old limit cost goes on at once under the new one; the same limit again
/// lets nobody go.
#[tokio::test(start_paused = true)]
async fn a_new_limit_lets_who_waits_go_on() {
    for new in [0, 64 * KIB, 1024 * KIB] {
        let speed = limited(MIN_SPEED_LIMIT);
        let due = speed.book(32 * 1024 * 60).expect("a minute's worth");
        speed.set(MIN_SPEED_LIMIT);
        assert!(!speed.is_paid(due), "nothing changed");
        let started = Instant::now();
        let changer = Arc::clone(&speed);
        let change = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(1)).await;
            changer.set(new);
        });
        speed.settled(due).await;
        change.await.expect("set");
        assert!(started.elapsed() < Duration::from_millis(1100), "{new}");
        assert!(speed.is_paid(due));
    }
}
