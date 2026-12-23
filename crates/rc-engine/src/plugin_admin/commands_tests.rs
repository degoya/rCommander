//! `plugins.list` with one plugin (RC-100-75): the summary of every retained call, and at most
//! `plugins.recent_calls_shown` of the latest calls - 0 none; what a preview says and what an install refuses.

use rc_db::{Db, NewPluginExecution};
use rc_plugin_host::{
    KeyStatus, key_fingerprint, public_key_base64, sha256_hex,
    test_support::{
        component_importing_http, connection_package, current_connection_component,
        current_filesystem_component, current_secrets_component, filesystem_package,
        secrets_package_with, signing_key, viewer_package, viewer_package_unchecked,
    },
};
use serde_json::json;

use super::*;
use crate::{
    Command,
    settings::{DEFAULT_RECENT_CALLS_SHOWN, RECENT_CALLS_SHOWN_KEY},
    test_support,
};

const ID: &str = "019d0000-0000-7000-8000-0000000000a1";
const SECOND: &str = "019d0000-0000-7000-8000-0000000000a2";

/// An engine with a database, a plugin folder and the plugin `ID` installed; the temporary
/// folder lives as long as the engine is used.
async fn installed() -> (tempfile::TempDir, Engine, Db) {
    let root = tempfile::tempdir().expect("temp dir");
    let engine = test_support::headless(root.path()).await;
    let db = Db::open_in_memory().await.expect("db");
    assert!(engine.attach_db(db.clone()));
    assert!(engine.attach_plugins(root.path().join("data"), None));
    let path = root.path().join("csv-1.0.0.rcplug");
    let bytes = viewer_package(ID, "1.0.0", "author-v1", &signing_key(7), true);
    std::fs::write(&path, &bytes).expect("write");
    engine
        .dispatch(Command::InstallPlugin {
            path: path.display().to_string(),
            fingerprint: Some(key_fingerprint(&signing_key(7).verifying_key())),
            digest: sha256_hex(&bytes),
        })
        .await
        .expect("installed");
    (root, engine, db)
}

async fn record(db: &Db, count: usize, outcome: &str, code: Option<&str>) {
    for _ in 0..count {
        db.record_plugin_execution(&NewPluginExecution {
            plugin_id: ID.to_owned(),
            plugin_version: "1.0.0".to_owned(),
            plugin_type: "viewer".to_owned(),
            operation: "open".to_owned(),
            outcome: outcome.to_owned(),
            code: code.map(str::to_owned),
            duration_ms: 6,
        })
        .await
        .expect("record");
    }
}

async fn list(engine: &Engine, id: Option<&str>) -> PluginsOutcome {
    match engine
        .dispatch(Command::ListPlugins {
            id: id.map(str::to_owned),
        })
        .await
        .expect("listed")
    {
        Outcome::Plugins(outcome) => *outcome,
        other => panic!("a plugins outcome, got {other:?}"),
    }
}

#[tokio::test]
async fn the_engine_answers_at_most_the_calls_the_setting_allows_and_the_summary_of_all() {
    let (_root, engine, db) = installed().await;
    record(&db, 20, "ok", None).await;
    record(&db, 2, "crash", Some("plugin_crashed")).await;

    let PluginsOutcome::List {
        executions,
        summary,
        calls_shown,
        ..
    } = list(&engine, Some(ID)).await
    else {
        panic!("a list");
    };
    assert_eq!(calls_shown, DEFAULT_RECENT_CALLS_SHOWN);
    assert_eq!(executions.len(), 10);
    assert_eq!(executions[0].outcome, "crash", "newest first");
    let summary = summary.expect("a summary with an id");
    assert_eq!((summary.calls, summary.failures), (22, 2));
    assert_eq!(summary.last_failure.as_deref(), Some("plugin_crashed"));
    assert_eq!(summary.mean_duration_ms, 6);

    engine
        .set_protected_setting(RECENT_CALLS_SHOWN_KEY, &json!(3))
        .await
        .expect("the window may");
    let PluginsOutcome::List { executions, .. } = list(&engine, Some(ID)).await else {
        panic!("a list");
    };
    assert_eq!(executions.len(), 3);

    // Without an id: no calls, no summary.
    let PluginsOutcome::List {
        executions,
        summary,
        ..
    } = list(&engine, None).await
    else {
        panic!("a list");
    };
    assert!(executions.is_empty() && summary.is_none());
}

#[tokio::test]
async fn zero_hides_the_calls_but_keeps_the_summary() {
    let (_root, engine, db) = installed().await;
    record(&db, 4, "ok", None).await;
    engine
        .set_protected_setting(RECENT_CALLS_SHOWN_KEY, &json!(0))
        .await
        .expect("the window may");
    let PluginsOutcome::List {
        executions,
        summary,
        calls_shown,
        ..
    } = list(&engine, Some(ID)).await
    else {
        panic!("a list");
    };
    assert_eq!(calls_shown, 0);
    assert!(executions.is_empty());
    assert_eq!(summary.map(|summary| summary.calls), Some(4));
}

