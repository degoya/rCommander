//! Fields read file by file, by a fake plugin (`fake.rs`).

use std::{sync::atomic::Ordering, time::Duration};

use super::*;
use crate::{
    PanelId,
    columns::content::fake::{self, field},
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
