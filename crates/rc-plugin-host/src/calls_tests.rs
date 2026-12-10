//! Every plugin world runs its calls through one [`super::Calls`] (RC-120-32): a crash files a
//! record and suspends a plugin whose crash limit it reaches, and the next call of each world is
//! refused before it runs, with no record of its own.

use std::sync::Arc;

use rc_plugin_types::Failure;

use crate::{
    BytesSource, CompareOptions, ComparePlugin, ExecutionLog, InventoryOptions, InventoryPlugin,
    PluginHealth, SecretsOptions, SecretsPlugin, SourceReader, ViewerOptions, ViewerPlugin,
    failure::codes,
    test_fixtures::{compare_manifest, inventory_manifest, secrets_manifest, viewer_manifest},
    testbed::{
        self, TRAP, Testbed, compare::CompareBed, inventory::InventoryBed, secrets::SecretsBed,
    },
};

fn source() -> Arc<dyn SourceReader> {
    Arc::new(BytesSource::new("data.csv", b"a,b\n".to_vec()))
}

/// A plugin suspended at its first failure.
fn health() -> Arc<PluginHealth> {
    Arc::new(PluginHealth::new(1))
}

fn code<T>(result: Result<T, Failure>) -> Option<String> {
    result
        .err()
        .and_then(|failure| failure.code().map(str::to_owned))
}

/// The first call crashed and suspended the plugin; the second was refused and filed nothing.
fn assert_suspended<T>(
    world: &str,
    (first, second): (Result<T, Failure>, Result<T, Failure>),
    health: &PluginHealth,
    log: &ExecutionLog,
    plugin_id: &str,
) {
    assert_eq!(
        code(first).as_deref(),
        Some(codes::PLUGIN_CRASHED),
        "{world}"
    );
    assert!(
        health.is_suspended(),
        "{world}: one crash reaches the limit"
    );
    assert_eq!(
        code(second).as_deref(),
        Some(codes::PLUGIN_SUSPENDED),
        "{world}"
    );
    assert_eq!(
        log.records(plugin_id).len(),
        1,
        "{world}: a refused call is no record"
    );
}

#[tokio::test]
async fn a_crash_suspends_a_plugin_of_every_world() {
    let viewer = ViewerPlugin::new(
        &viewer_manifest(&["text"]),
        &Testbed::new().body(testbed::Export::Probe, TRAP).build(),
        ViewerOptions {
            health: health(),
            ..ViewerOptions::default()
        },
    )
    .expect("a viewer");
    let calls = (viewer.probe(source()).await, viewer.probe(source()).await);
    assert_suspended(
        "viewer",
        calls,
        viewer.health(),
        viewer.execution_log(),
        &viewer.identity().id,
    );

    let secrets = SecretsPlugin::new(
        &secrets_manifest(None),
        &SecretsBed::new()
            .body(testbed::secrets::Export::Status, TRAP)
            .build(),
        SecretsOptions {
            health: health(),
            ..SecretsOptions::default()
        },
    )
    .expect("a secret source");
    let calls = (secrets.status().await, secrets.status().await);
    assert_suspended(
        "secrets",
        calls,
        secrets.health(),
        secrets.execution_log(),
        &secrets.identity().id,
    );

    let inventory = InventoryPlugin::new(
        &inventory_manifest(true),
        &InventoryBed::new().body(TRAP).build(),
        InventoryOptions {
            health: health(),
            ..InventoryOptions::default()
        },
    )
    .expect("an inventory");
    let calls = (inventory.list().await, inventory.list().await);
    assert_suspended(
        "inventory",
        calls,
        inventory.health(),
        inventory.execution_log(),
        &inventory.identity().id,
    );

    let compare = ComparePlugin::new(
        &compare_manifest(),
        &CompareBed::new()
            .body(testbed::compare::Export::Status, TRAP)
            .build(),
        CompareOptions {
            health: health(),
            ..CompareOptions::default()
        },
    )
    .expect("a compare plugin");
    let calls = (compare.status().await, compare.status().await);
    assert_suspended(
        "compare",
        calls,
        compare.health(),
        compare.execution_log(),
        &compare.identity().id,
    );
}
