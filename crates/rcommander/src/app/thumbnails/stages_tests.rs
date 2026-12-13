//! The parts of a load are counted in a test build. The counters are the process's, and other
//! tests load tiles beside this one: only a rise is asserted.

use std::time::Duration;

use super::{Stage, counted, end, start, timed};

#[test]
fn a_part_is_counted_with_its_time() {
    let (before, times) = counted::of(Stage::Scale);
    let answer = timed(Stage::Scale, || {
        std::thread::sleep(Duration::from_millis(5));
        7
    });
    assert_eq!(answer, 7, "the work's own answer");
    let (after, counted_times) = counted::of(Stage::Scale);
    assert!(after - before >= Duration::from_millis(5));
    assert!(counted_times > times);
}

#[test]
fn a_part_over_an_await_is_marked_by_hand() {
    let (_, times) = counted::of(Stage::Read);
    let started = start();
    end(Stage::Read, started);
    assert!(counted::of(Stage::Read).1 > times);
}

#[test]
fn every_stage_has_its_own_counter() {
    for (index, stage) in counted::ALL.into_iter().enumerate() {
        assert_eq!(stage as usize, index);
    }
}
