//! The Saved searches tab through `apply` (RC-130-75). A call's task does not run in a test: its
//! answer ([`call`]) is awaited here and handed in, as the window's task would.

use std::sync::Arc;

use rc_engine::{
    SearchQuery,
    search::{FieldCompare, FieldQuery, Filters},
};
use tempfile::TempDir;

use super::*;
use crate::app::{
    harness::{self, Harness},
    search::{Field, Flag, Run},
};

async fn opened() -> (TempDir, Harness) {
    let root = harness::tree(&[("a.txt", "x"), ("sub/c.txt", "x")]);
    let mut harness = Harness::with_db(root.path()).await;
    harness.press("Alt+F7").await;
    send(&mut harness, SearchMsg::Tab(Tab::Saved)).await;
    (root, harness)
}

async fn send(harness: &mut Harness, message: SearchMsg) {
    harness.send(Message::Search(message)).await;
}

async fn text(harness: &mut Harness, field: Field, text: &str) {
    send(harness, SearchMsg::Text(field, text.to_owned())).await;
}

fn dialog(harness: &Harness) -> &SearchDialog {
    harness.app.search.as_ref().expect("the dialog")
}

fn names(harness: &Harness) -> Vec<&str> {
    dialog(harness)
        .saved
        .list
        .iter()
        .map(|search| search.name.as_str())
        .collect()
}

/// `command` run as the dialog's task runs it, its answer handed back.
async fn answered(harness: &mut Harness, command: Command) {
    let answer = call(harness.app.engine().clone(), command).await;
    harness.send(wrap(answer)).await;
}

/// Save pressed with `name` in the field, and the engine's answer.
async fn save(harness: &mut Harness, name: &str) {
    harness.send(wrap(SavedMsg::Name(name.to_owned()))).await;
    let command = harness
        .app
        .search
        .as_mut()
        .and_then(|dialog| dialog.saved_command(&SavedMsg::Save))
        .expect("a command");
    answered(harness, command).await;
}

/// `search` kept by somebody else, and the list read again.
async fn keep(harness: &mut Harness, search: SavedSearch) {
    let save = Command::SaveSearch {
        search,
        replace: true,
    };
    harness.app.engine().dispatch(save).await.expect("saved");
    answered(harness, Command::ListSavedSearches).await;
}

#[tokio::test]
async fn a_search_is_saved_and_taken_into_the_fields_without_starting() {
    let (root, mut harness) = opened().await;
    text(&mut harness, Field::Name, "*.txt").await;
    text(&mut harness, Field::Days, "7").await;
    send(&mut harness, SearchMsg::Flag(Flag::SkipHidden, true)).await;
    let wanted = dialog(&harness).form.clone();
    save(&mut harness, " Week ").await;
    assert_eq!(names(&harness), ["Week"]);
    assert_eq!(dialog(&harness).saved.chosen, Some(0));
    assert_eq!(
        dialog(&harness).saved.note,
        Some(Note::Kept("Week".to_owned()))
    );

    text(&mut harness, Field::Name, "*.log").await;
    text(&mut harness, Field::Days, "").await;
    text(&mut harness, Field::Start, "/elsewhere").await;
    assert_eq!(dialog(&harness).saved.note, None, "the fields changed");
    harness.send(wrap(SavedMsg::Choose(0))).await;
    let shown = dialog(&harness);
    assert_eq!(shown.form, wanted, "with the panel's folder");
    assert_eq!(shown.form.start, root.path().display().to_string());
    assert_eq!(shown.run, Run::Idle, "it does not start by itself");
    assert_eq!(shown.saved.note, Some(Note::Taken("Week".to_owned())));

    harness.press("Enter").await;
    assert!(dialog(&harness).running(), "Enter does");
}

#[tokio::test]
async fn the_start_folders_are_kept_only_when_asked() {
    let (_root, mut harness) = opened().await;
    text(&mut harness, Field::Start, "/a;/b").await;
    save(&mut harness, "without").await;
    harness.send(wrap(SavedMsg::Folders(true))).await;
    save(&mut harness, "with").await;
    let paths: Vec<usize> = dialog(&harness)
        .saved
        .list
        .iter()
        .map(|search| search.paths.len())
        .collect();
    assert_eq!(
        (names(&harness), paths),
        (vec!["with", "without"], vec![2, 0])
    );
    harness.send(wrap(SavedMsg::Choose(1))).await;
    assert!(!dialog(&harness).saved.folders);
    harness.send(wrap(SavedMsg::Walk(0))).await;
    assert!(dialog(&harness).saved.folders);
    assert_eq!(dialog(&harness).form.start, "/a;/b");
}

