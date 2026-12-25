use rc_db::Db;

use super::*;
use crate::{
    Command, SearchQuery,
    commands::exchange_fixture::{export, import, report, seeded},
    exchange::{ExportParts, RowStatus},
    search::{ContentQuery, MAX_SEARCH_BYTES},
    test_support,
};

async fn engine() -> (tempfile::TempDir, Engine, Db) {
    let (root, engine) = test_support::engine(&[]).await;
    let db = Db::open_in_memory().await.expect("db");
    assert!(engine.attach_db(db.clone()));
    (root, engine, db)
}

fn masks(name: &str, masks: &str) -> SavedSearch {
    SavedSearch {
        name: name.into(),
        query: SearchQuery {
            name: masks.into(),
            ..SearchQuery::default()
        },
        ..SavedSearch::default()
    }
}

fn save(search: SavedSearch, replace: bool) -> Command {
    Command::SaveSearch { search, replace }
}

fn delete(name: &str) -> Command {
    Command::DeleteSavedSearch { name: name.into() }
}

async fn saved(engine: &Engine, command: Command) -> Vec<SavedSearch> {
    match engine.dispatch(command).await.expect("the searches") {
        Outcome::SavedSearches { saved } => saved,
        other => panic!("the saved searches, got {other:?}"),
    }
}

async fn refused(engine: &Engine, command: Command) -> EngineError {
    engine.dispatch(command).await.expect_err("refused")
}

fn names(searches: &[SavedSearch]) -> Vec<&str> {
    searches.iter().map(|search| search.name.as_str()).collect()
}

#[tokio::test]
async fn a_saved_search_is_listed_after_a_restart() {
    let (root, engine, db) = engine().await;
    assert!(saved(&engine, Command::ListSavedSearches).await.is_empty());
    saved(&engine, save(masks(" sources ", "*.rs"), false)).await;
    let list = saved(&engine, save(masks("Notes", "*.md"), false)).await;
    assert_eq!(names(&list), ["Notes", "sources"], "trimmed, by name");

    let again = test_support::headless(root.path()).await;
    assert!(again.attach_db(db));
    assert_eq!(saved(&again, Command::ListSavedSearches).await, list);
    let one = again.saved_search("SOURCES").await.expect("found");
    assert_eq!(one.query.name, "*.rs");
}

#[tokio::test]
async fn a_taken_name_is_replaced_only_when_asked() {
    let (_root, engine, _db) = engine().await;
    saved(&engine, save(masks("Notes", "*.md"), false)).await;
    let taken = refused(&engine, save(masks("notes", "*.txt"), false)).await;
    assert_eq!(taken.code(), "saved_search_exists");
    let kept = engine.saved_search("Notes").await.expect("kept");
    assert_eq!(kept.query.name, "*.md");
    let list = saved(&engine, save(masks("notes", "*.txt"), true)).await;
    assert_eq!(names(&list), ["notes"]);
    assert_eq!(list[0].query.name, "*.txt");
}

#[tokio::test]
async fn delete_finds_the_name_without_case() {
    let (_root, engine, _db) = engine().await;
    saved(&engine, save(masks("Notes", "*.md"), false)).await;
    assert!(saved(&engine, delete(" NOTES ")).await.is_empty());
    let gone = refused(&engine, delete("Notes")).await;
    assert_eq!(gone.code(), "saved_search_not_found");
    let missing = engine.saved_search("Notes").await.expect_err("gone");
    assert_eq!(missing.code(), "saved_search_not_found");
}

#[tokio::test]
async fn a_search_that_could_not_run_or_is_too_large_is_not_saved() {
    let (_root, engine, _db) = engine().await;
    let mut regex = masks("regex", "(");
    regex.query.name_regex = true;
    let code = refused(&engine, save(regex, false)).await;
    assert_eq!(code.code(), "invalid_search");
    let mut empty = masks("empty", "*");
    empty.query.content = Some(ContentQuery::default());
    let code = refused(&engine, save(empty, false)).await;
    assert_eq!(code.code(), "invalid_search");
    let large = masks("large", &"x".repeat(MAX_SEARCH_BYTES));
    let code = refused(&engine, save(large, false)).await;
    assert_eq!(code.code(), "saved_search_invalid");
    let nameless = refused(&engine, save(masks(" ", "*"), false)).await;
    assert_eq!(nameless.code(), "saved_search_invalid");
    assert!(saved(&engine, Command::ListSavedSearches).await.is_empty());
}