#[tokio::test]
async fn the_setting_refuses_more_than_its_maximum() {
    let (_root, engine, _db) = installed().await;
    let refused = engine
        .set_protected_setting(RECENT_CALLS_SHOWN_KEY, &json!(101))
        .await
        .expect_err("above the maximum");
    assert_eq!(refused.code(), "setting_invalid");
}

/// RC-080-69: a confirmed key is stored only once the package verified in full; a component the
/// host refuses to compile leaves no trusted key behind.
#[tokio::test]
async fn a_package_that_does_not_compile_leaves_no_trusted_key() {
    let root = tempfile::tempdir().expect("temp dir");
    let engine = test_support::headless(root.path()).await;
    let db = Db::open_in_memory().await.expect("db");
    assert!(engine.attach_db(db.clone()));
    assert!(engine.attach_plugins(root.path().join("data"), None));
    let key = signing_key(9);
    let path = root.path().join("broken-1.0.0.rcplug");
    let bytes =
        viewer_package_unchecked(ID, "1.0.0", "author-v9", &key, &component_importing_http());
    std::fs::write(&path, &bytes).expect("write");
    let refused = engine
        .dispatch(Command::InstallPlugin {
            path: path.display().to_string(),
            fingerprint: Some(key_fingerprint(&key.verifying_key())),
            digest: sha256_hex(&bytes),
        })
        .await
        .expect_err("a viewer importing http does not compile");
    assert_ne!(refused.code(), "plugin_key_untrusted");
    assert!(
        db.plugin_keys().await.expect("keys").is_empty(),
        "the key is not trusted"
    );
}

/// The preview names the tree of a file-system and of a connection plugin, as the list does once
/// one is installed; a viewer has none.
#[tokio::test]
async fn a_preview_names_the_tree() {
    let (root, engine, _db) = installed().await;
    let key = signing_key(7);
    let packages = [
        (
            filesystem_package(ID, "author-v1", &key, &current_filesystem_component()),
            Some(("testfs", "append")),
        ),
        (
            connection_package(ID, "author-v1", &key, &current_connection_component()),
            Some(("teststore", "whole_writes")),
        ),
        (viewer_package(ID, "1.0.1", "author-v1", &key, true), None),
    ];
    for (at, (bytes, expected)) in packages.into_iter().enumerate() {
        let path = root.path().join(format!("{at}.rcplug"));
        std::fs::write(&path, bytes).expect("write");
        let path = path.display().to_string();
        let shown = engine
            .dispatch(Command::PreviewPlugin { path })
            .await
            .expect("a preview");
        let Outcome::Plugins(shown) = shown else {
            panic!("a plugins outcome, got {shown:?}");
        };
        let PluginsOutcome::Preview { filesystem, .. } = *shown else {
            panic!("a preview");
        };
        let Some((scheme, feature)) = expected else {
            assert_eq!(filesystem, None);
            continue;
        };
        let tree = filesystem.expect("a tree");
        assert_eq!(tree.scheme, scheme);
        assert!(tree.features.iter().any(|own| own == feature), "{tree:?}");
    }
}

/// RC-130-16: the preview names as added only what is new against the installed version - nothing
/// for a first installation, the same version or one that asks for less, a moved target alone.
#[tokio::test]
async fn a_preview_adds_only_what_the_installed_version_did_not_have() {
    const SOURCE: &str = "019d0000-0000-7000-8000-0000000000b1";
    let (root, engine, _db) = installed().await;
    let key = signing_key(7);
    let path = root.path().join("source.rcplug").display().to_string();
    let granted = |port: u16| format!("\n[capabilities]\nnet_http = {{ loopback = {port} }}\n");
    let steps = [
        ("the first installation", granted(8087), vec![]),
        ("the same version", granted(8087), vec![]),
        (
            "a moved target",
            granted(8088),
            vec!["net_http localhost:8088"],
        ),
        ("a right given up", String::new(), vec![]),
    ];
    for (at, (what, grant, expected)) in steps.into_iter().enumerate() {
        let component = current_secrets_component();
        let bytes = secrets_package_with(SOURCE, "author-v1", &key, &component, &grant);
        std::fs::write(&path, &bytes).expect("write");
        let shown = engine
            .dispatch(Command::PreviewPlugin { path: path.clone() })
            .await
            .expect("a preview");
        let Outcome::Plugins(shown) = shown else {
            panic!("a plugins outcome, got {shown:?}");
        };
        let PluginsOutcome::Preview {
            added_permissions, ..
        } = *shown
        else {
            panic!("a preview");
        };
        assert_eq!(added_permissions, expected, "{what}");
        if at == 0 {
            engine
                .dispatch(Command::InstallPlugin {
                    path: path.clone(),
                    fingerprint: None,
                    digest: sha256_hex(&bytes),
                })
                .await
                .expect("installed");
        }
    }
}

