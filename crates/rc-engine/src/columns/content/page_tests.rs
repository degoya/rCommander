//! A page of a listing with a plugin's field, read by a fake plugin (`fake.rs`).

use std::path::Path;

use super::*;
use crate::{
    Command, Outcome, PanelId, SortKey,
    columns::content::fake::{self, field, key, until},
    test_support,
};

fn number(value: i64) -> ListedValue {
    ListedValue::Known(Some(Value::Integer(value)))
}

const NOTHING: ListedValue = ListedValue::Known(None);

fn secret(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_str()?;
    name.starts_with("secret").then_some("a test secret")
}

/// What an agent's `list_dir` lists of the left panel's folder.
async fn listed(engine: &Engine) -> (VfsPath, Vec<Entry>) {
    let command = Command::ListDir {
        panel: Some(PanelId::Left),
        path: None,
    };
    let outcome = engine.dispatch_mcp(command).await.expect("lists");
    let Outcome::Listing { path, entries } = outcome else {
        panic!("a listing, got {outcome:?}");
    };
    (path, entries)
}

/// Each entry's value of the fake's field, by name.
async fn values(engine: &Engine) -> Vec<(String, ListedValue)> {
    let (folder, entries) = listed(engine).await;
    let read = engine
        .listed_fields(&folder, &entries, &[field()], &CancellationToken::new())
        .await
        .expect("read");
    let first = read.into_iter().map(|mut row| row.remove(0));
    entries
        .into_iter()
        .map(|entry| entry.name)
        .zip(first)
        .collect()
}

fn of(name: &str, value: ListedValue) -> (String, ListedValue) {
    (name.to_owned(), value)
}

/// An agent's `panel_sort` by the fake's field, waited for.
async fn sort(engine: &Engine) {
    let command = Command::Sort {
        panel: Some(PanelId::Left),
        key: key(),
        descending: Some(true),
    };
    engine.dispatch_mcp(command).await.expect("sorts");
    sorted(engine).await;
}

async fn sorted(engine: &Engine) {
    until("the sort", || {
        let state = engine.state();
        let panel = state.panel(PanelId::Left);
        matches!(panel.sort.key, SortKey::Plugin(_)) && !panel.snapshot(PanelId::Left, true).sorting
    })
    .await;
}

async fn names(engine: &Engine) -> Vec<String> {
    let (_, entries) = listed(engine).await;
    entries.into_iter().map(|entry| entry.name).collect()
}

#[tokio::test]
async fn a_page_has_what_the_files_answer_at_once() {
    let (_root, engine) = test_support::engine(&[
        ("a.val", "10"),
        ("b.val", "slow 9"),
        ("c.val", "none"),
        ("d.txt", "7"),
        ("sub/", ""),
    ])
    .await;
    let seen = fake::attach(&engine, Duration::ZERO);
    let expected = [
        of("sub", NOTHING),
        of("a.val", number(10)),
        of("b.val", ListedValue::Pending),
        of("c.val", NOTHING),
        of("d.txt", NOTHING),
    ];
    assert_eq!(values(&engine).await, expected);
    assert!(
        seen.calls().iter().all(|(_, slow)| !slow),
        "no slow pass: {:?}",
        seen.calls()
    );
    // Sorting by the field reads the slow ones; the page has them from then on.
    sort(&engine).await;
    let found = values(&engine).await;
    assert_eq!(found[2], of("b.val", number(9)));
}

#[tokio::test]
async fn a_cancelled_call_stops_the_plugin() {
    let (_root, engine) = test_support::engine(&[("a.val", "10")]).await;
    let seen = fake::attach(&engine, Duration::from_secs(60));
    let (folder, entries) = listed(&engine).await;
    let cancel = CancellationToken::new();
    let fields = [field()];
    let stopping = async {
        until("the first call", || !seen.calls().is_empty()).await;
        cancel.cancel();
    };
    let (read, ()) = tokio::join!(
        engine.listed_fields(&folder, &entries, &fields, &cancel),
        stopping
    );
    assert_eq!(read.expect_err("stopped").code(), "cancelled");
}

/// A refused file answers as one without a value, and its value moves nothing: two folders that
/// differ only in the refused files' contents are one and the same to an agent, read, sorted and
/// listed.
#[tokio::test]
async fn a_refused_file_has_no_value_and_no_place_by_it() {
    let mut told = Vec::new();
    for (first, second) in [("1", "999"), ("999", "1"), ("none", "slow 5")] {
        let (_root, engine) = test_support::engine(&[
            ("a.val", "5"),
            ("m.val", "50"),
            ("none.val", "none"),
            ("secret1.val", first),
            ("secret2.val", second),
        ])
        .await;
        assert!(engine.attach_read_judge(secret));
        let seen = fake::attach(&engine, Duration::ZERO);
        let read = values(&engine).await;
        assert_eq!(read[3], of("secret1.val", NOTHING));
        assert_eq!(read[4], of("secret2.val", NOTHING));
        assert_eq!(read[2], of("none.val", NOTHING), "as a file without one");
        sort(&engine).await;
        let order = names(&engine).await;
        let expected = ["m.val", "a.val", "none.val", "secret1.val", "secret2.val"];
        assert_eq!(order, expected, "last, by name");
        assert!(
            seen.calls()
                .iter()
                .all(|(name, _)| !name.starts_with("secret"))
        );
        told.push((read, order));
    }
    assert_eq!(told[0], told[1]);
    assert_eq!(told[0], told[2]);
}

/// The window sorted before MCP was there and read every file: the agent sees neither the values
/// nor that order.
#[tokio::test]
async fn what_was_read_before_the_judge_is_let_go() {
    let (_root, engine) =
        test_support::engine(&[("a.val", "50"), ("m.val", "5"), ("secret.val", "999")]).await;
    fake::attach(&engine, Duration::ZERO);
    sort(&engine).await;
    let told = ["secret.val", "a.val", "m.val"];
    assert_eq!(names(&engine).await, told);
    assert!(engine.attach_read_judge(secret));
    // By name, from the end, until the files were asked again.
    assert_ne!(names(&engine).await, told);
    sorted(&engine).await;
    assert_eq!(names(&engine).await, ["a.val", "m.val", "secret.val"]);
    let read = values(&engine).await;
    assert_eq!(read[2], of("secret.val", NOTHING));
}
