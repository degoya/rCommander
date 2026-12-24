//! The rows on screen, read by a fake plugin (`fake.rs`): what is asked, what is shown and what
//! is left when the screen moves on.

use std::{fs, sync::atomic::Ordering as Atomic};

use rc_vfs::EntryKind;

use super::*;
use crate::{
    Command,
    columns::content::{
        ContentValue,
        fake::{self, field, until},
    },
    test_support,
};

const LEFT: PanelId = PanelId::Left;

/// The entries `names` of the left panel, as the window hands them over.
fn screen(engine: &Engine, names: &[&str]) -> ContentScreen {
    let state = engine.state();
    let panel = state.panel(LEFT);
    let files = names
        .iter()
        .map(|name| panel.entries[panel.index_of(name).expect("listed")].clone())
        .collect();
    ContentScreen {
        folder: panel.path.clone(),
        files,
        fields: vec![field()],
    }
}

fn shown(engine: &Engine, name: &str) -> Option<ContentValue> {
    let state = engine.state();
    state.panel(LEFT).content_value(name, &field()).cloned()
}

fn reads(engine: &Engine) -> bool {
    engine.inner.content.lanes.lock_or_recover("content.lanes")[LEFT.index()]
        .worker
        .is_some()
}

#[tokio::test]
async fn the_rows_are_read_fast_first_and_the_slow_values_after() {
    let (_root, engine) = test_support::engine(&[
        ("a.val", "slow 1"),
        ("b.val", "2"),
        ("c.val", "none"),
        ("d.val", "broken"),
        ("e.txt", "5"),
        ("sub.val/", ""),
    ])
    .await;
    let seen = fake::attach(&engine, Duration::ZERO);
    let rows = ["sub.val", "a.val", "b.val", "c.val", "d.val", "e.txt"];
    engine.content_screen(LEFT, Some(screen(&engine, &rows)));
    until("the slow value", || shown(&engine, "a.val").is_some()).await;
    until("the end", || !reads(&engine)).await;

    assert_eq!(shown(&engine, "a.val"), Some(ContentValue::Integer(1)));
    assert_eq!(shown(&engine, "b.val"), Some(ContentValue::Integer(2)));
    for name in ["sub.val", "c.val", "d.val", "e.txt"] {
        assert_eq!(shown(&engine, name), None, "{name}");
    }
    let calls: Vec<(String, bool)> = ["a.val", "b.val", "c.val", "d.val"]
        .iter()
        .map(|name| ((*name).to_owned(), false))
        .chain([("a.val".to_owned(), true)])
        .collect();
    assert_eq!(
        seen.calls(),
        calls,
        "only plain files the plugin claims, the slow one last"
    );

    // Scrolled away and back: from the cache, through the same reader.
    engine.content_screen(LEFT, Some(screen(&engine, &["e.txt"])));
    until("the end", || !reads(&engine)).await;
    engine.content_screen(LEFT, Some(screen(&engine, &rows)));
    until("the values again", || shown(&engine, "a.val").is_some()).await;
    until("the end", || !reads(&engine)).await;
    assert_eq!(seen.calls().len(), calls.len(), "nothing asked again");
    assert_eq!(seen.opened.load(Atomic::Relaxed), 1);
}

#[tokio::test]
async fn a_changed_file_is_read_again() {
    let (root, engine) = test_support::engine(&[("a.val", "1")]).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    engine.content_screen(LEFT, Some(screen(&engine, &["a.val"])));
    until("the value", || shown(&engine, "a.val").is_some()).await;
    fs::write(root.path().join("a.val"), "22").expect("written");
    engine
        .dispatch(Command::Refresh { panel: Some(LEFT) })
        .await
        .expect("read again");
    engine.content_screen(LEFT, Some(screen(&engine, &["a.val"])));
    until("the new value", || {
        shown(&engine, "a.val") == Some(ContentValue::Integer(22))
    })
    .await;
    assert_eq!(seen.calls().len(), 2);
}

/// A plugin that takes a second a value under a scroll over 10 000 rows: handing a screen over
/// waits for nothing, the screens scrolled past are not read, and the last one is.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_slow_plugin_does_not_hold_up_scrolling() {
    const ROWS: usize = 10_000;
    const PAGE: usize = 40;
    let (root, engine) = test_support::engine(&[]).await;
    let seen = fake::attach(&engine, Duration::from_secs(1));
    let entries: Vec<Entry> = (0..ROWS)
        .map(|at| Entry {
            size: 1,
            ..Entry::new(format!("{at:05}.val"), EntryKind::File)
        })
        .collect();
    // Only what can be read at all has to be there.
    for at in (0..PAGE).chain(ROWS - PAGE..ROWS) {
        fs::write(root.path().join(&entries[at].name), "7").expect("written");
    }
    let folder = engine.state().panel(LEFT).path.clone();
    let page = |from: usize| ContentScreen {
        folder: folder.clone(),
        files: entries[from..from + PAGE].to_vec(),
        fields: vec![field()],
    };
    engine.content_screen(LEFT, Some(page(0)));
    until("the first file", || !seen.calls().is_empty()).await;

    let started = Instant::now();
    for from in (0..=ROWS - PAGE).step_by(PAGE) {
        engine.content_screen(LEFT, Some(page(from)));
    }
    assert!(
        started.elapsed() < Duration::from_millis(900),
        "250 screens took {:?}",
        started.elapsed()
    );
    let first_of_last = format!("{:05}.val", ROWS - PAGE);
    until("a value of the last screen", || {
        shown(&engine, &first_of_last).is_some()
    })
    .await;
    let calls = seen.calls();
    assert!(
        calls.len() <= 5,
        "the screens between were not read: {calls:?}"
    );
    engine.content_screen(LEFT, None);
}

