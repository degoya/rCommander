use serde_json::{Value, json};

use super::*;
use crate::search::{
    ContentQuery, DuplicateQuery, FieldCompare, FieldQuery, Filters, KindFilter, TextEncoding,
};

/// Every field of the query says something other than its default.
fn full() -> SavedSearch {
    SavedSearch {
        name: "All of it".into(),
        paths: vec!["C:\\Data".into(), "D:\\Photos".into()],
        everything: true,
        query: SearchQuery {
            name: "*.rs;*.toml | target\\".into(),
            name_regex: true,
            case_sensitive: true,
            content: Some(ContentQuery {
                text: "needle".into(),
                regex: true,
                case_sensitive: true,
                whole_words: true,
                encodings: vec![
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
                modified_after: None,
                modified_before: None,
                max_age_secs: Some(7 * 24 * 60 * 60),
                hidden: Some(true),
                readonly: Some(false),
                system: Some(true),
                archive: Some(false),
                mode_bits: Some(0o111),
            },
            field: Some(FieldQuery {
                field: "image.width.px".into(),
                compare: FieldCompare::GreaterOrEqual,
                value: "1920".into(),
            }),
            max_depth: Some(0),
            follow_symlinks: true,
            skip_hidden: true,
            archives: true,
            duplicates: Some(DuplicateQuery {
                name: true,
                size: true,
                content: true,
            }),
        },
        modified_from: Some("2026-01-31".into()),
        modified_to: Some("2026-02-28".into()),
    }
}

fn named(name: &str) -> SavedSearch {
    SavedSearch {
        name: name.into(),
        ..SavedSearch::default()
    }
}

fn stored(searches: &[SavedSearch]) -> Value {
    serde_json::to_value(searches).expect("serializes")
}

fn readable(value: Value) -> Vec<SavedSearch> {
    StoredSearches::read(value).expect("a list").shown
}

fn names(searches: &[SavedSearch]) -> Vec<&str> {
    searches.iter().map(|search| search.name.as_str()).collect()
}

#[test]
fn every_condition_comes_back_from_the_store() {
    let text = serde_json::to_string(&[full()]).expect("serializes");
    let back = readable(serde_json::from_str(&text).expect("json"));
    assert_eq!(back, [full()]);
}

/// "Not older than 7 days" is kept as an age, a date as its day.
#[test]
fn an_age_stays_relative_and_a_day_becomes_its_seconds() {
    let query = full().resolved().expect("reads");
    assert_eq!(query.filters.max_age_secs, Some(604_800));
    assert_eq!(query.filters.modified_after, day_first_second("2026-01-31"));
    assert_eq!(query.filters.modified_before, day_last_second("2026-02-28"));
    let mut without_days = query;
    without_days.filters.modified_after = None;
    without_days.filters.modified_before = None;
    assert_eq!(without_days, full().query);
    let text = serde_json::to_string(&full()).expect("serializes");
    assert!(text.contains("2026-01-31") && text.contains("2026-02-28"));
}

#[test]
fn a_day_is_kept_in_one_spelling() {
    let search = SavedSearch {
        modified_from: Some(" 2026-1-5 ".into()),
        ..named("  Trimmed  ")
    };
    let kept = search.checked().expect("reads");
    assert_eq!(kept.modified_from.as_deref(), Some("2026-01-05"));
    assert_eq!(kept.name, "Trimmed");
}

#[test]
fn what_cannot_be_kept_is_refused_with_its_reason() {
    let refused = |search: SavedSearch| search.checked().expect_err("refused").to_string();
    for name in ["", "  ", "a\nb", &"x".repeat(MAX_SEARCH_NAME + 1)] {
        assert!(refused(named(name)).contains("name"), "{name:?}");
    }
    let folders = |paths: Vec<String>| SavedSearch {
        paths,
        ..named("folders")
    };
    assert!(refused(folders(vec![" ".into()])).contains("start folder"));
    assert!(refused(folders(vec!["/a\0b".into()])).contains("start folder"));
    let many = vec!["/a".to_owned(); MAX_SAVED_FOLDERS + 1];
    assert!(refused(folders(many)).contains("64 start folders"));
    let day = SavedSearch {
        modified_to: Some("soon".into()),
        ..named("day")
    };
    assert!(refused(day).contains("YYYY-MM-DD"));
    let mut both = SavedSearch {
        modified_from: Some("2026-01-31".into()),
        ..named("both")
    };
    both.query.filters.modified_after = Some(1);
    assert!(refused(both).contains("both"));
    let mut large = named("large");
    large.query.name = "x".repeat(MAX_SEARCH_BYTES);
    assert!(refused(large).contains("16 KiB"));
}

#[test]
fn a_bad_entry_is_dropped_alone() {
    let mut value = stored(&[named("b"), named("B"), named(""), named("a")]);
    let entries = value.as_array_mut().expect("a list");
    entries.push(json!("no search"));
    entries.push(json!({ "query": {} }));
    entries.push(json!({ "name": "wrong", "query": { "max_depth": "deep" } }));
    entries.push(json!({ "name": "large", "query": { "name": "x".repeat(MAX_SEARCH_BYTES) } }));
    assert_eq!(names(&readable(value)), ["a", "b"]);
    for no_list in [json!({ "name": "no list" }), json!("text"), json!(3)] {
        let refused = StoredSearches::read(no_list).expect_err("no list");
        assert_eq!(refused, SavedSearchError::Unreadable);
    }
    assert!(readable(Value::Null).is_empty());
}

/// An entry of a later version with a condition this one does not know is not offered without it.
#[test]
fn an_unknown_condition_drops_the_entry() {
    let value = json!([
        { "name": "old", "query": { "name": "*.rs" } },
        { "name": "top", "query": {}, "owner": "me" },
        { "name": "query", "query": { "tag": "red" } },
        { "name": "filters", "query": { "filters": { "min_links": 2 } } },
        { "name": "content", "query": { "content": { "text": "x", "near": "y" } } },
        { "name": "unset", "query": { "tag": null, "strict": false, "tags": [] } },
    ]);
    assert_eq!(names(&readable(value)), ["old", "unset"]);
}

#[test]
fn the_list_is_bounded_in_number_and_size() {
    let many: Vec<SavedSearch> = (0..MAX_SAVED_SEARCHES + 5)
        .map(|n| named(&format!("s{n}")))
        .collect();
    assert_eq!(readable(stored(&many)).len(), MAX_SAVED_SEARCHES);
    let large: Vec<SavedSearch> = (0..30)
        .map(|n| {
            let mut search = named(&format!("s{n}"));
            search.query.name = "x".repeat(MAX_SEARCH_BYTES - 2048);
            search
        })
        .collect();
    let kept = readable(stored(&large));
    assert!(!kept.is_empty() && kept.len() < large.len());
    assert!(kept.iter().map(SavedSearch::bytes).sum::<usize>() <= MAX_SEARCHES_BYTES);
}

/// What this version does not understand is written back untouched behind what it does.
#[test]
fn an_entry_that_is_not_shown_is_written_back_as_it_is() {
    let later = json!({ "name": "later", "query": { "tag": "red", "rank": 1.5 }, "owner": "me" });
    let damaged = json!({ "name": 7 });
    let value = json!([later, { "name": "b", "query": {} }, damaged, { "name": "a" }]);
    let mut searches = StoredSearches::read(value).expect("a list");
    assert_eq!(names(&searches.shown), ["a", "b"]);
    assert_eq!(searches.taken(" LATER "), Some("later"));
    let written = serde_json::to_value(searches.entries()).expect("serializes");
    assert_eq!(written.as_array().map(Vec::len), Some(4));
    assert_eq!((&written[2], &written[3]), (&later, &damaged));

    searches.drop_hidden("Later");
    assert_eq!(searches.hidden, [damaged]);
}

/// The hidden entries get the room the shown searches leave, in number and in bytes.
#[test]
fn hidden_entries_are_kept_within_the_limits() {
    let mut entries: Vec<Value> = (0..5)
        .map(|n| json!({ "name": format!("later{n}"), "tag": 1 }))
        .collect();
    let many: Vec<SavedSearch> = (0..MAX_SAVED_SEARCHES - 2)
        .map(|n| named(&format!("s{n}")))
        .collect();
    entries.extend(stored(&many).as_array().expect("a list").clone());
    let searches = StoredSearches::read(Value::Array(entries)).expect("a list");
    assert_eq!(searches.shown.len(), MAX_SAVED_SEARCHES - 2);
    assert_eq!(searches.hidden.len(), 5);
    assert_eq!(searches.entries().len(), MAX_SAVED_SEARCHES);

    let huge = json!({ "name": "huge", "tag": "x".repeat(MAX_SEARCHES_BYTES) });
    let small = json!({ "name": "small", "tag": 1 });
    let searches = StoredSearches::read(json!([huge, small, { "name": "a" }])).expect("a list");
    let written = serde_json::to_value(searches.entries()).expect("serializes");
    assert_eq!(written.as_array().map(Vec::len), Some(2));
    assert_eq!(written[1], small);
}
