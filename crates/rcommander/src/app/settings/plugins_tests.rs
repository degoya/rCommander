//! The Plugins page through `apply`, against an engine over a database and a plugin folder (the
//! GUI acceptance of RC-100-09): Install... previews the package, Install from the preview installs
//! it with the key it showed, Disable switches it off - each checked where the viewer adapter
//! reads it (`rc_plugin_host::installed::list`).

use rc_db::Db;
use rc_engine::KeyStatus;
use rc_plugin_host::{
    installed, package_plugin, public_key_base64,
    test_support::{
        current_filesystem_component, current_secrets_component, secrets_package_with, signing_key,
        viewer_package,
    },
};

use super::{PluginsMsg, PluginsPage, page_message};
use crate::app::{
    Message,
    harness::{Harness, headless_engine},
    settings::{
        self, Page, SettingsMessage,
        plugins_preview::{added, files, key, rights},
    },
};

const ID: &str = "019d0000-0000-7000-8000-0000000000a1";

/// The settings open on the Plugins page, over a database and a plugin folder in `root`.
async fn shown(root: &tempfile::TempDir) -> Harness {
    let engine = headless_engine(root.path()).await;
    let db = Db::open_in_memory().await.expect("db");
    assert!(engine.attach_db(db.clone()));
    assert!(engine.attach_plugins(root.path().join("data"), None));
    let mut harness = Harness::new(engine);
    harness.app.db = Some(db.clone());
    harness.send(Message::Settings(SettingsMessage::Open)).await;
    let loaded = settings::load(harness.app.engine().clone(), db).await;
    harness
        .send(Message::Settings(SettingsMessage::Loaded(
            loaded.map(Box::new),
        )))
        .await;
    harness
        .send(Message::Settings(SettingsMessage::Page(Page::Plugins)))
        .await;
    harness
}

fn page(harness: &Harness) -> &PluginsPage {
    &harness.app.settings.as_ref().expect("open").plugins
}

fn package(root: &tempfile::TempDir, signed: bool) -> String {
    let path = root.path().join("csv.rcplug");
    let bytes = viewer_package(ID, "1.0.0", "author-v1", &signing_key(7), signed);
    std::fs::write(&path, bytes).expect("write");
    path.display().to_string()
}

/// What the viewer adapter would run: the version, and whether it is on.
fn runs(root: &tempfile::TempDir) -> Option<(String, bool)> {
    installed::list(&root.path().join("data"))
        .expect("list")
        .first()
        .map(|plugin| (plugin.manifest.version.clone(), plugin.enabled))
}

#[tokio::test]
async fn install_previews_then_confirms_and_disable_switches_it_off() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = shown(&root).await;
    assert_eq!(page(&harness).plugins.as_deref(), Some(&[][..]));

    let path = package(&root, true);
    harness.send(page_message(PluginsMsg::Path(path))).await;
    harness.send(page_message(PluginsMsg::Preview)).await;
    let preview = page(&harness).preview.clone().expect("the preview");
    assert_eq!(preview.preview.key, KeyStatus::Untrusted);
    assert!(preview.installable);
    crate::app::field_walk::settle_probe::waits(
        crate::app::field_walk::ring_settings_tests::settings_window(&harness),
        "Install",
    )
    .await;
    assert!(
        runs(&root).is_none(),
        "nothing is installed before the confirmation"
    );

    harness.send(page_message(PluginsMsg::Install)).await;
    let shown = page(&harness);
    assert!(shown.preview.is_none() && !shown.busy);
    let plugins = shown.plugins.as_deref().expect("listed");
    assert_eq!(plugins.len(), 1);
    assert_eq!(plugins[0].name, "CSV table");
    assert_eq!(shown.selected.as_deref(), Some(ID));
    assert_eq!(runs(&root), Some(("1.0.0".to_owned(), true)));

    harness
        .send(page_message(PluginsMsg::Enable(ID.to_owned(), false)))
        .await;
    let plugins = page(&harness).plugins.as_deref().expect("listed");
    assert!(!plugins[0].enabled);
    assert_eq!(runs(&root), Some(("1.0.0".to_owned(), false)));
    let note = harness
        .app
        .settings
        .as_ref()
        .and_then(|dialog| dialog.note.clone())
        .expect("a note");
    assert!(!note.1, "not an error: {note:?}");
}

#[tokio::test]
async fn an_unsigned_package_is_shown_but_not_installed_outside_development_mode() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = shown(&root).await;
    harness
        .send(page_message(PluginsMsg::Path(package(&root, false))))
        .await;
    harness.send(page_message(PluginsMsg::Preview)).await;
    let preview = page(&harness).preview.clone().expect("the preview");
    assert_eq!(preview.preview.key, KeyStatus::Unsigned);
    assert!(!preview.installable);
    harness.send(page_message(PluginsMsg::Install)).await;
    assert!(runs(&root).is_none());
    harness.send(page_message(PluginsMsg::CancelPreview)).await;
    assert!(page(&harness).preview.is_none());
}