#[tokio::test]
async fn a_name_in_use_is_asked_about_first() {
    let (_root, mut harness) = opened().await;
    text(&mut harness, Field::Name, "*.txt").await;
    save(&mut harness, "Mine").await;
    text(&mut harness, Field::Name, "*.log").await;
    save(&mut harness, "mine").await;
    let asked = dialog(&harness).saved.ask.clone().expect("the question");
    assert_eq!(asked.name, "mine");
    assert_eq!(dialog(&harness).saved.list[0].query.name, "*.txt");

    // The question has the dialog: nothing else is taken, Enter without a button does nothing.
    text(&mut harness, Field::Name, "*.md").await;
    harness.press("Enter").await;
    harness.press("Tab").await;
    assert_eq!(harness.fields_walked.last(), Some(&false));
    assert_eq!(dialog(&harness).form.name, "*.log");
    assert!(dialog(&harness).saved.ask.is_some() && !dialog(&harness).running());

    harness.press("Escape").await;
    assert!(dialog(&harness).saved.ask.is_none());
    assert!(dialog(&harness).open, "only the question closed");
    let kept = harness.app.engine().saved_search("mine").await;
    assert_eq!(kept.expect("kept").query.name, "*.txt");

    save(&mut harness, "mine").await;
    let search = *dialog(&harness).saved.ask.clone().expect("asked again");
    harness.send(wrap(SavedMsg::Replace(true))).await;
    assert!(dialog(&harness).saved.ask.is_none());
    let replace = Command::SaveSearch {
        search,
        replace: true,
    };
    answered(&mut harness, replace).await;
    assert_eq!(names(&harness), ["mine"]);
    assert_eq!(dialog(&harness).saved.list[0].query.name, "*.log");
}

#[tokio::test]
async fn delete_removes_the_search_chosen() {
    let (_root, mut harness) = opened().await;
    for name in ["a", "b", "c"] {
        save(&mut harness, name).await;
    }
    harness.send(wrap(SavedMsg::Choose(1))).await;
    let command = harness
        .app
        .search
        .as_mut()
        .and_then(|dialog| dialog.saved_command(&SavedMsg::Delete))
        .expect("a command");
    answered(&mut harness, command).await;
    assert_eq!(names(&harness), ["a", "c"]);
    assert_eq!(dialog(&harness).saved.chosen, None);
    let dialog = harness.app.search.as_mut().expect("the dialog");
    assert!(dialog.saved_command(&SavedMsg::Delete).is_none());
}

#[tokio::test]
async fn what_cannot_be_saved_says_why() {
    let (_root, mut harness) = opened().await;
    save(&mut harness, "  ").await;
    assert_eq!(
        dialog(&harness).saved.note,
        Some(Note::Failed("saved_search_invalid"))
    );
    text(&mut harness, Field::Depth, "deep").await;
    harness.send(wrap(SavedMsg::Save)).await;
    assert_eq!(dialog(&harness).invalid, Some(Field::Depth));
    assert!(names(&harness).is_empty());
}

/// One the dialog cannot show whole leaves the fields alone, and neither Start nor Save takes
/// those fields for it.
#[tokio::test]
async fn a_search_the_dialog_cannot_show_is_not_taken() {
    let (_root, mut harness) = opened().await;
    let search = SavedSearch {
        name: "Executable".to_owned(),
        query: SearchQuery {
            filters: Filters {
                mode_bits: Some(0o111),
                ..Filters::default()
            },
            ..SearchQuery::default()
        },
        ..SavedSearch::default()
    };
    keep(&mut harness, search).await;
    let before = dialog(&harness).form.clone();
    harness.send(wrap(SavedMsg::Choose(0))).await;
    assert_eq!(dialog(&harness).form, before);
    assert_eq!(dialog(&harness).saved.note, Some(Note::Unshown));
    harness.press("Enter").await;
    assert_eq!(dialog(&harness).run, Run::Idle);
    let shown = harness.app.search.as_mut().expect("the dialog");
    assert!(shown.saved_command(&SavedMsg::Save).is_none());
}

/// Taken with start folders of its own, then the window closed and opened again: the fields start
/// in the panel's folder, so nothing says or marks that the search is in them.
#[tokio::test]
async fn opened_again_no_saved_search_is_in_the_fields() {
    let (root, mut harness) = opened().await;
    let search = SavedSearch {
        name: "Elsewhere".to_owned(),
        paths: vec!["/elsewhere".to_owned()],
        ..SavedSearch::default()
    };
    keep(&mut harness, search).await;
    harness.send(wrap(SavedMsg::Choose(0))).await;
    assert_eq!(dialog(&harness).form.start, "/elsewhere");
    harness.press("Escape").await;
    assert!(!dialog(&harness).open);
    harness.press("Alt+F7").await;
    assert_eq!(
        dialog(&harness).form.start,
        root.path().display().to_string()
    );
    // The list read at the opening marks nothing either.
    answered(&mut harness, Command::ListSavedSearches).await;
    let saved = &dialog(&harness).saved;
    assert_eq!((saved.chosen, saved.note.as_ref()), (None, None));
    assert!(saved.name.is_empty() && !saved.folders);
    assert_eq!(names(&harness), ["Elsewhere"], "still kept");
}

