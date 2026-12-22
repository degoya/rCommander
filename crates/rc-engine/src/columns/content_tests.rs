//! The catalogue: made once, and again after the plugins changed.

use std::{sync::Arc, time::Duration};

use super::fake;
use crate::{EngineEvent, settings::PLUGINS_ENABLED_KEY, test_support};

#[tokio::test]
async fn the_catalogue_is_kept_until_the_plugins_change() {
    let (_root, engine) = test_support::engine(&[]).await;
    fake::attach(&engine, Duration::ZERO);
    let first = engine.content_plugins().await;
    assert_eq!(first.plugins.len(), 1);
    assert!(Arc::ptr_eq(&first, &engine.content_plugins().await));
    for event in [
        EngineEvent::PluginsChanged,
        EngineEvent::SettingChanged {
            key: PLUGINS_ENABLED_KEY.to_owned(),
        },
    ] {
        let before = engine.content_plugins().await;
        engine.publish(event);
        assert!(!Arc::ptr_eq(&before, &engine.content_plugins().await));
    }
    let before = engine.content_plugins().await;
    engine.name_fields_in("de");
    assert_eq!(engine.fields_language().await, "de");
    let named = engine.content_plugins().await;
    assert!(!Arc::ptr_eq(&before, &named), "named again");
    engine.name_fields_in("de");
    assert!(Arc::ptr_eq(&named, &engine.content_plugins().await));
}

#[tokio::test]
async fn before_the_engine_knows_its_plugins_there_is_nothing_and_nothing_is_kept() {
    let (_root, engine) = test_support::engine(&[]).await;
    assert!(engine.content_plugins().await.plugins.is_empty());
    let known = engine.inner.content.catalogue.lock().expect("no panic");
    assert!(known.catalogue.is_none());
}
