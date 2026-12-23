//! The trees the engine knows: where they are named and shown, who is asked, and what happens
//! when their plugin goes.

use std::{fs, path::Path, sync::atomic::Ordering, time::Duration};

use rc_ops::{JobOptions, JobSnapshot, JobState};
use rc_plugin_host::{
    key_fingerprint, sha256_hex,
    test_support::{current_filesystem_component, filesystem_package, signing_key},
};
use rc_vfs::{BackendId, VfsPath};

use super::super::test_support::{FULL, FakeTree, PLUGIN, at};
use crate::{
    Command, CursorTarget, DriveGroup, DriveKind, Engine, Outcome, PanelId, PluginsOutcome,
    TransferRequest,
    test_support::{engine, engine_with_db, expect_drives, expect_jobs, expect_panel, stored_zip},
};

const ID: &str = "019d0000-0000-7000-8000-0000000000d1";
const OTHER: &str = "019d0000-0000-7000-8000-0000000000d2";

fn go(path: &str) -> Command {
    Command::Navigate {
        panel: Some(PanelId::Left),
        path: path.to_owned(),
    }
}

fn copy(source: &str, target: &str) -> Command {
    Command::OpsCopy(TransferRequest {
        panel: None,
        sources: vec![source.to_owned()],
        target: Some(target.to_owned()),
        options: JobOptions::default(),
        rename_mask: None,
    })
}

async fn finished(engine: &Engine, outcome: Outcome) -> JobSnapshot {
    let job = match outcome {
        Outcome::Job(job) => *job,
        other => expect_jobs(other).remove(0),
    };
    tokio::time::timeout(Duration::from_secs(20), engine.ops().wait(job.id))
        .await
        .expect("in time")
        .expect("known")
}

#[tokio::test]
async fn a_tree_is_named_by_its_scheme() {
    let (_root, engine) = engine(&[]).await;
    assert_eq!(engine.locate_tree("mem:///a").await, None, "no plugin");
    let _fake = FakeTree::planted(&engine, FULL);
    for (written, path) in [
        ("mem:///", "/"),
        ("mem:///a/../b", "/b"),
        ("MEM:///../../b/", "/b"),
    ] {
        assert_eq!(
            engine.locate_tree(written).await,
            Some(at(path)),
            "{written}"
        );
    }
    for written in ["zip:///a", "/mem:///a", "mem:/a", "a/mem:///b", ""] {
        assert_eq!(engine.locate_tree(written).await, None, "{written}");
    }
    assert_eq!(
        engine.tree_location(&at("/b/c")).as_deref(),
        Some("mem:///b/c")
    );
    assert_eq!(engine.tree_location(&at("/")).as_deref(), Some("mem:///"));
    assert_eq!(engine.tree_location(&VfsPath::local("/b")), None);
}

#[tokio::test]
async fn a_location_without_its_plugin_says_so() {
    let (_root, engine) = engine(&[]).await;
    let refused = engine.vfs(&at("/a")).map(drop).expect_err("no plugin");
    assert_eq!(refused.code(), "plugin_tree_missing");
    let refused = engine
        .show_path(PanelId::Left, at("/a"))
        .await
        .expect_err("no plugin");
    assert_eq!(refused.code(), "plugin_tree_missing");
}

/// A connection of the same plugin is another tree: it never falls back to the plugin's own.
#[tokio::test]
async fn a_connections_tree_is_not_the_plugins_own() {
    let (_root, engine) = engine(&[]).await;
    let _fake = FakeTree::planted(&engine, FULL);
    let connection = VfsPath {
        backend: BackendId::Plugin {
            plugin: PLUGIN.to_owned(),
            connection_id: Some(7),
        },
        path: "/".into(),
    };
    assert!(engine.vfs(&at("/")).is_ok());
    let refused = engine.vfs(&connection).map(drop).expect_err("another one");
    assert_eq!(refused.code(), "plugin_connection_not_found");
}

#[tokio::test]
async fn the_drive_bar_has_a_tree_and_opens_it() {
    let (_root, engine) = engine(&[]).await;
    let fake = FakeTree::planted(&engine, FULL);
    fake.dir("/docs");
    let drives = engine
        .dispatch(Command::ListDrives { refresh: false })
        .await
        .expect("listed");
    let drives = expect_drives(drives);
    let tree = drives
        .iter()
        .find(|drive| drive.id == "plugin:test.memory")
        .expect("the tree's drive");
    assert_eq!(
        (tree.group, tree.kind),
        (DriveGroup::Plugins, DriveKind::Plugin)
    );
    assert_eq!(tree.label, "Memory");
    assert_eq!(tree.remote.as_deref(), Some("mem:///"));
    assert_eq!(tree.root, Some(at("/")));

    let shown = expect_panel(engine.dispatch(go("mem:///")).await.expect("shown"));
    assert_eq!(shown.path, at("/"));
    let below = expect_panel(engine.dispatch(go("docs")).await.expect("shown"));
    assert_eq!(below.path, at("/docs"), "a relative path stays in the tree");
}