#[tokio::test]
async fn leaving_the_folder_stops_the_plugin_and_an_overlapping_screen_does_not() {
    let (_root, engine) =
        test_support::engine(&[("a.val", "1"), ("b.val", "2"), ("sub/c.val", "3")]).await;
    let seen = fake::attach(&engine, Duration::from_millis(300));
    engine.content_screen(LEFT, Some(screen(&engine, &["a.val"])));
    until("the first call", || seen.calls().len() == 1).await;
    // Still on the screen: it is read to its end.
    engine.content_screen(LEFT, Some(screen(&engine, &["a.val", "b.val"])));
    until("the first value", || shown(&engine, "a.val").is_some()).await;
    assert_eq!(seen.stopped.load(Atomic::Relaxed), 0);
    until("the second call", || seen.calls().len() == 2).await;
    engine.content_screen(LEFT, None);
    until("the stop", || seen.stopped.load(Atomic::Relaxed) == 1).await;
    until("the end", || !reads(&engine)).await;
    assert_eq!(shown(&engine, "b.val"), None);
}

#[tokio::test]
async fn a_disabled_plugin_leaves_the_columns_empty() {
    let (_root, engine) = test_support::engine(&[("a.val", "1")]).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    engine.content_screen(LEFT, Some(screen(&engine, &["a.val"])));
    until("the value", || shown(&engine, "a.val").is_some()).await;
    assert!(engine.content_plugins().await.find(&field()).is_some());

    seen.off.store(true, Atomic::Relaxed);
    engine.publish(EngineEvent::PluginsChanged);
    assert_eq!(shown(&engine, "a.val"), None, "gone at once");
    assert!(engine.content_plugins().await.find(&field()).is_none());
    engine.content_screen(LEFT, Some(screen(&engine, &["a.val"])));
    until("the end", || !reads(&engine)).await;
    assert_eq!(shown(&engine, "a.val"), None);
    assert_eq!(seen.calls().len(), 1, "it was not asked again");
}

#[tokio::test]
async fn a_key_or_credential_file_never_reaches_a_plugin() {
    const KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----\n";
    fn refuses_secret(path: &std::path::Path) -> Option<&'static str> {
        path.ends_with("secret.val").then_some("credentials")
    }
    let (_root, engine) =
        test_support::engine(&[("key.val", KEY), ("secret.val", "1"), ("z.val", "3")]).await;
    assert!(engine.attach_read_judge(refuses_secret));
    let seen = fake::attach(&engine, Duration::ZERO);
    let rows = ["key.val", "secret.val", "z.val"];
    engine.content_screen(LEFT, Some(screen(&engine, &rows)));
    until("the value", || shown(&engine, "z.val").is_some()).await;
    assert_eq!(seen.calls(), [("z.val".to_owned(), false)]);
}

#[tokio::test]
async fn a_plugin_that_fails_as_a_whole_is_started_again_for_the_next_file() {
    let (_root, engine) = test_support::engine(&[("a.val", "crash"), ("b.val", "2")]).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    engine.content_screen(LEFT, Some(screen(&engine, &["a.val", "b.val"])));
    until("the value", || shown(&engine, "b.val").is_some()).await;
    assert_eq!(seen.opened.load(Atomic::Relaxed), 2);
    until("the end", || !reads(&engine)).await;
    engine.content_screen(LEFT, Some(screen(&engine, &["a.val"])));
    until("the end", || !reads(&engine)).await;
    assert_eq!(
        seen.calls().len(),
        2,
        "the file that failed is not asked again"
    );
}

#[tokio::test]
async fn a_plugin_that_keeps_failing_is_given_up_for_the_folder() {
    let files: Vec<(String, &str)> = (0..20)
        .map(|at| (format!("{at:02}.val"), "crash"))
        .collect();
    let files: Vec<(&str, &str)> = files.iter().map(|(name, text)| (&**name, *text)).collect();
    let (_root, engine) = test_support::engine(&files).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    let rows: Vec<&str> = files.iter().map(|(name, _)| *name).collect();
    engine.content_screen(LEFT, Some(screen(&engine, &rows)));
    until("the first file", || !seen.calls().is_empty()).await;
    until("the end", || !reads(&engine)).await;
    assert_eq!(seen.calls().len(), 3);
    assert_eq!(seen.opened.load(Atomic::Relaxed), 3);
}

#[tokio::test]
async fn values_too_slow_for_the_first_pass_are_shown_by_the_second() {
    let names = ["a.val", "b.val", "c.val", "d.val", "e.val"];
    let files = names.map(|name| (name, "late 7"));
    let (_root, engine) = test_support::engine(&files).await;
    fake::attach(&engine, Duration::ZERO);
    engine.content_screen(LEFT, Some(screen(&engine, &names)));
    until("the last value", || shown(&engine, "e.val").is_some()).await;
    for name in names {
        assert_eq!(shown(&engine, name), Some(ContentValue::Integer(7)));
    }
}

#[tokio::test]
async fn a_file_that_could_not_be_read_is_asked_once_while_the_folder_is_shown() {
    let (_root, engine) = test_support::engine(&[("a.val", "locked"), ("b.val", "2")]).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    for rows in [&["a.val", "b.val"][..], &["b.val"], &["b.val", "a.val"]] {
        engine.content_screen(LEFT, Some(screen(&engine, rows)));
        until("the end", || !reads(&engine)).await;
    }
    assert_eq!(seen.calls().len(), 2, "scrolling does not ask again");
    engine.content_screen(LEFT, None);
    engine.content_screen(LEFT, Some(screen(&engine, &["a.val"])));
    until("the next look", || seen.calls().len() == 3).await;
}
