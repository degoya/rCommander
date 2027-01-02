//! The questions of the Themes tab over the app's `update()` (RC-130-55): a delete and an export
//! over a file ask first, Cancel does nothing, the answer is for what was asked whatever the tab
//! shows by then. The harness runs no `Effect::Task`, so what an answer sends is read from
//! [`answered`], and a file's answer comes from `file::write` as the task hands it over.

use std::{collections::BTreeMap, fs};

use iced::keyboard::key::Named;
use rc_db::Db;
use rc_engine::{
    Command,
    settings::{THEME_DARK_KEY, themes::ThemeDraft},
};
use serde_json::json;
use tempfile::TempDir;

use super::{Question, Reply, answered, used};
use crate::{
    app::{
        Message,
        field_walk::{
            probe::{Screen, press_at, walk_round},
            ring_settings_tests::{settings_open, settings_window},
        },
        harness::Harness,
        settings::{
            Page, SettingsMessage, Tab,
            find::FindMsg,
            themes_page::{
                ThemesMsg, ThemesPage, actions,
                file::{self, Export, Exported},
                menu::{Entry, MenuMsg},
                read,
            },
        },
    },
    i18n::t,
    theme::focus::Kind,
};

fn themes(message: ThemesMsg) -> Message {
    Message::Settings(SettingsMessage::Themes(message))
}

fn page(harness: &Harness) -> &ThemesPage {
    &harness.app.settings.as_ref().expect("the dialog").themes
}

fn page_mut(harness: &mut Harness) -> &mut ThemesPage {
    &mut harness.app.settings.as_mut().expect("the dialog").themes
}

fn db(harness: &Harness) -> Db {
    harness.app.db.clone().expect("the database")
}

async fn reread(harness: &mut Harness) {
    let read = read(db(harness)).await;
    harness.send(themes(ThemesMsg::Read(Box::new(read)))).await;
}

/// Saves an own dark theme `name`, or renames the one of `id`.
async fn save(harness: &Harness, id: Option<&str>, name: &str) -> String {
    let theme = ThemeDraft {
        id: id.map(str::to_owned),
        name: name.to_owned(),
        dark: true,
        accent: "system".to_owned(),
        tokens: BTreeMap::new(),
    };
    let saved = actions::run(harness.app.engine().clone(), Command::SaveTheme { theme }).await;
    saved.expect("saved").saved.expect("its id")
}

/// The Themes tab open with the own themes Night, marked, and Day; their ids.
async fn open() -> (TempDir, Harness, [String; 2]) {
    let (root, mut harness) = settings_open().await;
    let night = save(&harness, None, "Night").await;
    let day = save(&harness, None, "Day").await;
    reread(&mut harness).await;
    show(&mut harness).await;
    choose(&mut harness, &night).await;
    (root, harness, [night, day])
}

async fn show(harness: &mut Harness) {
    for message in [
        SettingsMessage::Page(Page::Appearance),
        SettingsMessage::Tab(Tab::Themes),
    ] {
        harness.send(Message::Settings(message)).await;
    }
}

async fn choose(harness: &mut Harness, id: &str) {
    harness.send(themes(ThemesMsg::Choose(id.to_owned()))).await;
}

fn asks(id: &str, name: &str) -> Option<Question> {
    Some(Question::Delete {
        id: id.to_owned(),
        name: name.to_owned(),
    })
}

/// The own themes in the database, by name.
async fn stored(harness: &Harness) -> Vec<String> {
    let rows = db(harness).themes().await.expect("the themes");
    let mut names: Vec<String> = rows.into_iter().map(|theme| theme.name).collect();
    names.sort();
    names
}

#[tokio::test]
async fn a_delete_asks_first_and_cancel_and_escape_delete_nothing() {
    let (_root, mut harness, [night, _]) = open().await;
    harness.send(themes(ThemesMsg::Delete)).await;
    assert_eq!(page(&harness).question, asks(&night, "Night"));
    assert!(!page(&harness).busy, "nothing runs before the answer");
    harness
        .send(themes(ThemesMsg::Question(Reply::Cancel)))
        .await;
    assert_eq!(page(&harness).question, None);
    assert!(!page(&harness).busy);

    harness.send(themes(ThemesMsg::Delete)).await;
    harness.press("Escape").await;
    assert_eq!(page(&harness).question, None);
    assert!(!page(&harness).busy);
    assert!(
        harness.app.settings.is_some(),
        "Escape took the question only"
    );
    assert_eq!(stored(&harness).await, ["Day", "Night"]);

    // Enter answers, and is not the dialog's OK.
    harness.send(themes(ThemesMsg::Delete)).await;
    harness.press("Enter").await;
    assert_eq!(page(&harness).question, None);
    assert!(page(&harness).busy, "the delete runs");
    assert!(harness.app.settings.is_some());
}

