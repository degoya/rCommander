use std::{sync::Arc, time::Duration};

use super::{super::test_support::FakeTree, Pool, Times, Urgency};

fn pool(fake: &Arc<FakeTree>, limit: usize) -> Arc<Pool> {
    Pool::new(Arc::<FakeTree>::clone(fake), limit, Times::default())
}

fn opened(fake: &FakeTree) -> usize {
    fake.opened.load(std::sync::atomic::Ordering::SeqCst)
}

#[tokio::test]
async fn a_listing_goes_before_a_transfer_that_waited_longer() {
    let fake = FakeTree::new();
    let pool = pool(&fake, 1);
    let first = pool.take(Urgency::Short).await.expect("the only store");
    let (sender, mut order) = tokio::sync::mpsc::unbounded_channel();
    let mut waiting = Vec::new();
    for urgency in [Urgency::Transfer, Urgency::Short] {
        let (pool, sender) = (Arc::clone(&pool), sender.clone());
        waiting.push(tokio::spawn(async move {
            let held = pool.take(urgency).await.expect("a turn");
            sender.send(urgency).expect("the test listens");
            held.give_back();
        }));
        // On one thread the task runs up to its place in the line.
        tokio::task::yield_now().await;
    }
    first.give_back();
    for task in waiting {
        task.await.expect("no panic");
    }
    assert_eq!(order.recv().await, Some(Urgency::Short));
    assert_eq!(order.recv().await, Some(Urgency::Transfer));
    assert_eq!(opened(&fake), 1, "one store served all three");
}

#[tokio::test]
async fn a_waiting_call_given_up_does_not_lose_the_place() {
    let fake = FakeTree::new();
    let pool = pool(&fake, 1);
    let held = pool.take(Urgency::Short).await.expect("a store");
    let left = {
        let pool = Arc::clone(&pool);
        tokio::spawn(async move { pool.take(Urgency::Short).await.map(drop) })
    };
    tokio::task::yield_now().await;
    left.abort();
    let _ = left.await;
    held.give_back();
    let again = tokio::time::timeout(Duration::from_secs(5), pool.take(Urgency::Short)).await;
    assert!(again.expect("the place is free").is_ok());
}

#[tokio::test]
async fn a_store_ends_a_minute_after_its_last_use() {
    let fake = FakeTree::new();
    let times = Times {
        idle: Duration::from_millis(30),
        ..Times::default()
    };
    let pool = Pool::new(Arc::<FakeTree>::clone(&fake), 2, times);
    assert_eq!(Times::default().idle, Duration::from_secs(60));
    pool.take(Urgency::Short).await.expect("one").give_back();
    pool.take(Urgency::Short).await.expect("again").give_back();
    assert_eq!(opened(&fake), 1, "kept for the next call");
    let ended = tokio::time::timeout(Duration::from_secs(5), async {
        while !pool.lock().idle.is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    ended.await.expect("the idle store ends");
    pool.take(Urgency::Short).await.expect("anew").give_back();
    assert_eq!(opened(&fake), 2);
}

/// A write that failed may have left parts at a server: its store looks once more before it ends,
/// unless nothing may be sent any more.
#[tokio::test]
async fn a_store_of_a_failed_write_looks_once_more_before_it_ends() {
    let times = Times {
        idle: Duration::from_millis(30),
        ..Times::default()
    };
    let end = |failed: bool, first: Option<Urgency>| async move {
        let fake = FakeTree::new();
        let pool = Pool::new(Arc::<FakeTree>::clone(&fake), 1, times);
        let mut held = pool.take(Urgency::Write).await.expect("a store");
        held.ended(!failed);
        held.give_back();
        if let Some(urgency) = first {
            let mut held = pool.take(urgency).await.expect("the same store");
            held.ended(true);
            held.give_back();
        }
        let ended = tokio::time::timeout(Duration::from_secs(5), async {
            while !(pool.lock().idle.is_empty() && pool.idle()) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        });
        ended.await.expect("the store ends");
        assert_eq!(opened(&fake), 1);
        fake.calls()
    };
    assert_eq!(end(true, None).await, ["stat /"]);
    assert_eq!(end(true, Some(Urgency::Transfer)).await, ["stat /"]);
    assert!(end(true, Some(Urgency::Short)).await.is_empty(), "it did");
    assert!(end(false, None).await.is_empty());

    let fake = FakeTree::new();
    let pool = pool(&fake, 1);
    let mut held = pool.take(Urgency::Write).await.expect("a store");
    held.ended(false);
    held.give_back();
    pool.end();
    let mut held = Pool::new(Arc::<FakeTree>::clone(&fake), 1, times)
        .take(Urgency::Write)
        .await
        .expect("a store");
    held.ended(false);
    held.seat.0.as_ref().expect("its pool").end();
    held.give_back();
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(fake.calls().is_empty(), "{:?}", fake.calls());
}

#[tokio::test]
async fn new_settings_make_new_stores_and_the_end_stops_everything() {
    let fake = FakeTree::new();
    let pool = pool(&fake, 1);
    let held = pool.take(Urgency::Short).await.expect("a store");
    pool.renew();
    held.give_back();
    let held = pool.take(Urgency::Transfer).await.expect("a store");
    assert_eq!(
        opened(&fake),
        2,
        "the one made under the old settings is gone"
    );

    let waiting = {
        let pool = Arc::clone(&pool);
        tokio::spawn(async move { pool.take(Urgency::Short).await.map(drop) })
    };
    tokio::task::yield_now().await;
    pool.end();
    assert!(
        held.cancel.load(std::sync::atomic::Ordering::SeqCst),
        "the running call is told to stop"
    );
    let refused = waiting.await.expect("no panic").expect_err("no turn comes");
    assert_eq!(refused.failure.code(), Some("plugin_tree_missing"));
    let refused = pool.take(Urgency::Short).await.map(drop);
    assert_eq!(
        refused.expect_err("the tree is gone").failure.code(),
        Some("plugin_tree_missing")
    );
}
