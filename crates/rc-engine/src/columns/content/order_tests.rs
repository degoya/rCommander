//! A folder sorted by a plugin's field, read by a fake plugin (`fake.rs`).

use std::{fs, sync::atomic::Ordering as Atomic, time::Duration};

use super::*;
use crate::{
    Command,
    columns::content::fake::{self, key, until},
    test_support,
};

const LEFT: PanelId = PanelId::Left;

async fn sort(engine: &Engine, key: SortKey) -> SortOrder {
    let command = Command::Sort {
        panel: Some(LEFT),
        key,
        descending: None,
    };
    test_support::run_panel(engine, command).await.sort
}

fn names(engine: &Engine) -> Vec<String> {
    let state = engine.state();
    let entries = &state.panel(LEFT).entries;
    entries.iter().map(|entry| entry.name.clone()).collect()
}

/// Whether the panel is sorted by the plugin's values with nothing left to ask.
fn sorted(engine: &Engine) -> bool {
    let state = engine.state();
    let columns = &state.panel(LEFT).columns;
    columns.content_order.is_some() && columns.content_progress.is_none()
}

const FILES: &[(&str, &str)] = &[
    ("a.val", "slow 9"),
    ("b.val", "10"),
    ("c.val", "none"),
    ("d.txt", "7"),
    ("e.val", "2"),
    ("sub/x.val", "1"),
];

#[tokio::test]
async fn the_field_sorts_by_value_in_its_own_direction_and_files_without_one_last() {
    let (_root, engine) = test_support::engine(FILES).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    let order = sort(&engine, key()).await;
    assert!(order.descending, "the field says largest first");
    until("the sort", || sorted(&engine)).await;
    let largest = ["sub", "b.val", "a.val", "e.val", "c.val", "d.txt"];
    assert_eq!(names(&engine), largest, "10 before 9, as numbers");
    let calls = seen.calls().len();

    assert!(!sort(&engine, key()).await.descending, "turned round");
    let smallest = ["sub", "e.val", "a.val", "b.val", "c.val", "d.txt"];
    until("the other direction", || names(&engine) == smallest).await;
    assert_eq!(seen.calls().len(), calls, "nothing asked again");
}

#[tokio::test]
async fn the_entries_stay_until_every_file_has_answered_and_another_sort_cancels() {
    let (_root, engine) = test_support::engine(FILES).await;
    let seen = fake::attach(&engine, Duration::from_millis(100));
    let before = names(&engine);
    sort(&engine, key()).await;
    until("progress", || {
        let state = engine.state();
        let progress = state.panel(LEFT).columns.content_progress;
        progress.is_some_and(|progress| progress.total == 5 && progress.done > 0)
    })
    .await;
    assert_eq!(names(&engine), before, "sorted once, not as values arrive");
    // Stopped between two files, the run ends without a call to stop: one has just begun.
    let asked = seen.calls().len();
    until("the next file", || seen.calls().len() > asked).await;

    sort(&engine, SortKey::Ext).await;
    let by_extension = names(&engine);
    until("the stop", || seen.stopped.load(Atomic::Relaxed) == 1).await;
    let calls = seen.calls().len();
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(seen.calls().len(), calls, "no file is asked any more");
    assert_eq!(names(&engine), by_extension);
    let state = engine.state();
    let columns = &state.panel(LEFT).columns;
    assert_eq!(columns.content_progress, None);
    assert_eq!(columns.content_order, None);
}

#[tokio::test]
async fn a_folder_read_again_keeps_its_order_and_asks_only_what_is_new() {
    let (root, engine) = test_support::engine(FILES).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    sort(&engine, key()).await;
    until("the sort", || sorted(&engine)).await;
    let calls = seen.calls().len();
    fs::write(root.path().join("new.val"), "9000").expect("written");
    let refresh = Command::Refresh { panel: Some(LEFT) };
    engine.dispatch(refresh).await.expect("read again");
    let wanted = [
        "sub", "new.val", "b.val", "a.val", "e.val", "c.val", "d.txt",
    ];
    until("the new file in its place", || names(&engine) == wanted).await;
    assert_eq!(seen.calls().len(), calls + 1);
}

#[tokio::test]
async fn another_folder_is_sorted_by_the_field_too_and_leaving_cancels() {
    let (root, engine) = test_support::engine(FILES).await;
    let seen = fake::attach(&engine, Duration::from_millis(100));
    sort(&engine, key()).await;
    until("the first call", || !seen.calls().is_empty()).await;
    let go = Command::Navigate {
        panel: Some(LEFT),
        path: root.path().join("sub").display().to_string(),
    };
    engine.dispatch(go).await.expect("there");
    until("the stop", || seen.stopped.load(Atomic::Relaxed) == 1).await;
    until("the sort of the other folder", || sorted(&engine)).await;
    assert_eq!(names(&engine), ["x.val"]);
    let last = seen.calls().pop().expect("asked");
    assert_eq!(last.0, "x.val");
}

#[tokio::test]
async fn without_its_plugin_the_field_sorts_by_name() {
    let (_root, engine) = test_support::engine(FILES).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    sort(&engine, key()).await;
    until("the sort", || sorted(&engine)).await;
    seen.off.store(true, Atomic::Relaxed);
    engine.publish(EngineEvent::PluginsChanged);
    let by_name = ["sub", "a.val", "b.val", "c.val", "d.txt", "e.val"];
    until("the names", || names(&engine) == by_name).await;
}

#[tokio::test]
async fn a_file_that_could_not_be_read_is_asked_again_with_the_next_listing() {
    let (_root, engine) = test_support::engine(&[("a.val", "locked"), ("b.val", "2")]).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    sort(&engine, key()).await;
    until("the sort", || sorted(&engine)).await;
    assert_eq!(names(&engine), ["b.val", "a.val"], "last, as without one");
    assert_eq!(seen.calls().len(), 2);
    let refresh = Command::Refresh { panel: Some(LEFT) };
    engine.dispatch(refresh).await.expect("read again");
    until("the file asked again", || seen.calls().len() >= 3).await;
    let last = seen.calls().pop().expect("asked");
    assert_eq!(last.0, "a.val");
}
