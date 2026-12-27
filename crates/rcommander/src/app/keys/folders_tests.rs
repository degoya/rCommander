//! The box "Also folders" of Num+ and Num- through `apply`, and as a stop of the focus ring
//! (RC-130-92, #60).

use std::{collections::BTreeMap, fs, path::Path};

use iced::{Size, advanced::Layout, keyboard::key::Named};
use rc_db::Db;
use rc_engine::{
    PanelId,
    settings::{SELECT_FOLDERS_KEY, stored_bool},
};
use tempfile::TempDir;

use super::FoldersMsg;
use crate::{
    app::{
        Message,
        field_walk::probe::{Screen, kinds, press_at, press_every_stop, walk_round},
        harness::{Harness, laid_out},
    },
    theme::{self, focus::Kind, mnemonic::Label},
};

/// A panel on the names of #60, and the database the engine and the window share.
async fn years() -> (TempDir, Harness, Db) {
    let root = tempfile::tempdir().expect("temp dir");
    for folder in ["2021", "Reports 2021", "2021 Archive", "Photos 2020"] {
        fs::create_dir(root.path().join(folder)).expect("mkdir");
    }
    fs::write(root.path().join("tax 2021.pdf"), b"x").expect("write");
    let (harness, db) = on(root.path()).await;
    (root, harness, db)
}

async fn on(root: &Path) -> (Harness, Db) {
    let db = Db::open_in_memory().await.expect("db");
    let mut harness = Harness::on_db(root, db.clone()).await;
    harness.app.db = Some(db.clone());
    (harness, db)
}

/// `keys` opens the prompt, and the box gets what its task reads; the harness runs no tasks.
async fn open(harness: &mut Harness, db: &Db, keys: &str) {
    harness.press(keys).await;
    let stored = stored_bool(db, SELECT_FOLDERS_KEY).await;
    harness
        .send(Message::PromptFolders(FoldersMsg::Stored(stored)))
        .await;
}

async fn set(harness: &mut Harness, on: bool) {
    harness
        .send(Message::PromptFolders(FoldersMsg::Set(on)))
        .await;
}

async fn submit(harness: &mut Harness, mask: &str) {
    harness.send(Message::PromptInput(mask.to_owned())).await;
    harness.send(Message::PromptSubmit).await;
}

/// Whether the open prompt's box is ticked.
fn ticked(harness: &Harness) -> bool {
    let prompt = harness.app.prompt.as_ref().expect("a prompt");
    prompt.folders.on()
}

fn selected(harness: &Harness) -> Vec<String> {
    let selection = &harness.app.pane(PanelId::Left).state.selection;
    selection.iter().cloned().collect()
}

/// Ticked, the box takes the folders at once and stays ticked for the next prompt; the tick taken
/// away is remembered the same way.
#[tokio::test]
async fn the_box_selects_folders_and_is_remembered() {
    let (_root, mut harness, db) = years().await;
    open(&mut harness, &db, "NumAdd").await;
    assert!(!ticked(&harness), "off as delivered");
    set(&mut harness, true).await;
    submit(&mut harness, "*2021*.*").await;
    assert_eq!(
        selected(&harness),
        ["2021", "2021 Archive", "Reports 2021", "tax 2021.pdf"]
    );
    assert!(stored_bool(&db, SELECT_FOLDERS_KEY).await);

    open(&mut harness, &db, "NumSubtract").await;
    assert!(ticked(&harness), "Num- shows the same setting");
    submit(&mut harness, "2021*.*").await;
    assert_eq!(selected(&harness), ["Reports 2021", "tax 2021.pdf"]);

    open(&mut harness, &db, "NumSubtract").await;
    set(&mut harness, false).await;
    submit(&mut harness, "*.*").await;
    assert_eq!(selected(&harness), ["Reports 2021"], "files only again");
    assert!(!stored_bool(&db, SELECT_FOLDERS_KEY).await);
}

/// Escape and an empty mask change nothing, the setting included.
#[tokio::test]
async fn a_prompt_left_without_a_selection_stores_nothing() {
    let (_root, mut harness, db) = years().await;
    open(&mut harness, &db, "NumAdd").await;
    set(&mut harness, true).await;
    harness.press("Escape").await;
    assert!(harness.app.prompt.is_none());
    assert!(!stored_bool(&db, SELECT_FOLDERS_KEY).await, "Escape");

    open(&mut harness, &db, "NumAdd").await;
    assert!(!ticked(&harness), "the choice went with the prompt");
    set(&mut harness, true).await;
    submit(&mut harness, " ").await;
    assert!(harness.app.prompt.is_none());
    assert!(!stored_bool(&db, SELECT_FOLDERS_KEY).await, "no mask");
}

/// A box nobody touched follows a change made elsewhere and writes nothing back; a choice made in
/// the prompt stays.
#[tokio::test]
async fn an_untouched_box_follows_the_setting() {
    let (_root, mut harness, db) = years().await;
    open(&mut harness, &db, "NumAdd").await;
    db.set(SELECT_FOLDERS_KEY, &true).await.expect("stored");
    submit(&mut harness, "*2020*").await;
    assert_eq!(selected(&harness), ["Photos 2020"]);
    assert!(
        stored_bool(&db, SELECT_FOLDERS_KEY).await,
        "not written back"
    );

    open(&mut harness, &db, "NumAdd").await;
    let stored = |on| Message::PromptFolders(FoldersMsg::Stored(on));
    harness.send(stored(false)).await;
    assert!(!ticked(&harness), "changed elsewhere");
    set(&mut harness, true).await;
    harness.send(stored(false)).await;
    assert!(ticked(&harness), "the person's choice stays");
}