#[tokio::test]
async fn a_package_that_is_none_is_named_as_an_error() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = shown(&root).await;
    let path = root.path().join("broken.rcplug");
    std::fs::write(&path, b"not a zip").expect("write");
    harness
        .send(page_message(PluginsMsg::Path(path.display().to_string())))
        .await;
    harness.send(page_message(PluginsMsg::Preview)).await;
    let dialog = harness.app.settings.as_ref().expect("open");
    assert!(dialog.plugins.preview.is_none() && !dialog.plugins.busy);
    assert!(dialog.note.as_ref().is_some_and(|(_, error)| *error));
}

/// The audit's D8: Save took the plugin's typed settings before they were stored, so a refusal
/// lost them. They stay until the plugin took them.
#[tokio::test]
async fn a_refused_plugin_setting_keeps_what_was_typed() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = shown(&root).await;
    harness
        .send(page_message(PluginsMsg::Path(package(&root, true))))
        .await;
    harness.send(page_message(PluginsMsg::Preview)).await;
    harness.send(page_message(PluginsMsg::Install)).await;
    assert_eq!(page(&harness).selected.as_deref(), Some(ID));

    harness
        .send(page_message(PluginsMsg::Setting(
            "no_such_setting".into(),
            "typed".into(),
        )))
        .await;
    harness.send(page_message(PluginsMsg::SaveSettings)).await;
    let dialog = harness.app.settings.as_ref().expect("open");
    assert!(
        dialog.note.as_ref().is_some_and(|(_, error)| *error),
        "refused"
    );
    assert!(!dialog.plugins.busy);
    assert_eq!(
        dialog
            .plugins
            .drafts
            .get("no_such_setting")
            .map(String::as_str),
        Some("typed")
    );
}

/// RC-080-53: Install takes the package the preview read - a file swapped after the preview, under
/// the same key, is refused and named as an error, and nothing is installed.
#[tokio::test]
async fn a_package_swapped_after_the_preview_is_not_installed() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = shown(&root).await;
    let path = package(&root, true);
    harness
        .send(page_message(PluginsMsg::Path(path.clone())))
        .await;
    harness.send(page_message(PluginsMsg::Preview)).await;
    assert!(page(&harness).preview.is_some());
    let swapped = viewer_package(ID, "1.0.1", "author-v1", &signing_key(7), true);
    std::fs::write(&path, swapped).expect("swap");
    harness.send(page_message(PluginsMsg::Install)).await;
    assert!(
        runs(&root).is_none(),
        "the swapped package is not installed"
    );
    let dialog = harness.app.settings.as_ref().expect("open");
    assert!(!dialog.plugins.busy);
    assert!(dialog.note.as_ref().is_some_and(|(_, error)| *error));
}

const SOURCE: &str = "019d0000-0000-7000-8000-0000000000b1";

/// A secret source that reaches `port` of this computer.
fn source(port: u16) -> Vec<u8> {
    let grant = format!("\n[capabilities]\nnet_http = {{ loopback = {port} }}\n");
    secrets_package_with(
        SOURCE,
        "author-v1",
        &signing_key(7),
        &current_secrets_component(),
        &grant,
    )
}

/// RC-130-16: every right under a neutral line, "more than before" only for the new ones.
#[tokio::test]
async fn only_what_is_new_against_the_installed_version_is_more_than_before() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = shown(&root).await;
    let path = root.path().join("source.rcplug");
    harness
        .send(page_message(PluginsMsg::Path(path.display().to_string())))
        .await;

    // The first installation, then the installed version once more: the rights, nothing new.
    for first in [true, false] {
        std::fs::write(&path, source(8087)).expect("write");
        harness.send(page_message(PluginsMsg::Preview)).await;
        let preview = page(&harness).preview.clone().expect("the preview");
        assert_eq!(preview.installed_versions.is_empty(), first);
        assert_eq!(
            rights(&preview).as_deref(),
            Some("Asks for: net_http localhost:8087")
        );
        assert_eq!(added(&preview), None, "first: {first}");
        if first {
            harness.send(page_message(PluginsMsg::Install)).await;
            assert!(page(&harness).preview.is_none(), "installed");
        }
    }

    // A moved target is a new right, and the only one named as new.
    std::fs::write(&path, source(8088)).expect("write");
    harness.send(page_message(PluginsMsg::Preview)).await;
    let mut preview = page(&harness).preview.clone().expect("the preview");
    assert_eq!(
        rights(&preview).as_deref(),
        Some("Asks for: net_http localhost:8088")
    );
    assert_eq!(
        added(&preview).as_deref(),
        Some("Asks for more than before: net_http localhost:8088")
    );

    // A package that asks for nothing has no line for it.
    preview.preview.permissions.capabilities.clear();
    preview.added_permissions.clear();
    assert_eq!((rights(&preview), added(&preview)), (None, None));
}

