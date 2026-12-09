//! `plugins.revoke_key` and `plugins.revoke_digest` (RC-120-25) over a real plugin folder and
//! database: the revoked plugin stops loading at once and after a restart, stays listed with the
//! reason, a second revocation changes nothing and an unknown key or version is refused.

use std::path::Path;

use rc_db::Db;
use rc_plugin_host::{
    installed, key_fingerprint, sha256_hex,
    test_support::{signing_key, viewer_package},
};

use crate::{
    Command, Engine, EngineEvent, Outcome, PluginInfo, PluginsOutcome, plugins::ViewerPlugins,
    test_support,
};

const ID: &str = "019d0000-0000-7000-8000-0000000000a1";

struct Setup {
    root: tempfile::TempDir,
    engine: Engine,
    db: Db,
}

impl Setup {
    /// An engine with a database, a plugin folder and version 1.0.0 of `ID` installed under a
    /// key the install confirmed.
    async fn installed() -> Self {
        let root = tempfile::tempdir().expect("temp dir");
        let engine = test_support::headless(root.path()).await;
        let db = Db::open_in_memory().await.expect("db");
        assert!(engine.attach_db(db.clone()));
        assert!(engine.attach_plugins(root.path().join("data"), None));
        let setup = Self { root, engine, db };
        setup.install("1.0.0").await.expect("installed");
        setup
    }

    fn data(&self) -> &Path {
        self.engine.plugins_data_dir().expect("attached")
    }

    async fn install(&self, version: &str) -> Result<Outcome, crate::EngineError> {
        let path = self.root.path().join(format!("csv-{version}.rcplug"));
        let bytes = viewer_package(ID, version, "author-v1", &signing_key(7), true);
        std::fs::write(&path, &bytes).expect("write");
        self.engine
            .dispatch(Command::InstallPlugin {
                path: path.display().to_string(),
                fingerprint: Some(fingerprint()),
                digest: sha256_hex(&bytes),
            })
            .await
    }

    async fn run(&self, command: Command) -> PluginsOutcome {
        match self.engine.dispatch(command).await.expect("the command") {
            Outcome::Plugins(outcome) => *outcome,
            other => panic!("a plugins outcome, got {other:?}"),
        }
    }

    async fn plugin(&self) -> PluginInfo {
        match self
            .run(Command::ListPlugins {
                id: Some(ID.into()),
            })
            .await
        {
            PluginsOutcome::List { mut plugins, .. } => plugins.remove(0),
            other => panic!("a list, got {other:?}"),
        }
    }

    /// The versions `rc_plugin_host::installed::list` loads - what every loader runs.
    fn loaded(&self) -> Vec<String> {
        installed::list(self.data())
            .expect("list")
            .into_iter()
            .map(|plugin| plugin.manifest.version)
            .collect()
    }

    /// Whether the loaded viewers are the window's to drop now.
    fn announced(events: &mut tokio::sync::broadcast::Receiver<EngineEvent>) -> bool {
        let mut announced = false;
        while let Ok(event) = events.try_recv() {
            announced |= matches!(event, EngineEvent::PluginsChanged);
        }
        announced
    }
}

fn fingerprint() -> String {
    key_fingerprint(&signing_key(7).verifying_key())
}

fn revoke_key(fingerprint: String) -> Command {
    Command::RevokePluginKey { fingerprint }
}

#[tokio::test]
async fn a_revoked_key_unloads_its_plugin_and_keeps_it_from_loading_again() {
    let setup = Setup::installed().await;
    assert_eq!(setup.loaded(), ["1.0.0"]);
    let before = setup.plugin().await;
    assert!(
        before.key_confirmed,
        "a confirmed key is offered for revocation"
    );
    assert_eq!(before.key_fingerprint, Some(fingerprint()));

    let mut events = setup.engine.subscribe();
    let outcome = setup.run(revoke_key(fingerprint())).await;
    assert_eq!(
        outcome,
        PluginsOutcome::KeyRevoked {
            fingerprint: fingerprint(),
            revoked: true
        }
    );
    // The running plugin is unloaded: the window hears of it and loads nothing of it again.
    assert!(Setup::announced(&mut events));
    assert!(setup.loaded().is_empty());
    assert!(
        ViewerPlugins::load(&setup.engine, Some(&setup.db))
            .await
            .is_empty()
    );

    // Still listed, as revoked.
    let after = setup.plugin().await;
    assert_eq!(after.refused.as_deref(), Some("plugin_key_revoked"));
    assert_eq!(after.version, None);
    assert!(!after.key_confirmed);

    // A new package under the same key is refused, the confirmation offered with it too.
    let refused = setup.install("1.1.0").await.expect_err("revoked");
    assert_eq!(refused.code(), "plugin_key_revoked");

    // A restart loads it no more either.
    setup.engine.start_plugins().await.expect("start");
    assert!(setup.loaded().is_empty());
    let key = setup.db.plugin_keys().await.expect("keys").remove(0);
    assert!(key.revoked_at.is_some());
}

