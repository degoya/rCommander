//! A saved search over MCP (RC-130-75): it becomes the call it stands for before anything judges
//! that call, so every check a written-out search meets it meets too.

use std::fs;

use rc_engine::{
    SearchQuery,
    search::{ContentQuery, FieldCompare, FieldQuery, Filters, KindFilter, TextEncoding},
    settings::MCP_ASK_OUTSIDE_PANELS_KEY,
};
use serde_json::json;

use super::*;
use crate::test_support::{Built, Fixture, call, call_confirmed};

/// `root/` with `app.log` ("an error"), `ok.log` ("fine"), `docs/same.log` ("fine") and
/// `.ssh/id_ed25519`.
async fn built(codes: bool) -> Built {
    let mut fixture = Fixture::new();
    if codes {
        fixture = fixture.with_codes();
    }
    let root = fixture.root();
    fs::write(root.join("app.log"), "an error").expect("write");
    fs::write(root.join("ok.log"), "fine").expect("write");
    fs::create_dir(root.join("docs")).expect("mkdir");
    fs::write(root.join("docs/same.log"), "fine").expect("write");
    fs::create_dir(root.join(".ssh")).expect("mkdir");
    fs::write(root.join(".ssh/id_ed25519"), "an error").expect("write");
    fixture.build().await
}

/// Saves `search` as the person does in the window.
async fn keep(built: &Built, search: SavedSearch) {
    built
        .engine
        .dispatch(Command::SaveSearch {
            search,
            replace: true,
        })
        .await
        .expect("saved");
}

fn masks(name: &str, masks: &str) -> SavedSearch {
    SavedSearch {
        name: name.to_owned(),
        query: SearchQuery {
            name: masks.to_owned(),
            ..SearchQuery::default()
        },
        ..SavedSearch::default()
    }
}

fn found(page: &Value) -> Vec<&str> {
    page["hits"]
        .as_array()
        .unwrap_or_else(|| panic!("hits: {page}"))
        .iter()
        .map(|hit| hit["name"].as_str().expect("a name"))
        .collect()
}

fn object(value: Value) -> JsonObject {
    match value {
        Value::Object(object) => object,
        other => panic!("an object, got {other}"),
    }
}

/// Every field of the query, those the window cannot show among them.
fn full() -> SearchQuery {
    SearchQuery {
        name: "*.rs | target\\".into(),
        name_regex: true,
        case_sensitive: true,
        content: Some(ContentQuery {
            text: "needle".into(),
            regex: true,
            case_sensitive: true,
            whole_words: true,
            encodings: vec![
                TextEncoding::Auto,
                TextEncoding::Utf8,
                TextEncoding::Utf16Le,
                TextEncoding::Utf16Be,
                TextEncoding::Windows1252,
            ],
            not_containing: true,
            skip_binary: true,
        }),
        filters: Filters {
            kind: KindFilter::Files,
            min_size: Some(1),
            max_size: Some(4096),
            modified_after: Some(1_700_000_000),
            modified_before: Some(1_800_000_000),
            max_age_secs: Some(604_800),
            hidden: Some(false),
            readonly: Some(true),
            system: Some(false),
            archive: Some(true),
            mode_bits: Some(73),
        },
        field: Some(FieldQuery {
            field: "image.width.px".into(),
            compare: FieldCompare::GreaterOrEqual,
            value: "1920".into(),
        }),
        max_depth: Some(3),
        follow_symlinks: true,
        skip_hidden: true,
        archives: true,
        duplicates: None,
    }
}

/// What the tool reads back from the arguments is the search that was saved: no condition is
/// lost on the way, whatever the query grows.
#[test]
fn the_arguments_say_every_condition() {
    for query in [full(), SearchQuery::default()] {
        let search = SavedSearch {
            name: "x".into(),
            paths: vec!["/a".into(), "b".into()],
            query: query.clone(),
            ..SavedSearch::default()
        };
        let whole = expanded(SEARCH, &object(json!({ "saved": "x" })), &search).expect("expands");
        assert!(!whole.contains_key(SAVED));
        let params: SearchParams = serde_json::from_value(Value::Object(whole)).expect("parses");
        let (panel, paths, back) = params.into_query();
        assert_eq!((panel, back), (None, query));
        assert_eq!(paths, ["/a", "b"]);
    }
}