/// RC-130-15: a second plugin whose author names the confirmed key otherwise is shown with the id
/// the key is trusted under, and Install does nothing.
#[tokio::test]
async fn a_key_trusted_under_another_id_is_named_and_not_installed() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = shown(&root).await;
    harness
        .send(page_message(PluginsMsg::Path(package(&root, true))))
        .await;
    harness.send(page_message(PluginsMsg::Preview)).await;
    harness.send(page_message(PluginsMsg::Install)).await;

    let bytes = viewer_package(SOURCE, "1.0.0", "second-v1", &signing_key(7), true);
    std::fs::write(root.path().join("csv.rcplug"), bytes).expect("write");
    harness.send(page_message(PluginsMsg::Preview)).await;
    let preview = page(&harness).preview.clone().expect("the preview");
    assert_eq!(preview.preview.key, KeyStatus::OtherId);
    assert!(!preview.installable);
    let line = key(&preview.preview);
    assert!(
        line.contains("author-v1") && line.contains("second-v1"),
        "{line}"
    );
    harness.send(page_message(PluginsMsg::Install)).await;
    assert!(page(&harness).plugin(SOURCE).is_none());
}

/// A file system plugin whose tree has `features`.
fn tree(features: &str) -> Vec<u8> {
    let key = signing_key(7);
    let manifest = format!(
        r#"manifest_version = 1
plugin_type = "filesystem"
api_version = "0.10.0"
id = "{SOURCE}"
name = "Test tree"
version = "1.0.0"
key_id = "author-v1"
public_key = "{public_key}"

[filesystem]
scheme = "testfs"
features = [{features}]

[metadata]
description = "A file system for tests."
author = "rCommander tests"
"#,
        public_key = public_key_base64(&key),
    );
    let component = current_filesystem_component();
    package_plugin(manifest.as_bytes(), &component, &[], Some(&key)).expect("a package")
}

/// RC-130-16: an update that may delete is highlighted in the words of the tree's own line, the same
/// features are not; a plugin of another kind is named as one.
#[tokio::test]
async fn an_update_that_may_do_more_in_its_tree_says_what() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = shown(&root).await;
    let path = root.path().join("tree.rcplug");
    harness
        .send(page_message(PluginsMsg::Path(path.display().to_string())))
        .await;
    std::fs::write(&path, tree(r#""write""#)).expect("write");
    harness.send(page_message(PluginsMsg::Preview)).await;
    let preview = page(&harness).preview.clone().expect("the preview");
    assert_eq!(added(&preview), None, "the first installation");
    harness.send(page_message(PluginsMsg::Install)).await;
    assert!(page(&harness).preview.is_none(), "installed");

    let steps = [
        (tree(r#""write""#), None),
        (
            tree(r#""write", "delete""#),
            Some("Asks for more than before: It can delete files and folders"),
        ),
        (
            source(8087),
            Some(
                "Asks for more than before: It is now a plugin of another kind: secrets; \
                 net_http localhost:8087",
            ),
        ),
    ];
    for (bytes, expected) in steps {
        std::fs::write(&path, bytes).expect("write");
        harness.send(page_message(PluginsMsg::Preview)).await;
        let preview = page(&harness).preview.clone().expect("the preview");
        assert_eq!(added(&preview).as_deref(), expected);
    }
}

/// RC-130-16: files the installed version did not claim are named in one sentence, by extension,
/// name and leading bytes; a file name cannot pass for a right.
#[tokio::test]
async fn newly_claimed_files_are_more_than_before() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = shown(&root).await;
    let path = package(&root, true);
    harness.send(page_message(PluginsMsg::Path(path))).await;
    harness.send(page_message(PluginsMsg::Preview)).await;
    let mut preview = page(&harness).preview.clone().expect("the preview");
    assert_eq!(files(&preview.preview.permissions), "csv, tsv");
    let installed = preview.preview.permissions.clone();
    let newer = &mut preview.preview.permissions;
    newer.extensions.push("psv".to_owned());
    newer.names.push("tree_delete".to_owned());
    newer.magic_patterns.push("4 ab02".to_owned());
    preview.added_permissions = installed.added_by(newer);
    assert_eq!(
        files(&preview.preview.permissions),
        "csv, tsv, psv, tree_delete, files with the bytes ab02 at position 4"
    );
    assert_eq!(
        added(&preview).as_deref(),
        Some(
            "Asks for more than before: It is also given these files: .psv, tree_delete, files \
             with the bytes ab02 at position 4"
        )
    );
}
