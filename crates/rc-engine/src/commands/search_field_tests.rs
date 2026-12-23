//! `files.search`, the dialog's search and the duplicate search with a condition on a content
//! plugin's field (RC-130-01), answered by a fake plugin (`columns/content/fake.rs`): it claims
//! `*.val` and reads the number the file holds.

use std::{path::Path, sync::Arc, sync::atomic::Ordering, time::Duration};

use crate::{
    Command, DuplicatesRequest, Engine, EngineError, EngineEvent, Outcome, SearchEvent, SearchHit,
    SearchQuery, SearchRequest, SearchStats,
    columns::content_fake::{self as fake, Seen},
    search::{ContentQuery, DuplicateQuery, FieldCompare, FieldQuery, Filters},
    test_support,
};

const FILES: &[(&str, &str)] = &[
    ("a.val", "7"),
    ("b.val", "slow 12"),
    ("c.val", "none"),
    ("d.val", "broken"),
    ("e.txt", "9"),
    ("sub/f.val", "20"),
    ("sub/secret.val", "30"),
];

fn sized(compare: FieldCompare, value: &str) -> SearchQuery {
    SearchQuery {
        field: Some(FieldQuery {
            field: "fake.size.px".to_owned(),
            compare,
            value: value.to_owned(),
        }),
        ..SearchQuery::default()
    }
}

fn request(query: &SearchQuery, limit: Option<usize>, cursor: Option<String>) -> Command {
    Command::SearchFiles(SearchRequest {
        panel: None,
        paths: Vec::new(),
        query: query.clone(),
        limit,
        cursor,
    })
}

type Page = (Vec<SearchHit>, Option<String>, SearchStats);

fn page(outcome: Result<Outcome, EngineError>) -> Page {
    match outcome {
        Ok(Outcome::SearchResults {
            hits,
            next_cursor,
            stats,
        }) => (hits, next_cursor, stats),
        other => panic!("search results, got {other:?}"),
    }
}

fn names(hits: &[SearchHit]) -> Vec<&str> {
    hits.iter().map(|hit| hit.entry.name.as_str()).collect()
}

/// The names of the files the plugin was asked about, each once.
fn asked(seen: &Seen) -> Vec<String> {
    let mut names: Vec<String> = seen.calls().into_iter().map(|(name, _)| name).collect();
    names.sort();
    names.dedup();
    names
}

/// A read judge: files whose name starts with `secret`.
fn secrets(path: &Path) -> Option<&'static str> {
    path.file_name()?
        .to_string_lossy()
        .starts_with("secret")
        .then_some("a test secret")
}

/// Slow values are waited for; a file without a value matches nothing, not even `!=`.
#[tokio::test]
async fn a_search_finds_files_by_a_plugins_field() {
    let (_root, engine) = test_support::engine(FILES).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    let cases: [(FieldCompare, &str, &[&str]); 4] = [
        (
            FieldCompare::GreaterOrEqual,
            "12",
            &["b.val", "f.val", "secret.val"],
        ),
        (FieldCompare::Equal, "7", &["a.val"]),
        (
            FieldCompare::NotEqual,
            "7",
            &["b.val", "f.val", "secret.val"],
        ),
        (FieldCompare::Less, "0", &[]),
    ];
    for (compare, value, found) in cases {
        let query = sized(compare, value);
        let (hits, _, stats) = page(engine.dispatch(request(&query, None, None)).await);
        assert_eq!(names(&hits), found, "{compare} {value}");
        assert_eq!(stats.hits, found.len() as u64);
        assert_eq!(stats.skipped, 0);
    }
    assert!(!asked(&seen).contains(&"e.txt".to_owned()), "not claimed");
}

