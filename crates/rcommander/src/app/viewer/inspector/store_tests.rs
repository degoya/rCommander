use rc_db::Db;
use rc_engine::{Command, InspectorSection};

use super::{Folds, InspectorMsg, KEY, Memory, Stored, load, save};
use crate::app::{
    Effect,
    harness::{self, Harness},
    viewer::{ViewerMessage, wrap},
};

fn folded(sections: &[InspectorSection]) -> Folds {
    let mut folds = Folds::default();
    for section in sections {
        folds.set(Some(*section), Some(true), &[]);
    }
    folds
}

fn tasks(effects: &[Effect]) -> usize {
    effects
        .iter()
        .filter(|effect| matches!(effect, Effect::Task(_)))
        .count()
}

async fn storing() -> (tempfile::TempDir, Harness, Db) {
    let root = harness::tree(&[("a.txt", "alpha\n")]);
    let db = Db::open_in_memory().await.expect("db");
    let mut harness = Harness::on_db(root.path(), db.clone()).await;
    harness.app.db = Some(db.clone());
    (root, harness, db)
}

fn read(harness: &mut Harness, folds: Option<Folds>) -> Vec<Effect> {
    harness.app.inspector_message(InspectorMsg::Read(folds))
}

fn fold(harness: &mut Harness, section: InspectorSection, folded: bool) -> Vec<Effect> {
    harness.app.fold_inspector(Some(section), Some(folded))
}

#[test]
fn no_fold_stores_nothing_to_remember() {
    assert!(Folds::default().stored().folded.is_empty());
}

#[test]
fn what_is_stored_reads_back_the_same() {
    let both = folded(&[InspectorSection::General, InspectorSection::Permissions]);
    assert_eq!(Folds::parse(&both.stored()), both);
    let one = folded(&[InspectorSection::Permissions]);
    assert_eq!(Folds::parse(&one.stored()), one);
}

#[test]
fn the_engine_names_its_sections_as_the_window_does() {
    for section in [InspectorSection::General, InspectorSection::Permissions] {
        let named = serde_json::to_value(section).expect("json");
        assert_eq!(
            named,
            super::name(section),
            "the stored name is the command's"
        );
    }
}

#[test]
fn a_stored_name_that_is_wrong_is_passed_over() {
    let stored = Stored {
        folded: vec!["bogus".to_owned(), "permissions".to_owned()],
    };
    assert_eq!(
        Folds::parse(&stored),
        folded(&[InspectorSection::Permissions])
    );
}

#[tokio::test]
async fn nothing_stored_is_no_fold() {
    let db = Db::open_in_memory().await.expect("db");
    assert_eq!(load(&db).await, Some(Folds::default()));
}

#[tokio::test]
async fn an_unparsable_value_loads_as_no_fold() {
    let db = Db::open_in_memory().await.expect("db");
    db.set(KEY, &"not folds").await.expect("set");
    assert_eq!(load(&db).await, Some(Folds::default()));
}

#[tokio::test]
async fn a_database_that_cannot_be_read_loads_as_none() {
    let db = Db::open_in_memory().await.expect("db");
    db.clone().close().await;
    assert_eq!(load(&db).await, None, "not taken for no folds");
}

#[tokio::test]
async fn the_folds_stored_are_the_folds_loaded() {
    let db = Db::open_in_memory().await.expect("db");
    let folds = folded(&[InspectorSection::General]);
    save(&db, folds).await.expect("saved");
    assert_eq!(load(&db).await, Some(folds));
}

#[tokio::test]
async fn the_stored_folds_are_the_folds_on_the_screen_until_one_is_made() {
    let (_root, mut harness, _db) = storing().await;
    let stored = folded(&[InspectorSection::Permissions]);
    assert!(tasks(&read(&mut harness, Some(stored))) == 0);
    assert_eq!(harness.app.viewers.dock.folds, stored);
    assert_eq!(harness.app.viewers.dock.store.memory, Memory::Read);
}