/// The menu's Delete asks as the button does.
#[tokio::test]
async fn the_row_s_menu_asks_too() {
    let (_root, mut harness, [_, day]) = open().await;
    let menu = |message| themes(ThemesMsg::Menu(message));
    harness.send(menu(MenuMsg::Open(day.clone()))).await;
    let offered = &page(&harness).menu.as_ref().expect("the menu").items;
    assert!(offered.iter().any(|item| item.entry == Entry::Delete));
    let delete = MenuMsg::Pick(day.clone(), Entry::Delete);
    for message in [MenuMsg::Close, delete] {
        harness.send(menu(message)).await;
    }
    assert_eq!(page(&harness).question, asks(&day, "Day"));
    assert!(!page(&harness).busy);
}

/// The answer is the theme asked about, once and with no command running.
#[tokio::test]
async fn the_answer_is_for_the_theme_asked_about() {
    let (_root, mut harness, [night, day]) = open().await;
    harness.send(themes(ThemesMsg::Delete)).await;
    let page = page_mut(&mut harness);
    // Whatever is marked by then.
    page.selected = Some(day);
    page.busy = true;
    assert_eq!(answered(page, Reply::Confirm), None);
    assert_eq!(page.question, asks(&night, "Night"), "it waits");
    page.busy = false;
    assert_eq!(answered(page, Reply::Confirm), asks(&night, "Night"));
    assert!(page.busy);
    page.busy = false;
    assert_eq!(answered(page, Reply::Confirm), None, "answered once");
    assert!(!page.busy);
}

/// A new listing keeps the question about a theme as it was, and closes it when the theme is
/// gone, has another name or draws a mode now.
#[tokio::test]
async fn a_changed_listing_closes_the_question() {
    let (_root, mut harness, [night, day]) = open().await;
    harness.send(themes(ThemesMsg::Delete)).await;
    save(&harness, None, "Dusk").await;
    reread(&mut harness).await;
    assert_eq!(page(&harness).question, asks(&night, "Night"));

    save(&harness, Some(&night), "Midnight").await;
    reread(&mut harness).await;
    assert_eq!(page(&harness).question, None, "renamed");

    harness.send(themes(ThemesMsg::Delete)).await;
    assert_eq!(page(&harness).question, asks(&night, "Midnight"));
    let gone = Command::DeleteTheme { id: night };
    actions::run(harness.app.engine().clone(), gone)
        .await
        .expect("deleted elsewhere");
    reread(&mut harness).await;
    assert_eq!(page(&harness).question, None, "gone");
    harness
        .send(themes(ThemesMsg::Question(Reply::Confirm)))
        .await;
    assert!(!page(&harness).busy, "nothing left to answer");

    choose(&mut harness, &day).await;
    harness.send(themes(ThemesMsg::Delete)).await;
    db(&harness)
        .set(THEME_DARK_KEY, &json!(day))
        .await
        .expect("chosen");
    reread(&mut harness).await;
    assert_eq!(page(&harness).question, None, "a mode draws with it");
    harness.send(themes(ThemesMsg::Delete)).await;
    assert_eq!(page(&harness).question, None);
    assert_eq!(stored(&harness).await, ["Day", "Dusk"]);
}

/// Another theme, tab or page closes the question; the search's hits in its place take the keys.
#[tokio::test]
async fn a_question_out_of_sight_takes_no_key() {
    let (_root, mut harness, [night, day]) = open().await;
    let away = [
        themes(ThemesMsg::Choose(day)),
        Message::Settings(SettingsMessage::Tab(Tab::Fonts)),
        Message::Settings(SettingsMessage::Page(Page::Keyboard)),
    ];
    for message in away {
        show(&mut harness).await;
        choose(&mut harness, &night).await;
        harness.send(themes(ThemesMsg::Delete)).await;
        assert!(page(&harness).question.is_some());
        let shown = format!("{message:?}");
        harness.send(message).await;
        assert_eq!(page(&harness).question, None, "{shown}");
    }
    show(&mut harness).await;
    choose(&mut harness, &night).await;
    harness.send(themes(ThemesMsg::Delete)).await;
    harness
        .send(Message::Settings(SettingsMessage::Find(FindMsg::Text(
            "font".to_owned(),
        ))))
        .await;
    harness.press("Escape").await;
    assert!(page(&harness).question.is_some(), "Escape ended the search");
    harness.press("Escape").await;
    assert_eq!(page(&harness).question, None);
}

