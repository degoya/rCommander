use std::{sync::Arc, time::Duration};

use super::{CopyWatch, StopOnDrop};

#[test]
fn a_fresh_watch_goes_on_and_counts_what_is_reported() {
    let watch = CopyWatch::new();
    assert!(watch.go_on());
    assert_eq!(watch.copied(), 0);
    watch.report(4096);
    assert_eq!(watch.copied(), 4096);
}

#[test]
fn a_cancelled_watch_stops_also_while_paused() {
    let watch = CopyWatch::new();
    watch.set_paused(true);
    watch.cancel();
    assert!(!watch.go_on());
}

#[test]
fn a_paused_watch_waits_until_it_is_let_go() {
    let watch = Arc::new(CopyWatch::new());
    watch.set_paused(true);
    let copier = {
        let watch = Arc::clone(&watch);
        std::thread::spawn(move || watch.go_on())
    };
    std::thread::sleep(Duration::from_millis(120));
    assert!(!copier.is_finished(), "the copy waits while paused");
    watch.set_paused(false);
    assert_eq!(copier.join().ok(), Some(true));
}

#[test]
fn dropping_the_guard_cancels_and_done_does_not() {
    let watch = Arc::new(CopyWatch::new());
    StopOnDrop::new(&watch).done();
    assert!(!watch.is_cancelled());
    drop(StopOnDrop::new(&watch));
    assert!(watch.is_cancelled());
}

/// RC-120-95: a new file has no more rights than it is to get, and its owner can write it.
#[test]
fn a_new_file_is_made_with_the_rights_it_is_to_get_at_most() {
    assert_eq!(CopyWatch::new().new_file_mode(), 0o666);
    assert_eq!(CopyWatch::made_with(Some(0o600)).new_file_mode(), 0o600);
    assert_eq!(CopyWatch::made_with(Some(0o400)).new_file_mode(), 0o600);
    assert_eq!(CopyWatch::made_with(Some(0o4755)).new_file_mode(), 0o644);
}

/// RC-130-87: a copy that is a series of requests waits in a pause without holding a thread - this
/// runtime has only one, on which the pause is lifted.
#[tokio::test(start_paused = true)]
async fn an_async_copy_waits_in_a_pause_and_ends_on_a_cancel() {
    let watch = Arc::new(CopyWatch::new());
    assert!(watch.may_go_on().await);
    watch.set_paused(true);
    let waiting = tokio::spawn({
        let watch = Arc::clone(&watch);
        async move { watch.may_go_on().await }
    });
    tokio::time::sleep(super::PAUSED_LOOK * 4).await;
    assert!(!waiting.is_finished(), "held");
    watch.set_paused(false);
    assert!(waiting.await.expect("goes on"));

    watch.set_paused(true);
    let waiting = tokio::spawn({
        let watch = Arc::clone(&watch);
        async move { watch.may_go_on().await }
    });
    tokio::time::sleep(super::PAUSED_LOOK * 4).await;
    watch.cancel();
    assert!(!waiting.await.expect("ends"), "cancelled in the pause");
}