/// "Executable", which the dialog cannot show, chosen.
async fn unshown_chosen() -> (TempDir, Harness) {
    let (root, mut harness) = opened().await;
    let mut search = SavedSearch {
        name: "Executable".to_owned(),
        ..SavedSearch::default()
    };
    search.query.filters.mode_bits = Some(0o111);
    keep(&mut harness, search).await;
    harness.send(wrap(SavedMsg::Choose(0))).await;
    assert!(dialog(&harness).saved.unshown());
    (root, harness)
}

/// Nothing is chosen or named, and Enter runs the fields as the person's own.
async fn let_go(harness: &mut Harness) {
    let saved = &dialog(harness).saved;
    assert_eq!(saved.chosen, None);
    assert!(saved.name.is_empty() && !saved.unshown(), "{saved:?}");
    harness.press("Enter").await;
    assert!(dialog(harness).running());
}

/// Whatever ends the note of a search the dialog cannot show ends its choice and its name.
#[tokio::test]
async fn an_unshown_search_goes_with_its_note() {
    let (_root, mut harness) = unshown_chosen().await;
    send(&mut harness, SearchMsg::Tab(Tab::General)).await;
    send(&mut harness, SearchMsg::Tab(Tab::Saved)).await;
    answered(&mut harness, Command::ListSavedSearches).await;
    let_go(&mut harness).await;

    let (_root, mut harness) = unshown_chosen().await;
    let failed = SavedMsg::Listed(Err("database_error"));
    harness.send(wrap(failed)).await;
    assert_eq!(
        dialog(&harness).saved.note,
        Some(Note::Failed("database_error"))
    );
    let_go(&mut harness).await;

    let (_root, mut harness) = unshown_chosen().await;
    let other = Box::new(SavedSearch::default());
    let failed = SavedMsg::Stored(other, Err("database_error"));
    harness.send(wrap(failed)).await;
    let_go(&mut harness).await;
}

/// An earlier save that comes back late leaves the search chosen since alone.
#[tokio::test]
async fn a_late_save_does_not_end_the_lock() {
    let (_root, mut harness) = unshown_chosen().await;
    let earlier = SavedSearch {
        name: "Earlier".to_owned(),
        ..SavedSearch::default()
    };
    let mut list = dialog(&harness).saved.list.clone();
    list.insert(0, earlier.clone());
    let stored = SavedMsg::Stored(Box::new(earlier), Ok(list));
    harness.send(wrap(stored)).await;
    let saved = &dialog(&harness).saved;
    assert_eq!((saved.chosen, saved.name.as_str()), (Some(1), "Executable"));
    assert!(saved.unshown());
}

/// Deleted, it holds the fields no longer.
#[tokio::test]
async fn deleting_an_unshown_search_frees_the_fields() {
    let (_root, mut harness) = unshown_chosen().await;
    let command = harness
        .app
        .search
        .as_mut()
        .and_then(|dialog| dialog.saved_command(&SavedMsg::Delete))
        .expect("a command");
    answered(&mut harness, command).await;
    assert!(names(&harness).is_empty());
    assert_eq!(dialog(&harness).saved.note, None);
    let_go(&mut harness).await;
}

/// A saved search on a plugin that is not there says so, and keeps its condition: the engine
/// refuses it rather than searching without it.
#[tokio::test]
async fn a_missing_plugin_is_said_and_its_condition_stays() {
    let (_root, mut harness) = opened().await;
    let search = SavedSearch {
        name: "Wide".to_owned(),
        query: SearchQuery {
            field: Some(FieldQuery {
                field: "image.width.px".to_owned(),
                compare: FieldCompare::Greater,
                value: "1920".to_owned(),
            }),
            ..SearchQuery::default()
        },
        ..SavedSearch::default()
    };
    keep(&mut harness, search.clone()).await;
    harness.send(wrap(SavedMsg::Choose(0))).await;
    assert_eq!(
        dialog(&harness).saved.note,
        Some(Note::Taken("Wide".to_owned())),
        "the fields are not read yet"
    );
    send(&mut harness, SearchMsg::Fields(Arc::default())).await;
    assert_eq!(dialog(&harness).saved.note, Some(Note::PluginMissing));
    let query = dialog(&harness).form.query().expect("reads");
    assert_eq!(query.field, search.query.field);
    let refused = harness.app.engine().start_search(None, &[], &query).await;
    let code = refused.err().map(|error| error.code());
    assert_eq!(code, Some("search_field_unknown"));
    // Chosen again with the fields read.
    harness.send(wrap(SavedMsg::Choose(0))).await;
    assert_eq!(dialog(&harness).saved.note, Some(Note::PluginMissing));
}

/// The setting's default for archives does not change a saved search taken before it came.
#[tokio::test]
async fn a_late_setup_leaves_a_saved_search_alone() {
    let (_root, mut harness) = opened().await;
    save(&mut harness, "plain").await;
    harness.send(wrap(SavedMsg::Choose(0))).await;
    let setup = crate::app::search::Setup {
        archives: true,
        everything: crate::app::search::Everything::Hidden,
    };
    send(&mut harness, SearchMsg::Setup(setup)).await;
    assert!(!dialog(&harness).form.archives);
}