#[tokio::test]
async fn the_number_and_the_size_of_all_are_bounded() {
    let (_root, engine, db) = engine().await;
    let full: Vec<SavedSearch> = (0..MAX_SAVED_SEARCHES)
        .map(|n| masks(&format!("s{n}"), "*"))
        .collect();
    db.set(SAVED_SEARCHES_KEY, &full).await.expect("stored");
    let more = refused(&engine, save(masks("more", "*"), false)).await;
    assert_eq!(more.code(), "saved_search_invalid");
    assert!(more.to_string().contains("at most 200"));
    let same = saved(&engine, save(masks("S0", "*.rs"), true)).await;
    assert_eq!(same.len(), MAX_SAVED_SEARCHES, "replacing needs no room");

    let text = "x".repeat(MAX_SEARCH_BYTES - 1024);
    let large: Vec<SavedSearch> = (0..MAX_SEARCHES_BYTES / MAX_SEARCH_BYTES)
        .map(|n| masks(&format!("s{n}"), &text))
        .collect();
    db.set(SAVED_SEARCHES_KEY, &large).await.expect("stored");
    let more = refused(&engine, save(masks("more", &text), false)).await;
    assert!(more.to_string().contains("together"), "{more}");
    let kept = saved(&engine, Command::ListSavedSearches).await;
    assert_eq!(kept.len(), large.len(), "nothing lost");
}

/// A value that is no list may be every search of the person in a form this version does not
/// know: it is said, and nothing writes over it.
#[tokio::test]
async fn a_stored_value_that_is_no_list_is_never_written_over() {
    let (_root, engine, db) = engine().await;
    let foreign = serde_json::json!({ "version": 2, "searches": [{ "name": "Notes" }] });
    db.set(SAVED_SEARCHES_KEY, &foreign).await.expect("stored");
    for command in [
        Command::ListSavedSearches,
        save(masks("new", "*"), false),
        save(masks("Notes", "*"), true),
        delete("Notes"),
    ] {
        let code = refused(&engine, command).await;
        assert_eq!(code.code(), "saved_searches_unreadable");
    }
    let missing = engine.saved_search("Notes").await.expect_err("unreadable");
    assert_eq!(missing.code(), "saved_searches_unreadable");
    let kept: Option<Value> = db.get(SAVED_SEARCHES_KEY).await.expect("read");
    assert_eq!(kept, Some(foreign));
}

/// An entry of a later version and a damaged one outlive saves and deletes here, unseen; only a
/// search saved over its name takes an entry's place, and only when asked.
#[tokio::test]
async fn entries_this_version_cannot_read_are_kept() {
    let (_root, engine, db) = engine().await;
    let later = serde_json::json!({ "name": "Later", "query": { "tag": "red" } });
    let damaged = serde_json::json!({ "name": 7 });
    let stored = serde_json::json!([later, damaged, { "name": "a", "query": {} }]);
    db.set(SAVED_SEARCHES_KEY, &stored).await.expect("stored");
    let raw = || async {
        let kept: Option<Vec<Value>> = db.get(SAVED_SEARCHES_KEY).await.expect("read");
        kept.expect("a list")
    };

    let list = saved(&engine, save(masks("b", "*.md"), false)).await;
    assert_eq!(names(&list), ["a", "b"]);
    let list = saved(&engine, delete("a")).await;
    assert_eq!(names(&list), ["b"]);
    let kept = raw().await;
    assert_eq!(kept.len(), 3);
    assert!(kept.contains(&later) && kept.contains(&damaged));

    let hidden = engine.saved_search("Later").await.expect_err("not run");
    assert_eq!(hidden.code(), "saved_search_not_found");
    let hidden = refused(&engine, delete("Later")).await;
    assert_eq!(hidden.code(), "saved_search_not_found");
    let taken = refused(&engine, save(masks("later", "*.rs"), false)).await;
    assert_eq!(taken.code(), "saved_search_exists");
    assert_eq!(raw().await, kept, "nothing written");

    let list = saved(&engine, save(masks("later", "*.rs"), true)).await;
    assert_eq!(names(&list), ["b", "later"]);
    let kept = raw().await;
    assert_eq!(kept.len(), 3);
    assert!(!kept.contains(&later) && kept.contains(&damaged));
}

/// Like the multi-rename presets they are no setting of the table: an export leaves them out and
/// a file that names them is refused in that row.
#[tokio::test]
async fn an_export_leaves_them_out_and_an_import_does_not_write_them() {
    let dir = tempfile::tempdir().expect("dir");
    let (engine, _) = seeded(dir.path()).await;
    let list = saved(&engine, save(masks("canary-search-5521", "*.md"), false)).await;
    let path = dir.path().join("all.rcexport");
    engine
        .dispatch(export(&path, ExportParts::ALL, None, false))
        .await
        .expect("exported");
    let text = std::fs::read_to_string(&path).expect("written");
    assert!(!text.contains(SAVED_SEARCHES_KEY) && !text.contains("canary-search-5521"));

    let rows = dir.path().join("rows.rcexport");
    let file = serde_json::json!({
        "format": "rcommander-export", "version": 1, "created_at": "",
        "content": {
            "origin": "abc", "secrets": false,
            "settings": [{ "setting": SAVED_SEARCHES_KEY, "value": [{ "name": "planted" }] }],
        }
    });
    std::fs::write(&rows, file.to_string()).expect("written");
    let done = report(&engine, import(&rows, None, false, None)).await;
    let row = done
        .rows
        .iter()
        .find(|row| row.key == format!("setting:{SAVED_SEARCHES_KEY}"))
        .expect("a row");
    assert!(matches!(row.status, RowStatus::Refused { .. }));
    assert_eq!(saved(&engine, Command::ListSavedSearches).await, list);
}
