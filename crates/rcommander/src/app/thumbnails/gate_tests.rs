//! The loads' bounds (RC-120-48): the turns from the cores, the files' room, the decoders'
//! working memory.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use super::{Budget, FILES_MIB, Gate, MOST_AT_ONCE, at_once, turns_for};

const MIB: u64 = 1024 * 1024;

#[test]
fn the_turns_follow_the_cores_within_two_and_the_most() {
    assert_eq!(turns_for(0), 2);
    assert_eq!(turns_for(1), 2);
    assert_eq!(turns_for(2), 2);
    assert_eq!(turns_for(4), 3, "one core stays the window's");
    assert_eq!(turns_for(9), 8);
    assert_eq!(turns_for(128), MOST_AT_ONCE);
    assert!((2..=MOST_AT_ONCE).contains(&at_once()));
    assert_eq!(Gate::new(1000).at_once(), MOST_AT_ONCE, "never more");
    assert_eq!(Gate::new(0).at_once(), 1);
}

#[tokio::test]
async fn the_files_in_memory_are_bounded_and_a_large_one_waits_for_all_the_room() {
    let gate = Gate::new(8);
    let small = gate.file(5 * MIB - 1).await.expect("room");
    assert_eq!(gate.files.available_permits(), FILES_MIB as usize - 5);
    let empty = gate.file(0).await.expect("room");
    assert_eq!(gate.files.available_permits(), FILES_MIB as usize - 6);

    // 256 MiB: more than the room, so all of it, once the others are done.
    let gate = Arc::new(gate);
    let large = {
        let gate = Arc::clone(&gate);
        tokio::spawn(async move { gate.file(256 * MIB).await.is_some() })
    };
    tokio::task::yield_now().await;
    assert!(!large.is_finished(), "waits for the files in memory");
    drop((small, empty));
    assert!(large.await.expect("the large file"));
    assert_eq!(gate.files.available_permits(), FILES_MIB as usize);
}

#[test]
fn the_working_memory_is_taken_and_given_back() {
    let budget = Budget::new(100);
    let first = budget.take(60);
    let second = budget.take(40);
    assert_eq!(budget.held(), 100);
    drop(first);
    assert_eq!(budget.held(), 40);
    drop(second);
    assert_eq!(budget.held(), 0);
    let all = budget.take(u64::MAX);
    assert_eq!(
        budget.held(),
        100,
        "a need above the budget takes all of it"
    );
    drop(all);
    assert_eq!(budget.held(), 0);
}

#[test]
fn a_decode_that_does_not_fit_waits_until_another_is_done() {
    let budget = Arc::new(Budget::new(100));
    let held = budget.take(60);
    let taken = Arc::new(AtomicBool::new(false));
    let waiting = {
        let (budget, taken) = (Arc::clone(&budget), Arc::clone(&taken));
        std::thread::spawn(move || {
            let _held = budget.take(50);
            taken.store(true, Ordering::SeqCst);
        })
    };
    std::thread::sleep(Duration::from_millis(50));
    assert!(!taken.load(Ordering::SeqCst), "60 and 50 are over 100");
    drop(held);
    waiting.join().expect("the waiting decode");
    assert!(taken.load(Ordering::SeqCst));
    assert_eq!(budget.held(), 0);
}