#[tokio::test]
async fn a_second_revocation_of_a_key_changes_nothing() {
    let setup = Setup::installed().await;
    setup.run(revoke_key(fingerprint())).await;
    let mut events = setup.engine.subscribe();
    let again = setup.run(revoke_key(fingerprint())).await;
    assert_eq!(
        again,
        PluginsOutcome::KeyRevoked {
            fingerprint: fingerprint(),
            revoked: false
        }
    );
    assert!(!Setup::announced(&mut events), "nothing changed");
}

#[tokio::test]
async fn an_unknown_fingerprint_is_refused_and_revokes_nothing() {
    let setup = Setup::installed().await;
    let stranger = key_fingerprint(&signing_key(9).verifying_key());
    let refused = setup
        .engine
        .dispatch(revoke_key(stranger))
        .await
        .expect_err("unknown");
    assert_eq!(refused.code(), "plugin_key_not_found");
    assert_eq!(setup.loaded(), ["1.0.0"]);
    let keys = setup.db.plugin_keys().await.expect("keys");
    assert!(keys.iter().all(|key| key.revoked_at.is_none()));
}

#[tokio::test]
async fn a_withdrawn_version_is_unloaded_and_a_second_withdrawal_changes_nothing() {
    let setup = Setup::installed().await;
    let mut events = setup.engine.subscribe();
    let PluginsOutcome::DigestRevoked {
        id,
        version,
        digest,
        revoked,
    } = setup
        .run(Command::RevokePluginDigest {
            id: ID.into(),
            version: "1.0.0".into(),
            reason: Some("  a broken build  ".into()),
        })
        .await
    else {
        panic!("withdrawn");
    };
    assert_eq!(
        (id.as_str(), version.as_str(), revoked),
        (ID, "1.0.0", true)
    );
    assert!(Setup::announced(&mut events));
    assert!(setup.loaded().is_empty());
    assert_eq!(
        setup.db.plugin_digest_revocations().await.expect("digests"),
        std::slice::from_ref(&digest)
    );
    let after = setup.plugin().await;
    assert_eq!(after.refused.as_deref(), Some("plugin_digest_revoked"));
    assert_eq!(
        after.versions[0].refused.as_deref(),
        Some("plugin_digest_revoked")
    );

    let again = setup
        .run(Command::RevokePluginDigest {
            id: ID.into(),
            version: "1.0.0".into(),
            reason: None,
        })
        .await;
    assert_eq!(
        again,
        PluginsOutcome::DigestRevoked {
            id: ID.into(),
            version: "1.0.0".into(),
            digest,
            revoked: false
        }
    );
    assert!(!Setup::announced(&mut events), "nothing changed");
    setup.engine.start_plugins().await.expect("start");
    assert!(setup.loaded().is_empty(), "nor after a restart");
}

#[tokio::test]
async fn a_version_that_is_not_installed_is_refused() {
    let setup = Setup::installed().await;
    for (id, version) in [
        (ID, "9.9.9"),
        ("019d0000-0000-7000-8000-0000000000ff", "1.0.0"),
    ] {
        let refused = setup
            .engine
            .dispatch(Command::RevokePluginDigest {
                id: id.into(),
                version: version.into(),
                reason: None,
            })
            .await
            .expect_err("not installed");
        assert_eq!(refused.code(), "plugin_not_found");
    }
    assert!(
        setup
            .db
            .plugin_digest_revocations()
            .await
            .expect("digests")
            .is_empty()
    );
    assert_eq!(setup.loaded(), ["1.0.0"]);
}
