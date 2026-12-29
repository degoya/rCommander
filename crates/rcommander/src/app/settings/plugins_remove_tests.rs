//! "Remove version..." through `apply` (RC-130-55), against an engine over a database and a plugin
//! folder: it asks first and says what follows, Cancel and Escape leave everything, the answer
//! removes the version asked about and no other, and a listing, a tab or a search in the
//! question's place never lets a key answer it.

use iced::keyboard::key::Named;
use rc_db::Db;
use rc_engine::{Command, PluginInfo};
use rc_plugin_host::{
    PluginState, installed,
    test_support::{signing_key, viewer_package},
};

use super::{After, RemoveMsg, removal};
use crate::{
    app::{
        Message,
        field_walk::{
            probe::{Screen, press_at, walk_round},
            ring_settings_tests::settings_window,
        },
        harness::{Harness, headless_engine},
        settings::{
            self, Page, SettingsMessage, Tab,
            find::FindMsg,
            plugins::{PluginsCall, PluginsMsg, PluginsPage, page_message},
        },
    },
    i18n::{error_text, t},
    theme::focus::Kind,
};

const ID: &str = "019d0000-0000-7000-8000-0000000000c5";

/// The settings open on the Plugins page with `ID` selected: 1.0.0 runs, 1.1.0 waits for the next
/// start.
async fn two_versions(root: &tempfile::TempDir) -> Harness {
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
    for version in ["1.0.0", "1.1.0"] {
        let path = root.path().join(format!("{version}.rcplug"));
        let bytes = viewer_package(ID, version, "author-v1", &signing_key(7), true);
        std::fs::write(&path, bytes).expect("write");
        for message in [
            PluginsMsg::Path(path.display().to_string()),
            PluginsMsg::Preview,
            PluginsMsg::Install,
        ] {
            harness.send(page_message(message)).await;
        }
    }
    harness
        .send(page_message(PluginsMsg::Select(ID.to_owned())))
        .await;
    assert_eq!(on_disk(root), ["1.0.0", "1.1.0"]);
    harness
}

/// The versions in the plugin folder, sorted.
fn on_disk(root: &tempfile::TempDir) -> Vec<String> {
    let mut versions: Vec<String> =
        installed::inventory(&root.path().join("data"), &PluginState::default())
            .expect("inventory")
            .into_iter()
            .map(|entry| entry.version)
            .collect();
    versions.sort();
    versions
}

fn page(harness: &Harness) -> &PluginsPage {
    &harness.app.settings.as_ref().expect("open").plugins
}

/// The version the open question names and what it says follows.
fn asked(harness: &Harness) -> Option<(&str, After)> {
    let removal = page(harness).removal.as_ref()?;
    assert_eq!(removal.id, ID);
    Some((removal.version.as_str(), removal.after))
}

async fn step(harness: &mut Harness, message: RemoveMsg) {
    harness
        .send(page_message(PluginsMsg::Remove(message)))
        .await;
}

/// Chooses `version` and presses "Remove version...".
async fn ask(harness: &mut Harness, version: &str) {
    harness
        .send(page_message(PluginsMsg::Version(version.to_owned())))
        .await;
    step(harness, RemoveMsg::Ask).await;
}

/// The page reads its list again, as after any change.
async fn relist(harness: &mut Harness) {
    let selected = Some(ID.to_owned());
    let listed = PluginsCall::List { selected }
        .run(harness.app.engine().clone())
        .await;
    harness.send(listed).await;
}

#[tokio::test]
async fn it_asks_first_and_cancel_and_escape_remove_nothing() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = two_versions(&root).await;
    step(&mut harness, RemoveMsg::Ask).await;
    assert_eq!(asked(&harness), None, "no version chosen");
    // An answer without a question is none.
    step(&mut harness, RemoveMsg::Confirm).await;

    ask(&mut harness, "1.1.0").await;
    assert_eq!(asked(&harness), Some(("1.1.0", After::Waiting)));
    assert!(!page(&harness).busy, "nothing runs before the answer");
    step(&mut harness, RemoveMsg::Cancel).await;
    assert_eq!(asked(&harness), None);
    assert_eq!(page(&harness).version.as_deref(), Some("1.1.0"));

    step(&mut harness, RemoveMsg::Ask).await;
    harness.press("Escape").await;
    assert_eq!(asked(&harness), None);
    assert!(
        harness.app.settings.is_some(),
        "Escape took the question only"
    );
    assert_eq!(on_disk(&root), ["1.0.0", "1.1.0"]);
}

#[tokio::test]
async fn the_answer_removes_the_version_asked_about_and_no_other() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = two_versions(&root).await;
    ask(&mut harness, "1.0.0").await;
    assert_eq!(asked(&harness), Some(("1.0.0", After::Replaced)));
    harness.press("Enter").await;
    assert_eq!(on_disk(&root), ["1.1.0"]);
    let dialog = harness.app.settings.as_ref().expect("open");
    assert!(!dialog.plugins.busy && dialog.plugins.version.is_none());
    assert_eq!(
        dialog.note.clone(),
        Some((t!("settings.plugins.removed").to_owned(), false))
    );

    // The last one: the plugin goes with it, and the question says so.
    ask(&mut harness, "1.1.0").await;
    assert_eq!(asked(&harness), Some(("1.1.0", After::Gone)));
    step(&mut harness, RemoveMsg::Confirm).await;
    assert!(on_disk(&root).is_empty());
    assert_eq!(page(&harness).plugins.as_deref(), Some(&[][..]));
}

