//! Fields read file by file, by a fake plugin (`fake.rs`).

use std::{sync::atomic::Ordering, time::Duration};

use super::*;
use crate::{
    PanelId,
    columns::content::fake::{self, field, until},
    recover::LockOrRecover as _,
    test_support,
};

/// `name` of the left panel, with its folder.
fn listed(engine: &Engine, name: &str) -> (VfsPath, Entry) {
    let state = engine.state();
    let panel = state.panel(PanelId::Left);
    let entry = panel.entries.iter().find(|entry| entry.name == name);
    (panel.path.clone(), entry.expect("listed").clone())
}

const FILES: &[(&str, &str)] = &[
    ("a.val", "slow 9"),
    ("b.val", "10"),
    ("c.txt", "7"),
    (".ssh/d.val", "3"),
    ("e.val", "none"),
];

#[tokio::test]
async fn a_file_answers_and_one_no_plugin_claims_has_no_value() {
    let (_root, engine) = test_support::engine(FILES).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    let mut reader = FieldReader::new(&engine, Arc::default()).await;
    for (name, value) in [
        ("a.val", Some(Value::Integer(9))),
        ("b.val", Some(Value::Integer(10))),
        ("c.txt", None),
        ("e.val", None),
    ] {
        let (folder, entry) = listed(&engine, name);
        let read = reader.read(&folder, &entry, &[field()]).await;
        assert_eq!(read, Ok(vec![value]), "{name}");
    }
    assert_eq!(
        seen.opened.load(Ordering::Relaxed),
        1,
        "one plugin a folder"
    );
    assert!(seen.calls().iter().all(|(name, _)| name != "c.txt"));
}

#[tokio::test]
async fn the_quick_pass_does_not_wait_for_a_slow_value() {
    let (_root, engine) = test_support::engine(FILES).await;
    fake::attach(&engine, Duration::ZERO);
    let mut reader = FieldReader::new(&engine, Arc::default()).await;
    let (folder, slow) = listed(&engine, "a.val");
    let read = reader.quick(&folder, &slow, &[field()]).await;
    assert_eq!(read, Ok(vec![Err(Slow)]));
    let (folder, entry) = listed(&engine, "b.val");
    let read = reader.quick(&folder, &entry, &[field()]).await;
    assert_eq!(read, Ok(vec![Ok(Some(Value::Integer(10)))]));
}

#[tokio::test]
async fn a_raised_stop_ends_the_reading() {
    let (_root, engine) = test_support::engine(FILES).await;
    fake::attach(&engine, Duration::ZERO);
    let stop = Arc::new(AtomicBool::new(true));
    let mut reader = FieldReader::new(&engine, stop).await;
    let (folder, entry) = listed(&engine, "b.val");
    let read = reader.read(&folder, &entry, &[field()]).await;
    assert_eq!(read, Err(ReadStopped));
}

/// How many values the cache holds.
fn cached(engine: &Engine) -> usize {
    let cache = &engine.inner.content.cache;
    cache.lock_or_recover("content.cache").len()
}

/// A plugin told to stop may answer "cancelled" for each value: that is no file without a value.
#[tokio::test]
async fn an_answer_after_the_stop_is_not_kept() {
    let (_root, engine) = test_support::engine(&[("a.val", "endless")]).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    let stop = Arc::new(AtomicBool::new(false));
    let mut reader = FieldReader::new(&engine, Arc::clone(&stop)).await;
    let (folder, entry) = listed(&engine, "a.val");
    let fields = [field()];
    let stopping = async {
        until("the call", || !seen.calls().is_empty()).await;
        stop.store(true, Ordering::Relaxed);
    };
    let (read, ()) = tokio::join!(reader.read(&folder, &entry, &fields), stopping);
    assert_eq!(read, Err(ReadStopped));
    assert_eq!(cached(&engine), 0);
}

/// Running out of the first pass's time makes a value slow, not the plugin a broken one.
#[tokio::test]
async fn a_value_the_first_pass_has_no_time_for_is_slow() {
    let files = [
        ("a.val", "late 1"),
        ("b.val", "late 2"),
        ("c.val", "late 3"),
        ("d.val", "late 4"),
    ];
    let (_root, engine) = test_support::engine(&files).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    let mut reader = FieldReader::new(&engine, Arc::default()).await;
    for (name, _) in files {
        let (folder, entry) = listed(&engine, name);
        let read = reader.quick(&folder, &entry, &[field()]).await;
        assert_eq!(read, Ok(vec![Err(Slow)]), "{name}");
    }
    assert_eq!(cached(&engine), 0);
    let quick = seen.calls().len();
    assert_eq!(quick, 2, "the other files are left to the slow pass");
    for (value, (name, _)) in (1..).zip(files) {
        let (folder, entry) = listed(&engine, name);
        let read = reader.read(&folder, &entry, &[field()]).await;
        assert_eq!(read, Ok(vec![Some(Value::Integer(value))]), "{name}");
    }
}

/// A file that could not be read has no value for now: asked once by a reader, by the next again.
#[tokio::test]
async fn a_file_that_could_not_be_read_is_asked_again_by_the_next_reader() {
    let (_root, engine) = test_support::engine(&[("a.val", "locked")]).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    let (folder, entry) = listed(&engine, "a.val");
    for readers in 1..=2 {
        let mut reader = FieldReader::new(&engine, Arc::default()).await;
        for _ in 0..2 {
            let read = reader.read(&folder, &entry, &[field()]).await;
            assert_eq!(read, Ok(vec![None]));
        }
        assert_eq!(seen.calls().len(), readers);
        assert_eq!(cached(&engine), 0);
    }
}

#[tokio::test]
async fn a_field_is_named_by_its_prefix() {
    let (_root, engine) = test_support::engine(FILES).await;
    fake::attach(&engine, Duration::ZERO);
    let catalogue = engine.content_plugins().await;
    assert_eq!(catalogue.named("fake.size.px"), Some(field()));
    assert_eq!(catalogue.name_of(&field()).as_deref(), Some("fake.size.px"));
    assert!(catalogue.named("fake.size").is_some(), "its first unit");
    for wrong in [
        "",
        "fake",
        "fake.",
        "fake.size.mm",
        "other.size",
        "fake.size.px.x",
        ".size",
    ] {
        assert_eq!(catalogue.named(wrong), None, "{wrong}");
    }
    let mut twice = ContentCatalogue::clone(&catalogue);
    let same = twice.plugins[0].clone();
    twice.plugins.push(same);
    assert_eq!(
        twice.named("fake.size"),
        None,
        "two plugins with one prefix"
    );
}