/// The name and the filters go first: what they drop is never read by the plugin. The text inside
/// goes last.
#[tokio::test]
async fn the_plugin_sees_only_what_the_cheap_conditions_left() {
    let (_root, engine) = test_support::engine(FILES).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    let query = SearchQuery {
        name: "*.val | a*".to_owned(),
        filters: Filters {
            max_size: Some(2),
            ..Filters::default()
        },
        content: Some(ContentQuery {
            text: "2".to_owned(),
            ..ContentQuery::default()
        }),
        ..sized(FieldCompare::Greater, "5")
    };
    let (hits, _, _) = page(engine.dispatch(request(&query, None, None)).await);
    assert_eq!(names(&hits), ["f.val"]);
    assert_eq!(asked(&seen), ["f.val", "secret.val"]);
}

#[tokio::test]
async fn a_condition_that_cannot_hold_is_refused_before_the_search() {
    let (_root, engine) = test_support::engine(FILES).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    let gone = SearchQuery {
        field: Some(FieldQuery {
            field: "gone.size".to_owned(),
            compare: FieldCompare::Equal,
            value: "7".to_owned(),
        }),
        ..SearchQuery::default()
    };
    for (query, code) in [
        (sized(FieldCompare::Equal, "wide"), "search_field_value"),
        (sized(FieldCompare::Contains, "7"), "search_field_compare"),
        (gone, "search_field_unknown"),
    ] {
        let paged = engine.dispatch_mcp(request(&query, None, None)).await;
        assert_eq!(paged.expect_err("refused").code(), code);
        let streamed = engine.start_search(None, &[], &query).await;
        assert_eq!(streamed.expect_err("refused").code(), code);
    }
    assert_eq!(seen.opened.load(Ordering::Relaxed), 0);
}

/// Over MCP a file the read guard keeps is not read, no hit and not counted, whatever is asked. No
/// plugin is given one for the person either.
#[tokio::test]
async fn a_guarded_file_is_neither_read_nor_counted_over_mcp() {
    let (_root, engine) = test_support::engine(FILES).await;
    assert!(engine.attach_read_judge(secrets));
    let seen = fake::attach(&engine, Duration::ZERO);
    for (compare, value) in [
        (FieldCompare::Greater, "12"),
        (FieldCompare::NotEqual, "7000"),
        (FieldCompare::Equal, "30"),
    ] {
        let query = sized(compare, value);
        let (hits, _, stats) = page(engine.dispatch_mcp(request(&query, None, None)).await);
        assert!(!names(&hits).contains(&"secret.val"), "{compare} {value}");
        assert_eq!(stats.hits, hits.len() as u64);
        assert_eq!(stats.skipped, 0, "nothing says it was in question");
    }
    let query = sized(FieldCompare::Equal, "30");
    let (hits, _, _) = page(engine.dispatch(request(&query, None, None)).await);
    assert!(hits.is_empty(), "{hits:?}");
    assert!(!asked(&seen).contains(&"secret.val".to_owned()));
}

/// A value the person's search left in the cache before MCP was there is no way round the guard.
#[tokio::test]
async fn a_guarded_file_stays_out_when_its_value_is_known() {
    let (_root, engine) = test_support::engine(FILES).await;
    fake::attach(&engine, Duration::ZERO);
    let query = sized(FieldCompare::Equal, "30");
    let (hits, _, _) = page(engine.dispatch(request(&query, None, None)).await);
    assert_eq!(names(&hits), ["secret.val"]);
    assert!(engine.attach_read_judge(secrets));
    let (hits, _, _) = page(engine.dispatch_mcp(request(&query, None, None)).await);
    assert!(hits.is_empty(), "{hits:?}");
}

#[tokio::test]
async fn a_stop_ends_the_plugin_that_reads() {
    let (_root, engine) = test_support::engine(&[("a.val", "7")]).await;
    let seen = fake::attach(&engine, Duration::from_secs(60));
    let query = sized(FieldCompare::Equal, "7");
    let mut handle = engine.start_search(None, &[], &query).await.expect("start");
    fake::until("the plugin reads", || !seen.calls().is_empty()).await;
    handle.cancel();
    let mut last = None;
    while let Some(event) = handle.next().await {
        assert!(!matches!(event, SearchEvent::Hit(_)), "{event:?}");
        last = Some(event);
    }
    assert!(matches!(
        last,
        Some(SearchEvent::Finished {
            cancelled: true,
            ..
        })
    ));
    assert_eq!(seen.stopped.load(Ordering::Relaxed), 1);
}