/// The window's calls and jobs reach the person; the same ones from MCP never do.
#[tokio::test]
async fn only_the_window_is_asked() {
    let (root, engine) = engine(&[("b.txt", "b")]).await;
    assert!(engine.attach_read_judge(|_: &Path| None));
    let fake = FakeTree::planted(&engine, FULL);
    fake.dir("/d").file("/a.txt", b"a");
    fake.asks.store(true, Ordering::SeqCst);
    let answered = || fake.answered.load(Ordering::SeqCst);
    let list = || Command::ListDir {
        panel: None,
        path: Some("mem:///".to_owned()),
    };
    let here = root.path().display().to_string();

    engine.dispatch_mcp(list()).await.expect("listed");
    for (source, target) in [("mem:///a.txt", here.as_str()), ("b.txt", "mem:///d")] {
        let queued = engine
            .dispatch_mcp(copy(source, target))
            .await
            .expect("queued");
        let done = finished(&engine, queued).await;
        assert_eq!(done.state, JobState::Completed, "{done:?}");
        assert!(done.failures.is_empty(), "{done:?}");
    }
    assert_eq!(fake.bytes("/d/b.txt").as_deref(), Some(&b"b"[..]));
    assert!(root.path().join("a.txt").is_file());
    assert!(fake.calls().len() > 3, "it was called");
    assert_eq!(answered(), 0, "a call of MCP asks nobody");

    engine.dispatch(list()).await.expect("listed");
    let listed = answered();
    assert!(listed > 0, "a call of the window asks");
    fs::remove_file(root.path().join("a.txt")).expect("removed");
    let queued = engine
        .dispatch(copy("mem:///a.txt", &here))
        .await
        .expect("queued");
    finished(&engine, queued).await;
    assert!(answered() > listed, "so does a job of the window");
}

/// The person enters the archive `name` in `folder` in the left panel.
async fn open_archive(engine: &Engine, folder: &str, name: &str) {
    let panel = Some(PanelId::Left);
    let target = CursorTarget::Name(name.to_owned());
    for command in [
        go(folder),
        Command::SetCursor { panel, target },
        Command::OpenEntry { panel },
    ] {
        engine.dispatch(command).await.expect("shown");
    }
}

/// A plugin that goes takes its panels home, one that shows an archive in its tree too.
#[tokio::test]
async fn panels_leave_a_tree_that_is_gone() {
    let (_root, engine) = engine(&[]).await;
    let fake = FakeTree::planted(&engine, FULL);
    fake.dir("/d")
        .file("/a.zip", &stored_zip(&[("x.txt", b"x")]));
    open_archive(&engine, "mem:///", "a.zip").await;
    let inside = engine.state().panel(PanelId::Left).path.clone();
    assert!(
        matches!(&inside.backend, BackendId::Archive { outer, .. } if **outer == at("/a.zip")),
        "{inside:?}"
    );
    engine
        .show_path(PanelId::Right, at("/d"))
        .await
        .expect("shown");

    engine.uproot_for_test().await;
    for panel in PanelId::BOTH {
        let path = engine.state().panel(panel).path.clone();
        assert_eq!(path.backend, BackendId::Local, "{path:?}");
    }
    assert!(engine.inner.archives.lock().is_empty());
    assert!(engine.vfs(&at("/d")).is_err());
}

async fn install(engine: &Engine, root: &Path, id: &str) -> Result<Outcome, crate::EngineError> {
    let key = signing_key(9);
    let bytes = filesystem_package(id, "tree-v1", &key, &current_filesystem_component());
    let package = root.join(format!("{id}.rcplug"));
    fs::write(&package, &bytes).expect("write");
    engine
        .dispatch(Command::InstallPlugin {
            path: package.display().to_string(),
            fingerprint: Some(key_fingerprint(&key.verifying_key())),
            digest: sha256_hex(&bytes),
        })
        .await
}

/// A scheme is one plugin's; the list names it with its features; switched off, the tree goes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_installed_plugin_has_its_tree_while_it_is_on() {
    let (root, engine) = engine_with_db(&[]).await;
    assert!(engine.attach_plugins(root.path().join("data"), None));
    install(&engine, root.path(), ID).await.expect("installed");
    let refused = install(&engine, root.path(), OTHER)
        .await
        .expect_err("the scheme is taken");
    assert_eq!(refused.code(), "plugin_scheme_taken");

    let listed = engine
        .dispatch(Command::ListPlugins { id: None })
        .await
        .expect("listed");
    let Outcome::Plugins(listed) = listed else {
        panic!("a plugins outcome, got {listed:?}");
    };
    let PluginsOutcome::List { plugins, .. } = *listed else {
        panic!("a list");
    };
    assert_eq!(plugins.len(), 1, "nothing of the refused one stays");
    let tree = plugins[0].filesystem.as_ref().expect("a tree");
    assert_eq!(tree.scheme, "testfs");
    assert!(
        tree.features
            .iter()
            .any(|feature| feature == "rename_folders")
    );

    let root_of = engine.locate_tree("testfs:///").await.expect("its tree");
    assert!(engine.vfs(&root_of).is_ok());
    engine
        .dispatch(Command::DisablePlugin { id: ID.to_owned() })
        .await
        .expect("disabled");
    assert_eq!(engine.locate_tree("testfs:///").await, None);
    assert!(engine.vfs(&root_of).is_err());
}
