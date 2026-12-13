//! The turns of the loads (RC-120-48): a tile on screen before one asked for ahead, none for a
//! tile no longer wanted.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, UNIX_EPOCH},
};

use rc_engine::VfsPath;
use tokio::{sync::Semaphore, task::JoinSet};

use super::{Rank, Wanted, turn};
use crate::app::thumbnails::key::ThumbKey;

fn key(name: &str) -> ThumbKey {
    ThumbKey {
        path: VfsPath::local("/photos").join(name),
        size: 1000,
        modified: Some(UNIX_EPOCH + Duration::from_secs(1)),
        tile: 96,
    }
}

#[tokio::test]
async fn a_tile_on_screen_takes_its_turn_before_one_asked_for_ahead() {
    let (ahead, shown) = (key("ahead.jpg"), key("shown.jpg"));
    let wanted = Wanted::default();
    wanted.set(HashMap::from([
        (ahead.clone(), Rank::Ahead),
        (shown.clone(), Rank::Shown),
    ]));
    let gate = Arc::new(Semaphore::new(1));
    let held = Arc::clone(&gate).acquire_owned().await.expect("the gate");
    let mut loads = JoinSet::new();
    // The one asked for ahead queues first.
    for (name, key) in [("ahead", ahead), ("shown", shown)] {
        let (wanted, gate) = (wanted.clone(), Arc::clone(&gate));
        loads.spawn(async move {
            let turn = turn(&wanted, &key, &gate).await;
            assert!(turn.is_some(), "{name} gets a turn");
            name
        });
        tokio::task::yield_now().await;
    }
    drop(held);
    let mut order = Vec::new();
    while let Some(ended) = loads.join_next().await {
        order.push(ended.expect("a load"));
    }
    assert_eq!(order, ["shown", "ahead"]);
    assert_eq!(gate.available_permits(), 1, "every turn came back");
}

#[tokio::test]
async fn a_tile_asked_for_ahead_loads_when_none_on_screen_waits() {
    let ahead = key("ahead.jpg");
    let wanted = Wanted::default();
    wanted.set(HashMap::from([(ahead.clone(), Rank::Ahead)]));
    let gate = Arc::new(Semaphore::new(1));
    assert!(turn(&wanted, &ahead, &gate).await.is_some());
}

#[tokio::test]
async fn a_tile_no_longer_wanted_when_its_turn_comes_gets_none() {
    let shown = key("shown.jpg");
    let wanted = Wanted::default();
    let gate = Arc::new(Semaphore::new(1));
    assert!(turn(&wanted, &shown, &gate).await.is_none(), "never wanted");

    wanted.set(HashMap::from([(shown.clone(), Rank::Shown)]));
    let held = Arc::clone(&gate).acquire_owned().await.expect("the gate");
    let waits = {
        let (wanted, gate, key) = (wanted.clone(), Arc::clone(&gate), shown.clone());
        tokio::spawn(async move { turn(&wanted, &key, &gate).await.is_some() })
    };
    tokio::task::yield_now().await;
    // Another screen while it waits.
    wanted.set(HashMap::new());
    drop(held);
    assert!(!waits.await.expect("a load"), "passed over");
    assert!(!wanted.shown_waits(), "no longer counted as waiting");
    assert_eq!(gate.available_permits(), 1);
}