/// The version went elsewhere while the question was open: a new listing closes the question, and
/// an answer before it removes nothing else.
#[tokio::test]
async fn a_version_gone_under_the_question_takes_no_other_with_it() {
    for listed in [true, false] {
        let root = tempfile::tempdir().expect("temp dir");
        let mut harness = two_versions(&root).await;
        ask(&mut harness, "1.1.0").await;
        // The same listing again keeps the question.
        relist(&mut harness).await;
        assert_eq!(asked(&harness), Some(("1.1.0", After::Waiting)));
        harness
            .app
            .engine()
            .dispatch(Command::RemovePlugin {
                id: ID.to_owned(),
                version: "1.1.0".to_owned(),
            })
            .await
            .expect("removed elsewhere");
        if listed {
            relist(&mut harness).await;
            assert_eq!(asked(&harness), None);
            assert_eq!(page(&harness).version, None);
        }
        step(&mut harness, RemoveMsg::Confirm).await;
        assert_eq!(on_disk(&root), ["1.0.0"], "listed: {listed}");
        if !listed {
            let dialog = harness.app.settings.as_ref().expect("open");
            assert_eq!(
                dialog.note.clone(),
                Some((error_text("plugin_not_found"), true))
            );
        }
    }
}

/// Another version, tab or page closes the question; the search's hits in its place take the keys.
#[tokio::test]
async fn a_question_out_of_sight_takes_no_key() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = two_versions(&root).await;
    let away = [
        page_message(PluginsMsg::Version("1.0.0".to_owned())),
        Message::Settings(SettingsMessage::Tab(Tab::PluginSettings)),
        Message::Settings(SettingsMessage::Page(Page::Keyboard)),
    ];
    for message in away {
        harness
            .send(Message::Settings(SettingsMessage::Page(Page::Plugins)))
            .await;
        harness
            .send(Message::Settings(SettingsMessage::Tab(Tab::Installed)))
            .await;
        ask(&mut harness, "1.1.0").await;
        assert!(asked(&harness).is_some());
        let shown = format!("{message:?}");
        harness.send(message).await;
        assert_eq!(asked(&harness), None, "{shown}");
    }

    harness
        .send(Message::Settings(SettingsMessage::Page(Page::Plugins)))
        .await;
    ask(&mut harness, "1.1.0").await;
    harness
        .send(Message::Settings(SettingsMessage::Find(FindMsg::Text(
            "font".to_owned(),
        ))))
        .await;
    harness.press("Escape").await;
    assert!(asked(&harness).is_some(), "Escape ended the search");
    harness.press("Escape").await;
    assert_eq!(asked(&harness), None);
    assert_eq!(on_disk(&root), ["1.0.0", "1.1.0"]);
}

/// What follows, as the listing knows it; a version an open viewer holds is not asked about.
#[tokio::test]
async fn the_question_says_what_the_listing_knows() {
    let root = tempfile::tempdir().expect("temp dir");
    let harness = two_versions(&root).await;
    let plugin = page(&harness).plugin(ID).expect("listed").clone();
    let after =
        |plugin: &PluginInfo, version: &str| removal(plugin, version).map(|asked| asked.after);
    assert_eq!(after(&plugin, "1.0.0"), Some(After::Replaced));
    assert_eq!(after(&plugin, "2.0.0"), None, "not installed");

    let mut alone = plugin.clone();
    for version in &mut alone.versions {
        if version.version == "1.1.0" {
            version.state = "refused".to_owned();
        }
    }
    assert_eq!(after(&alone, "1.0.0"), Some(After::Stops));
    assert_eq!(after(&alone, "1.1.0"), Some(After::Idle));

    let mut held = plugin;
    for version in &mut held.versions {
        version.in_use = true;
    }
    assert_eq!(after(&held, "1.0.0"), None);
}

/// Remove and Cancel are buttons of the ring, once each; "Remove version..." and the buttons of
/// the page's other questions wait.
#[tokio::test]
async fn the_question_is_in_the_focus_ring() {
    let root = tempfile::tempdir().expect("temp dir");
    let mut harness = two_versions(&root).await;
    ask(&mut harness, "1.1.0").await;
    crate::app::field_walk::settle_probe::waits(
        crate::app::field_walk::ring_settings_tests::settings_window(&harness),
        "Remove",
    )
    .await;
    let mut screen = Screen::new(settings_window(&harness)).await;
    let stops = walk_round(&mut screen, "the question before a removal");
    assert_eq!(screen.loose_buttons(), 0);
    let mut answers = Vec::new();
    for (at, stop) in stops.iter().enumerate() {
        if stop.kind != Some(Kind::Button) {
            continue;
        }
        for message in press_at(&mut screen, at, Named::Enter) {
            match message {
                Message::Settings(SettingsMessage::Plugins(PluginsMsg::Remove(step))) => {
                    answers.push(step);
                }
                Message::Settings(SettingsMessage::Plugins(PluginsMsg::Revoke(step))) => {
                    panic!("{step:?} waits");
                }
                _ => {}
            }
        }
    }
    assert_eq!(answers, [RemoveMsg::Confirm, RemoveMsg::Cancel]);
}