#[test]
fn a_day_becomes_its_seconds_and_what_stands_beside_the_name_stays() {
    let search = SavedSearch {
        modified_from: Some("2026-01-31".into()),
        modified_to: Some("2026-02-01".into()),
        paths: vec!["/a".into()],
        ..masks("x", "*.rs")
    };
    let given = object(json!({
        "saved": "x", "panel": "right", "paths": ["/b"], "limit": 5, "cursor": "c", "content": null,
    }));
    let whole = expanded(SEARCH, &given, &search).expect("expands");
    let from = rc_engine::search::day_first_second("2026-01-31");
    let to = rc_engine::search::day_last_second("2026-02-01");
    assert_eq!(whole["modified_after"].as_u64(), from);
    assert_eq!(whole["modified_before"].as_u64(), to);
    assert_eq!(whole["panel"], "right");
    assert_eq!(whole["paths"], json!(["/b"]), "the call's own folders");
    assert_eq!(
        (&whole["limit"], &whole["cursor"]),
        (&json!(5), &json!("c"))
    );
    assert!(!whole.contains_key("content"));
}

#[tokio::test]
async fn an_agent_saves_lists_runs_and_deletes_a_search() {
    let built = built(true).await;
    let client = built.client().await;
    let save = json!({ "save_as": "Logs", "name": "*.log", "max_depth": 0 });
    let answer = call(&client, "searches_save", save.clone()).await;
    assert!(answer.to_string().contains("Logs"), "{answer}");
    let page = call(&client, "files_search", json!({ "saved": "logs" })).await;
    assert_eq!(found(&page), ["app.log", "ok.log"]);
    // The paging goes on over the same search.
    let first = call(
        &client,
        "files_search",
        json!({ "saved": "Logs", "limit": 1 }),
    )
    .await;
    let next = json!({ "saved": "Logs", "limit": 1, "cursor": first["next_cursor"] });
    let second = call(&client, "files_search", next).await;
    assert_eq!(found(&second), ["ok.log"]);
    // Elsewhere, without changing what is saved.
    let page = call(
        &client,
        "files_search",
        json!({ "saved": "Logs", "paths": ["docs"] }),
    )
    .await;
    assert_eq!(found(&page), ["same.log"]);

    let taken = call(&client, "searches_save", save.clone()).await;
    assert_eq!(taken["code"], "saved_search_exists");
    let mut again = save;
    again["replace"] = json!(true);
    again["name"] = json!("app*");
    // Replacing loses the search that was there: asked about, as deleting it is.
    let asked = call(&client, "searches_save", again.clone()).await;
    assert_eq!(asked["confirmation_required"], true, "{asked}");
    let kept = built.engine.saved_search("Logs").await.expect("kept");
    assert_eq!(kept.query.name, "*.log");
    call_confirmed(&client, "searches_save", again).await;
    let page = call(&client, "files_search", json!({ "saved": "Logs" })).await;
    assert_eq!(found(&page), ["app.log"]);

    let asked = call(&client, "searches_delete", json!({ "name": "Logs" })).await;
    assert_eq!(asked["confirmation_required"], true, "{asked}");
    call_confirmed(&client, "searches_delete", json!({ "name": "Logs" })).await;
    let list = call(&client, "searches_list", json!({})).await;
    assert!(!list.to_string().contains("Logs"), "{list}");
    let gone = call(&client, "files_search", json!({ "saved": "Logs" })).await;
    assert_eq!(gone["code"], "saved_search_not_found");
}

/// A condition beside the name is refused, never merged or dropped.
#[tokio::test]
async fn a_saved_search_takes_no_other_condition() {
    let built = built(false).await;
    keep(&built, masks("Logs", "*.log")).await;
    let client = built.client().await;
    for beside in [
        json!({ "saved": "Logs", "name": "*" }),
        json!({ "saved": "Logs", "content": { "text": "error" } }),
        json!({ "saved": "Logs", "hidden": false }),
    ] {
        let answer = call(&client, "files_search", beside.clone()).await;
        assert_eq!(answer["code"], "invalid_params", "{beside}: {answer}");
    }
    for call_only in ["panel", "limit", "cursor", "saved"] {
        let mut arguments = json!({ "save_as": "new", "name": "*" });
        arguments[call_only] = match call_only {
            "limit" => json!(5),
            "panel" => json!("left"),
            _ => json!("x"),
        };
        let answer = call(&client, "searches_save", arguments).await;
        assert_eq!(answer["code"], "invalid_params", "{call_only}: {answer}");
    }
}

#[tokio::test]
async fn a_search_for_duplicates_runs_with_its_own_tool() {
    let built = built(false).await;
    let client = built.client().await;
    call(
        &client,
        "searches_save",
        json!({ "save_as": "Copies", "name": "*.log", "same_contents": true }),
    )
    .await;
    let other = call(&client, "files_search", json!({ "saved": "Copies" })).await;
    assert_eq!(other["code"], "invalid_params", "{other}");
    let page = call(
        &client,
        "files_find_duplicates",
        json!({ "saved": "Copies" }),
    )
    .await;
    assert_eq!(page["groups"].as_array().map(Vec::len), Some(1), "{page}");
    let clash = json!({ "saved": "Copies", "same_name": true });
    let clash = call(&client, "files_find_duplicates", clash).await;
    assert_eq!(clash["code"], "invalid_params", "{clash}");
    // One that does not say what a duplicate is leaves it to the call.
    keep(&built, masks("Logs", "*.log")).await;
    let page = call(
        &client,
        "files_find_duplicates",
        json!({ "saved": "Logs", "same_contents": true }),
    )
    .await;
    assert_eq!(page["groups"].as_array().map(Vec::len), Some(1), "{page}");
}