/// The next page goes on with the kept walk; once the plugin is off it is refused, not answered
/// without the condition.
#[tokio::test]
async fn pages_keep_the_condition() {
    let (_root, engine) = test_support::engine(FILES).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    let query = sized(FieldCompare::Greater, "0");
    let mut found = Vec::new();
    let mut cursor = None;
    loop {
        let command = request(&query, Some(1), cursor.take());
        let (hits, next, _) = page(engine.dispatch_mcp(command).await);
        found.extend(hits);
        match next {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    assert_eq!(names(&found), ["a.val", "b.val", "f.val", "secret.val"]);

    let first = engine.dispatch_mcp(request(&query, Some(1), None)).await;
    let (_, next, _) = page(first);
    seen.off.store(true, Ordering::Relaxed);
    engine.content_notes(&EngineEvent::PluginsChanged);
    let second = engine.dispatch_mcp(request(&query, Some(1), next)).await;
    assert_eq!(second.expect_err("off").code(), "search_field_unknown");
}

/// A kept walk holds no clone of the engine: the engine keeps the walk, so neither would ever go.
#[tokio::test]
async fn a_kept_page_does_not_hold_the_engine() {
    let (_root, engine) = test_support::engine(FILES).await;
    fake::attach(&engine, Duration::ZERO);
    let before = Arc::strong_count(&engine.inner);
    let query = sized(FieldCompare::Greater, "0");
    let (_, next, _) = page(engine.dispatch_mcp(request(&query, Some(1), None)).await);
    assert!(next.is_some(), "a page is kept");
    assert_eq!(Arc::strong_count(&engine.inner), before);
}

#[tokio::test]
async fn duplicates_are_looked_for_among_the_files_that_pass() {
    let entries = [
        ("a.val", "7"),
        ("b.val", "7"),
        ("c.val", "9"),
        ("d.txt", "7"),
    ];
    let (_root, engine): (_, Engine) = test_support::engine(&entries).await;
    fake::attach(&engine, Duration::ZERO);
    let command = Command::FindDuplicates(DuplicatesRequest {
        panel: None,
        paths: Vec::new(),
        query: sized(FieldCompare::Equal, "7"),
        duplicates: DuplicateQuery {
            size: true,
            ..DuplicateQuery::default()
        },
        limit: None,
        cursor: None,
    });
    let Ok(Outcome::DuplicateGroups { groups, .. }) = engine.dispatch_mcp(command).await else {
        panic!("groups");
    };
    assert_eq!(groups.len(), 1);
    let names: Vec<&str> = groups[0]
        .files
        .iter()
        .map(|file| file.entry.name.as_str())
        .collect();
    assert_eq!(names, ["a.val", "b.val"]);
}

/// A file a sync client keeps in the cloud alone is not fetched for a search.
#[cfg(windows)]
#[tokio::test]
async fn a_file_in_the_cloud_alone_is_not_read() {
    use std::{io::Write as _, os::windows::fs::OpenOptionsExt as _};

    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x1000;
    let (root, engine) = test_support::engine(&[("a.val", "7")]).await;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .attributes(FILE_ATTRIBUTE_OFFLINE)
        .open(root.path().join("cloud.val"))
        .expect("create");
    file.write_all(b"7").expect("write");
    drop(file);
    let seen = fake::attach(&engine, Duration::ZERO);
    let query = sized(FieldCompare::Equal, "7");
    let (hits, _, _) = page(engine.dispatch(request(&query, None, None)).await);
    assert_eq!(names(&hits), ["a.val"]);
    assert_eq!(asked(&seen), ["a.val"]);
}