/// A second plugin signed by the key `installed` confirmed as `author-v1`, naming it `key_id`,
/// written into `root`; its path and bytes.
fn second_plugin(root: &tempfile::TempDir, key_id: &str) -> (String, Vec<u8>) {
    let path = root.path().join("second.rcplug");
    let bytes = viewer_package(SECOND, "1.0.0", key_id, &signing_key(7), true);
    std::fs::write(&path, &bytes).expect("write");
    (path.display().to_string(), bytes)
}

/// RC-130-15: a key confirmed under one key id is refused under another - in the preview, before
/// a fingerprint is asked for, and by the install, which stores nothing; under its own id the
/// same plugin installs and runs. Revoked, the key is revoked under the other id too.
#[tokio::test]
async fn a_key_confirmed_under_another_id_is_refused_and_names_it() {
    let (root, engine, db) = installed().await;
    let preview = async |path: &str| {
        let shown = engine
            .dispatch(Command::PreviewPlugin {
                path: path.to_owned(),
            })
            .await
            .expect("a preview");
        let Outcome::Plugins(shown) = shown else {
            panic!("a plugins outcome, got {shown:?}");
        };
        let PluginsOutcome::Preview {
            preview,
            installable,
            ..
        } = *shown
        else {
            panic!("a preview");
        };
        (preview, installable)
    };
    let install = async |path: &str, bytes: &[u8]| {
        engine
            .dispatch(Command::InstallPlugin {
                path: path.to_owned(),
                fingerprint: Some(key_fingerprint(&signing_key(7).verifying_key())),
                digest: sha256_hex(bytes),
            })
            .await
    };

    let (path, bytes) = second_plugin(&root, "second-v1");
    let (shown, installable) = preview(&path).await;
    assert_eq!(shown.key, KeyStatus::OtherId);
    assert_eq!(shown.known_key_id.as_deref(), Some("author-v1"));
    assert!(!installable);
    let refused = install(&path, &bytes).await.expect_err("another id");
    assert_eq!(refused.code(), "plugin_key_other_id");
    assert!(refused.to_string().contains("author-v1"), "{refused}");
    let keys = db.plugin_keys().await.expect("keys");
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].key_id, "author-v1");
    let listed = async || match list(&engine, None).await {
        PluginsOutcome::List { plugins, .. } => plugins,
        other => panic!("a list, got {other:?}"),
    };
    assert_eq!(listed().await.len(), 1, "nothing is installed");

    let (path, bytes) = second_plugin(&root, "author-v1");
    install(&path, &bytes).await.expect("its own id");
    let plugins = listed().await;
    assert_eq!(plugins.len(), 2);
    assert!(plugins.iter().all(|plugin| plugin.version.is_some()));

    engine
        .dispatch(Command::RevokePluginKey {
            fingerprint: key_fingerprint(&signing_key(7).verifying_key()),
        })
        .await
        .expect("revoked");
    let (path, bytes) = second_plugin(&root, "third-v1");
    let (shown, installable) = preview(&path).await;
    assert_eq!((shown.key, installable), (KeyStatus::Revoked, false));
    let refused = install(&path, &bytes).await.expect_err("revoked");
    assert_eq!(refused.code(), "plugin_key_revoked");
}

/// RC-130-15: a confirmed key the database does not take, because another call decided in between,
/// is no success: the package is judged by what is trusted now.
#[tokio::test]
async fn a_key_decided_about_in_between_is_judged_anew() {
    let (root, engine, db) = installed().await;
    let fingerprint = key_fingerprint(&signing_key(7).verifying_key());
    // The install as it stands once the person's confirmation verified the package.
    let store = async |key_id: &str, seed: u8| {
        let key = signing_key(seed);
        let bytes = viewer_package(SECOND, "1.0.0", key_id, &key, true);
        let mut trial = PluginState::default();
        trial
            .trusted_keys
            .insert(key_id.to_owned(), public_key_base64(&key));
        let keys = engine.installed_keys().await.expect("keys");
        let package = verify(&trial, &keys, bytes.clone())
            .await
            .expect("ran")
            .expect("verifies");
        engine
            .store_confirmed_key(
                package,
                &key_fingerprint(&key.verifying_key()),
                &keys,
                bytes,
            )
            .await
            .map(|package| package.manifest.key_id.clone())
            .map_err(|error| error.code())
    };
    assert_eq!(store("author-v1", 7).await, Ok("author-v1".to_owned()));
    assert_eq!(store("second-v1", 7).await, Err("plugin_key_other_id"));
    assert_eq!(store("author-v1", 8).await, Err("plugin_key_mismatch"));
    assert!(db.revoke_plugin_key(&fingerprint).await.expect("revoke"));
    assert_eq!(store("author-v1", 7).await, Err("plugin_key_revoked"));
    assert_eq!(store("second-v1", 7).await, Err("plugin_key_revoked"));
    assert_eq!(db.plugin_keys().await.expect("keys").len(), 1);
    drop(root);
}
