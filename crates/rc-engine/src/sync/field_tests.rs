//! Pairs compared by a plugin's field, read by a fake plugin (`columns/content/fake.rs`): `*.val`
//! whose text is its value.

use std::{collections::BTreeMap, fs, time::Duration};

use tempfile::TempDir;

use super::*;
use crate::{
    columns::content_fake::{self as fake, field},
    sync::{SyncOptions, SyncPlan},
    test_support,
};

const MODES: [SyncMode; 5] = [
    SyncMode::Both,
    SyncMode::LeftToRight,
    SyncMode::RightToLeft,
    SyncMode::MirrorToRight,
    SyncMode::MirrorToLeft,
];

/// `name`, the left and the right text, and the seconds the left one is newer.
type Pair = (&'static str, &'static str, &'static str, u64);

fn write(root: &TempDir, side: &str, name: &str, text: &str, secs: u64) {
    let path = root.path().join(side).join(name);
    fs::create_dir_all(path.parent().expect("a folder")).expect("mkdir");
    fs::write(&path, text).expect("write");
    let file = fs::File::options().write(true).open(&path).expect("open");
    file.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + secs))
        .expect("time");
}

/// The panels on `left/` and `right/` with `pairs`, and the fake plugin.
async fn engine(pairs: &[Pair]) -> (TempDir, Engine, Arc<fake::Seen>) {
    let root = test_support::tree(&[("left/", ""), ("right/", "")]);
    for (name, left, right, newer) in pairs {
        write(&root, "left", name, left, *newer);
        write(&root, "right", name, right, 0);
    }
    let engine = test_support::open(&root.path().join("left"), &root.path().join("right")).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    (root, engine, seen)
}

async fn compared(root: &TempDir, engine: &Engine, options: &SyncOptions) -> SyncPlan {
    let left = VfsPath::local(root.path().join("left"));
    let right = VfsPath::local(root.path().join("right"));
    engine
        .plan_sync(&left, &right, options, &CancellationToken::new())
        .await
        .expect("plans")
}

fn by_field(mode: SyncMode) -> SyncOptions {
    SyncOptions {
        mode,
        by_field: Some(field()),
        ..SyncOptions::default()
    }
}

/// Every file's state and verdict, by its path with `/`.
fn verdicts(plan: &SyncPlan) -> BTreeMap<String, (PairState, Option<FieldVerdict>)> {
    plan.rows
        .iter()
        .map(|row| {
            let path = row.path.to_string_lossy().replace('\\', "/");
            (path, (row.state, row.field))
        })
        .collect()
}

#[tokio::test]
async fn equal_values_are_equal_files_whatever_size_and_time_say() {
    let (root, engine, _seen) = engine(&[
        ("same.val", "7", "007", 100),
        ("other.val", "7", "8", 100),
        ("resized.val", "7", "10", 0),
        ("sub/same.val", "5", "05", 100),
    ])
    .await;
    let plan = compared(&root, &engine, &by_field(SyncMode::Both)).await;
    let found = verdicts(&plan);
    assert_eq!(
        found["same.val"],
        (PairState::Equal, Some(FieldVerdict::Equal))
    );
    assert_eq!(
        found["other.val"],
        (PairState::LeftNewer, Some(FieldVerdict::Different))
    );
    assert_eq!(
        found["resized.val"],
        (PairState::Different, Some(FieldVerdict::Different))
    );
    assert_eq!(
        found["sub/same.val"],
        (PairState::Equal, Some(FieldVerdict::Equal))
    );
    assert_eq!(found["sub"], (PairState::Equal, None), "a folder has none");
    assert_eq!(plan.summary().not_by_field, 0);
}

#[tokio::test]
async fn without_the_option_no_plugin_is_asked() {
    let (root, engine, seen) = engine(&[("a.val", "7", "007", 100)]).await;
    assert_eq!(SyncOptions::default().by_field, None);
    let plan = compared(&root, &engine, &SyncOptions::default()).await;
    assert_eq!(verdicts(&plan)["a.val"], (PairState::LeftNewer, None));
    assert!(seen.calls().is_empty());
}