/// What came of the first attempt to export `export`, handed to the tab as the task does.
async fn attempt(harness: &mut Harness, export: &Export) {
    let done = file::write(export.clone(), false).await;
    harness.send(themes(ThemesMsg::Exported(done))).await;
}

/// A new file is written without a question; one that is there asks, stays on Cancel, and the
/// answer is for that file and those bytes, whatever the field and the marked theme are by then.
#[tokio::test]
async fn an_export_asks_only_over_a_file_that_is_there() {
    let (root, mut harness, [_, day]) = open().await;
    let export = Export {
        path: root.path().join("night.rctheme"),
        bytes: b"night".to_vec(),
    };
    attempt(&mut harness, &export).await;
    assert_eq!(page(&harness).question, None, "a new file");
    let path = export.path.to_string_lossy().into_owned();
    let note = (t!("settings.themes.exported", path = path), false);
    assert_eq!(page(&harness).note, Some(note));

    fs::write(&export.path, "old").expect("old");
    let asked = Some(Question::Overwrite(export.clone()));
    attempt(&mut harness, &export).await;
    assert_eq!(page(&harness).question, asked);
    assert!(!page(&harness).busy);
    harness
        .send(themes(ThemesMsg::Question(Reply::Cancel)))
        .await;
    assert_eq!(page(&harness).question, None);
    assert!(!page(&harness).busy, "nothing is written");
    assert_eq!(fs::read(&export.path).expect("read"), b"old");

    attempt(&mut harness, &export).await;
    reread(&mut harness).await;
    assert_eq!(page(&harness).question, asked, "a listing keeps it");
    let page = page_mut(&mut harness);
    page.selected = Some(day);
    page.file = "elsewhere".to_owned();
    assert_eq!(answered(page, Reply::Confirm), asked);
    assert!(page.busy);
    page.busy = false;

    // Another path typed is another export.
    attempt(&mut harness, &export).await;
    harness
        .send(themes(ThemesMsg::File("/other.rctheme".to_owned())))
        .await;
    assert_eq!(self::page(&harness).question, None);
    let failed = Exported::Failed("theme_file_unwritable");
    harness.send(themes(ThemesMsg::Exported(failed))).await;
    assert_eq!(self::page(&harness).question, None);
}

/// Where the theme is used stands in the question: the modes of the draft and the connections.
#[tokio::test]
async fn the_question_names_where_the_theme_is_used() {
    let (_root, mut harness, [night, day]) = open().await;
    page_mut(&mut harness).assigned.themes = BTreeMap::from([
        (1, [None, Some(night.clone())]),
        (2, [Some("fluent-light".to_owned()), Some(night.clone())]),
        (3, [Some("fluent-light".to_owned()), None]),
    ]);
    harness
        .send(Message::Settings(SettingsMessage::Edit(
            THEME_DARK_KEY,
            night.clone(),
        )))
        .await;
    let dialog = harness.app.settings.as_ref().expect("the dialog");
    let draft = dialog.draft.as_ref().expect("the draft");
    let state = dialog.themes.state.as_ref().expect("the themes");
    let text = used(&dialog.themes, &night, draft, state).expect("used");
    assert!(text.contains(t!("settings.themes.used_dark")), "{text}");
    let connections = t!("settings.themes.delete_connections", count = 2);
    assert!(text.contains(&connections), "{text}");
    assert_eq!(used(&dialog.themes, &day, draft, state), None);
}

/// Each question's two buttons are stops of the ring, once each.
#[tokio::test]
async fn the_questions_are_in_the_focus_ring() {
    let (root, mut harness, _) = open().await;
    let export = Export {
        path: root.path().join("night.rctheme"),
        bytes: Vec::new(),
    };
    for (message, name, answer) in [
        (ThemesMsg::Delete, "before a delete", "Delete"),
        (
            ThemesMsg::Exported(Exported::Exists(export)),
            "over a file",
            "Overwrite",
        ),
    ] {
        harness.send(themes(message)).await;
        crate::app::field_walk::settle_probe::waits(
            crate::app::field_walk::ring_settings_tests::settings_window(&harness),
            answer,
        )
        .await;
        let mut screen = Screen::new(settings_window(&harness)).await;
        let stops = walk_round(&mut screen, name);
        assert_eq!(screen.loose_buttons(), 0, "{name}");
        let mut replies = Vec::new();
        for (at, stop) in stops.iter().enumerate() {
            if stop.kind != Some(Kind::Button) {
                continue;
            }
            for message in press_at(&mut screen, at, Named::Enter) {
                if let Message::Settings(SettingsMessage::Themes(ThemesMsg::Question(reply))) =
                    message
                {
                    replies.push(reply);
                }
            }
        }
        assert_eq!(replies, [Reply::Confirm, Reply::Cancel], "{name}");
    }
}
