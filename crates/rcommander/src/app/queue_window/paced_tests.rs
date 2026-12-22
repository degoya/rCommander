use std::time::{Duration, Instant};

use super::{EVERY, FEW, Paced, Turn};

#[test]
fn a_short_queue_is_read_on_every_change() {
    let mut paced = Paced::default();
    let now = Instant::now();
    assert_eq!(paced.turn(now), Turn::Now);
    paced.read(now, FEW);
    assert_eq!(paced.turn(now), Turn::Now);
}

/// Thousands of changes within one pause make one reading, and the last of them is shown.
#[test]
fn a_long_queue_is_read_once_per_pause() {
    let mut paced = Paced::default();
    let start = Instant::now();
    paced.read(start, FEW + 1);
    let soon = start + Duration::from_millis(30);
    assert_eq!(
        paced.turn(soon),
        Turn::After(EVERY - Duration::from_millis(30))
    );
    for _ in 0..5000 {
        assert_eq!(paced.turn(soon), Turn::Covered);
    }
    paced.waiting = false;
    paced.read(start + EVERY, FEW + 1);
    assert_eq!(paced.turn(start + EVERY + EVERY), Turn::Now);
}