#[tokio::test]
async fn a_fold_is_written_once_the_stored_value_has_been_read() {
    let (_root, mut harness, db) = storing().await;
    read(&mut harness, Some(Folds::default()));
    let effects = fold(&mut harness, InspectorSection::General, true);
    assert_eq!(tasks(&effects), 1, "written");
    let on_screen = harness.app.viewers.dock.folds;
    save(&db, on_screen).await.expect("what the task writes");
    assert_eq!(load(&db).await, Some(folded(&[InspectorSection::General])));
    assert!(
        tasks(&fold(&mut harness, InspectorSection::General, true)) == 0,
        "no change, no write"
    );
}

#[tokio::test]
async fn a_fold_made_before_the_read_waits_for_it_and_wins() {
    let (_root, mut harness, _db) = storing().await;
    let effects = fold(&mut harness, InspectorSection::General, true);
    assert_eq!(
        tasks(&effects),
        0,
        "nothing is known of the stored value yet"
    );
    let stored = folded(&[InspectorSection::Permissions]);
    let effects = read(&mut harness, Some(stored));
    assert_eq!(tasks(&effects), 1, "written now");
    assert_eq!(
        harness.app.viewers.dock.folds,
        folded(&[InspectorSection::General]),
        "the fold on the screen is not taken back"
    );
}

#[tokio::test]
async fn writes_never_overlap_and_the_last_folds_are_written_next() {
    let (_root, mut harness, _db) = storing().await;
    read(&mut harness, Some(Folds::default()));
    assert_eq!(
        tasks(&fold(&mut harness, InspectorSection::General, true)),
        1
    );
    assert_eq!(
        tasks(&fold(&mut harness, InspectorSection::Permissions, true)),
        0,
        "a write is under way"
    );
    let effects = harness.app.inspector_message(InspectorMsg::Stored);
    assert_eq!(tasks(&effects), 1, "the folds made meanwhile follow");
    let effects = harness.app.inspector_message(InspectorMsg::Stored);
    assert_eq!(tasks(&effects), 0, "nothing more to write");
}

#[tokio::test]
async fn a_value_that_could_not_be_read_is_not_written_over() {
    let (_root, mut harness, _db) = storing().await;
    assert_eq!(tasks(&read(&mut harness, None)), 0);
    assert_eq!(harness.app.viewers.dock.store.memory, Memory::Failed);
    let effects = fold(&mut harness, InspectorSection::General, true);
    assert_eq!(tasks(&effects), 1, "a read again, not a write");
    assert!(!harness.app.viewers.dock.store.writing);
    assert_eq!(harness.app.viewers.dock.store.memory, Memory::Unread);
    // Failing again, it stays unwritten; the read that works then writes the fold.
    read(&mut harness, None);
    assert!(!harness.app.viewers.dock.store.writing);
    let effects = read(&mut harness, Some(Folds::default()));
    assert_eq!(tasks(&effects), 1, "the fold on the screen is stored");
}

#[tokio::test]
async fn the_heading_s_click_stores_its_fold_as_the_command_does() {
    let (_root, mut harness, _db) = storing().await;
    harness
        .send(wrap(ViewerMessage::Inspector(InspectorMsg::Read(Some(
            Folds::default(),
        )))))
        .await;
    harness
        .send(wrap(ViewerMessage::Inspector(InspectorMsg::Fold(
            InspectorSection::Permissions,
        ))))
        .await;
    assert!(
        harness
            .app
            .viewers
            .dock
            .folds
            .folded(InspectorSection::Permissions)
    );
    assert!(harness.app.viewers.dock.store.changed);
}

/// `view.toggle_preview_inspector` as the menu or an MCP client runs it: the session's switch.
#[tokio::test]
async fn the_command_shows_and_hides_the_inspector_for_the_session() {
    let (_root, mut harness, _db) = storing().await;
    assert!(!harness.app.viewers.dock.wanted.inspector, "off at first");
    for (shown, expected) in [
        (Some(true), true),
        (None, false),
        (None, true),
        (Some(false), false),
    ] {
        harness
            .app
            .engine()
            .dispatch(Command::TogglePreviewInspector { shown })
            .await
            .expect("dispatched");
        harness.settle().await;
        assert_eq!(harness.app.viewers.dock.wanted.inspector, expected);
    }
}