/// No value, a failed answer, a plugin that crashes, a file no plugin claims, on one side or on
/// both: each is judged as without the field, marked and counted, never equal by it.
#[tokio::test]
async fn a_pair_the_field_says_nothing_about_is_judged_without_it_and_says_so() {
    let pairs: &[Pair] = &[
        ("both_none.val", "none", "none", 100),
        ("broken.val", "broken", "broken", 100),
        ("crash.val", "crash", "crash", 100),
        ("left_none.val", "none", "0007", 0),
        ("right_none.val", "7", "none", 100),
        ("unclaimed.txt", "7", "7", 100),
        ("unclaimed_same.txt", "7", "7", 0),
    ];
    let (root, engine, _seen) = engine(pairs).await;
    for mode in MODES {
        let with = compared(&root, &engine, &by_field(mode)).await;
        let options = SyncOptions {
            mode,
            ..SyncOptions::default()
        };
        let without = compared(&root, &engine, &options).await;
        assert_eq!(with.rows.len(), pairs.len());
        for (row, before) in with.rows.iter().zip(&without.rows) {
            assert_eq!(row.path, before.path);
            assert_eq!(row.field, Some(FieldVerdict::NotComparable), "{row:?}");
            assert_eq!(
                (row.state, row.action),
                (before.state, before.action),
                "{row:?}"
            );
        }
        assert_eq!(with.summary().not_by_field, pairs.len() as u64);
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_is_not_followed_for_its_value() {
    let (root, engine, seen) = engine(&[("a.val", "7", "7", 0)]).await;
    let link = root.path().join("left/a.val");
    fs::remove_file(&link).expect("removed");
    std::os::unix::fs::symlink(root.path().join("right/a.val"), &link).expect("link");
    let plan = compared(&root, &engine, &by_field(SyncMode::Both)).await;
    assert_eq!(
        verdicts(&plan)["a.val"].1,
        Some(FieldVerdict::NotComparable)
    );
    assert!(seen.calls().is_empty());
}

/// Whatever the field says, no mode proposes an action the comparison without it does not.
#[tokio::test]
async fn the_field_adds_no_action_in_any_mode() {
    let (root, engine, _seen) = engine(&[
        ("equal.val", "7", "7", 0),
        ("field_only.val", "7", "8", 0),
        ("newer.val", "7", "8", 100),
        ("newer_same.val", "7", "7", 100),
        ("resized.val", "7", "10", 0),
        ("none.val", "none", "7", 100),
        ("crash.val", "crash", "7", 0),
    ])
    .await;
    write(&root, "left", "only_left.val", "1", 0);
    write(&root, "right", "only_right.val", "1", 0);
    for mode in MODES {
        let with = compared(&root, &engine, &by_field(mode)).await;
        let options = SyncOptions {
            mode,
            ..SyncOptions::default()
        };
        let without = compared(&root, &engine, &options).await;
        for (row, before) in with.rows.iter().zip(&without.rows) {
            assert_eq!(row.path, before.path);
            assert!(
                row.action == SyncAction::None || row.action == before.action,
                "{mode:?}: {row:?} beside {before:?}"
            );
            assert_eq!(
                row.action,
                row.proposed(mode),
                "the window proposes the same"
            );
        }
        assert_eq!(
            verdicts(&with)["field_only.val"],
            (PairState::Different, Some(FieldVerdict::OnlyDifference))
        );
        assert_eq!(with.summary().only_by_field, 1);
    }
}

#[tokio::test]
async fn a_guarded_file_has_no_value_even_one_read_before() {
    fn secret(path: &Path) -> Option<&'static str> {
        path.ends_with("secret.val").then_some("a test secret")
    }
    let (root, engine, seen) =
        engine(&[("a.val", "7", "7", 100), ("secret.val", "7", "7", 100)]).await;
    // The window read both before MCP was there.
    let plan = compared(&root, &engine, &by_field(SyncMode::Both)).await;
    assert_eq!(verdicts(&plan)["secret.val"].1, Some(FieldVerdict::Equal));
    let calls = seen.calls().len();
    assert!(engine.attach_read_judge(secret));
    let request = crate::sync::DirCompareRequest {
        options: by_field(SyncMode::Both),
        show: crate::sync::RowFilter::All,
        ..crate::sync::DirCompareRequest::default()
    };
    let outcome = engine
        .dispatch_mcp(crate::Command::CompareDirs(request))
        .await
        .expect("compares");
    let crate::Outcome::DirComparison(comparison) = outcome else {
        panic!("a comparison, got {outcome:?}");
    };
    let of = |name: &str| {
        let row = comparison
            .rows
            .iter()
            .find(|row| row.row.path == Path::new(name));
        row.map(|row| (row.row.state, row.row.field))
            .expect("a row")
    };
    assert_eq!(
        of("secret.val"),
        (PairState::LeftNewer, Some(FieldVerdict::NotComparable))
    );
    assert_eq!(of("a.val"), (PairState::Equal, Some(FieldVerdict::Equal)));
    let asked = &seen.calls()[calls..];
    assert!(
        asked.iter().all(|(name, _)| name != "secret.val"),
        "{asked:?}"
    );
}

#[tokio::test]
async fn a_cancelled_comparison_stops_the_plugin() {
    let root = test_support::tree(&[("left/a.val", "7"), ("right/a.val", "7")]);
    let engine = test_support::open(&root.path().join("left"), &root.path().join("right")).await;
    let seen = fake::attach(&engine, Duration::from_secs(60));
    let cancel = CancellationToken::new();
    let (left, right) = (
        VfsPath::local(root.path().join("left")),
        VfsPath::local(root.path().join("right")),
    );
    let options = by_field(SyncMode::Both);
    let stopping = async {
        fake::until("the first call", || !seen.calls().is_empty()).await;
        cancel.cancel();
    };
    let (planned, ()) = tokio::join!(engine.plan_sync(&left, &right, &options, &cancel), stopping);
    assert_eq!(planned.expect_err("stopped").code(), "cancelled");
}

#[test]
fn values_are_the_same_only_when_that_is_certain() {
    use ContentValue as V;
    let at = |text: &str| V::Datetime(text.to_owned());
    assert_eq!(same_value(&V::Integer(7), &V::Integer(7)), Some(true));
    assert_eq!(same_value(&V::Integer(7), &V::Integer(8)), Some(false));
    assert_eq!(same_value(&V::Integer(7), &V::Float(7.0)), None);
    assert_eq!(
        same_value(
            &at("2025-11-19T10:00:00+00:00"),
            &at("2025-11-19T10:00:00.000+00:00")
        ),
        Some(true)
    );
    let long = "x".repeat(MAX_TEXT_CHARS);
    let whole = V::Text(long.clone());
    let cut = V::Text(format!("{long}\u{2026}"));
    assert_eq!(same_value(&whole, &whole), Some(true));
    assert_eq!(same_value(&cut, &cut), None, "the rest may differ");
    assert_eq!(same_value(&cut, &whole), Some(false));
}