/// Until the setting is read the box is greyed out and no stop, and takes no tick.
#[tokio::test]
async fn the_box_waits_for_the_setting() {
    let (_root, mut harness, _db) = years().await;
    harness.press("NumAdd").await;
    set(&mut harness, true).await;
    assert!(!ticked(&harness));
    let mut screen =
        Screen::new(harness.app.status_line(PanelId::Left, theme::tokens(false))).await;
    assert_eq!(kinds(&screen.stops()), [None], "the field alone");
}

/// The field and the box are the ring of the prompt: Tab walks them, Space and Alt with the letter
/// tick the box, Enter on it is the prompt's.
#[tokio::test]
async fn the_mask_prompt_walks_its_field_and_its_box() {
    let (_root, mut harness, db) = years().await;
    for keys in ["NumAdd", "NumSubtract"] {
        open(&mut harness, &db, keys).await;
        let mut screen =
            Screen::new(harness.app.status_line(PanelId::Left, theme::tokens(false))).await;
        let stops = walk_round(&mut screen, keys);
        assert_eq!(kinds(&stops), [None, Some(Kind::Toggle)], "{stops:?}");
        press_every_stop(&mut screen, &stops, keys);
        let ticks = |messages: &[Message]| {
            matches!(messages, [Message::PromptFolders(FoldersMsg::Set(true))])
        };
        let space = press_at(&mut screen, 1, Named::Space);
        assert!(ticks(&space), "{space:?}");
        let (enter, taken) = screen.press(Named::Enter);
        assert!(enter.is_empty() && !taken, "Enter selects: {enter:?}");
        let letter = stops[1].letter.expect("an access key");
        screen.tab(false);
        assert_eq!(screen.at(), Some(0), "in the field");
        let (messages, taken) = screen.type_letter(letter, true);
        assert!(taken && ticks(&messages), "Alt+{letter}: {messages:?}");
        drop(screen);
        harness.press("Escape").await;
    }
}

/// In a narrow panel the box keeps its width below the field, and the kept masks take the rest.
#[tokio::test]
async fn the_box_stays_inside_a_narrow_panel() {
    let (_root, mut harness, db) = years().await;
    open(&mut harness, &db, "NumAdd").await;
    submit(&mut harness, &format!("{}*", "long".repeat(30))).await;
    open(&mut harness, &db, "NumAdd").await;
    let size = Size::new(300.0, 100.0);
    let line = harness.app.status_line(PanelId::Left, theme::tokens(false));
    let node = laid_out(line, size).await;
    let below = Layout::new(&node)
        .children()
        .nth(1)
        .and_then(|card| card.children().next())
        .and_then(|lines| lines.children().nth(1))
        .expect("the line below the field");
    let parts: Vec<_> = below.children().map(|part| part.bounds()).collect();
    let [check, masks] = parts[..] else {
        panic!("the box and the masks: {parts:?}");
    };
    assert!(check.width > 40.0, "{check:?}");
    assert!(check.x + check.width <= masks.x, "{check:?}, {masks:?}");
    assert!(masks.x + masks.width <= size.width, "{masks:?}");
}

/// Tab and Shift+Tab walk the mask prompt's ring; the other prompts have one field and no ring.
#[tokio::test]
async fn tab_walks_the_mask_prompt() {
    let (_root, mut harness, _db) = years().await;
    harness.press("NumAdd").await;
    harness.press("Tab").await;
    harness.press("Shift+Tab").await;
    assert_eq!(harness.fields_walked, [false, true]);
    assert_eq!(harness.app.active, PanelId::Left, "not the other panel");
    harness.press("Escape").await;
    harness.send(Message::EditPath(PanelId::Left)).await;
    harness.press("Tab").await;
    assert_eq!(harness.fields_walked.len(), 2);
}

/// The prompt lies in the main window, whose menus open on Alt with a letter too: in no language
/// does the box share a menu's letter, and the field has none.
#[test]
fn the_letter_of_the_box_is_no_menus() {
    for (lang, catalogue) in [
        ("en", include_str!("../../../locales/en.json")),
        ("de", include_str!("../../../locales/de.json")),
        ("fr", include_str!("../../../locales/fr.json")),
        ("es", include_str!("../../../locales/es.json")),
    ] {
        let texts: BTreeMap<String, String> =
            serde_json::from_str(catalogue).expect("the catalogue");
        let letter = |key: &str| Label::parse(&texts[key]).letter;
        let own = letter("prompt.folders");
        assert!(own.is_some(), "{lang}");
        for key in ["prompt.select", "prompt.deselect"] {
            assert_eq!(letter(key), None, "{lang}, {key}");
        }
        for key in texts.keys().filter(|key| key.starts_with("menubar.title.")) {
            assert_ne!(letter(key), own, "{lang}, {key}");
        }
    }
}