/// The start folders a person saved are judged as an agent's own are: a share on another
/// machine is refused before anything opens it.
#[tokio::test]
async fn a_saved_share_is_refused() {
    let built = built(false).await;
    for share in [r"\\attacker\share", "//attacker/share", "file://attacker/x"] {
        let search = SavedSearch {
            paths: vec!["docs".into(), share.into()],
            ..masks("Share", "*")
        };
        keep(&built, search).await;
        let client = built.client().await;
        let written = json!({ "name": "*", "paths": ["docs", share] });
        for tool in [SEARCH, DUPLICATES] {
            let saved = call(&client, tool, json!({ "saved": "Share" })).await;
            let direct = call(&client, tool, written.clone()).await;
            assert_eq!(saved["code"], direct["code"], "{tool} {share}: {saved}");
            assert!(saved["code"].is_string(), "{tool} {share}: {saved}");
        }
    }
    let client = built.client().await;
    let kept = json!({ "save_as": "mine", "paths": [r"\\attacker\share"] });
    let answer = call(&client, "searches_save", kept).await;
    assert_eq!(answer["code"], "network_path", "{answer}");
}

/// The read guard: a text is not looked for in a folder of keys, named directly or saved.
#[tokio::test]
async fn a_saved_folder_of_keys_is_not_read() {
    let built = built(false).await;
    let mut search = SavedSearch {
        paths: vec![".ssh".into()],
        ..masks("Keys", "*")
    };
    search.query.content = Some(ContentQuery {
        text: "error".into(),
        ..ContentQuery::default()
    });
    keep(&built, search).await;
    let client = built.client().await;
    let answer = call(&client, "files_search", json!({ "saved": "Keys" })).await;
    assert_eq!(answer["code"], "sensitive_path", "{answer}");
}

/// `mcp.ask.outside_panels`: a saved folder outside the panels asks as a written one does, and
/// the code of that question is bound to the search it showed.
#[tokio::test]
async fn a_saved_folder_outside_the_panels_asks() {
    let built = built(true).await;
    built
        .db
        .set(MCP_ASK_OUTSIDE_PANELS_KEY, &true)
        .await
        .expect("set");
    let outside = tempfile::tempdir().expect("temp dir");
    fs::write(outside.path().join("far.log"), "x").expect("write");
    let search = SavedSearch {
        paths: vec![outside.path().to_string_lossy().into_owned()],
        ..masks("Far", "*.log")
    };
    keep(&built, search.clone()).await;
    keep(&built, masks("Near", "app.log")).await;
    let client = built.client().await;
    let near = call(&client, "files_search", json!({ "saved": "Near" })).await;
    assert_eq!(found(&near), ["app.log"]);
    let asked = call(&client, "files_search", json!({ "saved": "Far" })).await;
    assert_eq!(asked["confirmation_required"], true, "{asked}");
    let code = asked["confirmation"].clone();

    // Changed between the question and the yes: asked again, not run.
    let changed = SavedSearch {
        query: SearchQuery::default(),
        ..search
    };
    keep(&built, changed).await;
    let again = json!({ "saved": "Far", "confirmation": code });
    let again = call(&client, "files_search", again).await;
    assert!(again.get("hits").is_none(), "{again}");
    let page = call_confirmed(&client, "files_search", json!({ "saved": "Far" })).await;
    assert_eq!(found(&page), ["far.log"]);
}

/// A condition on a plugin that is not installed is refused, never left out.
#[tokio::test]
async fn a_missing_plugin_field_is_refused() {
    let built = built(false).await;
    let mut search = masks("Wide", "*");
    search.query.field = Some(FieldQuery {
        field: "image.width.px".into(),
        compare: FieldCompare::Greater,
        value: "1920".into(),
    });
    keep(&built, search).await;
    let client = built.client().await;
    let answer = call(&client, "files_search", json!({ "saved": "Wide" })).await;
    assert_eq!(answer["code"], "search_field_unknown", "{answer}");
}

/// A tool that would get the name itself refuses it: the checks before it saw no folders.
#[test]
fn a_name_nothing_expanded_is_refused() {
    let named: SearchParams = serde_json::from_value(json!({ "saved": "Logs" })).expect("parses");
    assert!(refuse_unexpanded(&named).is_some());
    let plain: SearchParams = serde_json::from_value(json!({ "name": "*" })).expect("parses");
    assert!(refuse_unexpanded(&plain).is_none());
}
