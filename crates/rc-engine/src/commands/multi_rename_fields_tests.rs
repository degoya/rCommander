//! Plugin fields in the masks (RC-130-02), read by the fake plugin of the columns
//! (`columns/content/fake.rs`): what a value becomes, what is missing or late, what `apply`
//! does when a value changed, and what an agent never learns.

use std::{fs, path::Path, sync::atomic::Ordering as Atomic, time::Duration};

use rc_ops::{JobSnapshot, JobState};
use rc_rename::{Change, Conflict, FieldValue, RenamePlan, RenameRule};

use super::{fraction, written};
use crate::{
    Command, Engine, EngineError, MultiRenameRequest, Outcome,
    columns::{ContentValue, content_fake as fake},
    test_support,
};

const FILES: &[(&str, &str)] = &[
    ("a.val", "7"),
    ("b.val", "slow 9"),
    ("c.val", "none"),
    ("d.txt", "7"),
    ("e.val", "text ../../x:y"),
];

fn request(names: &[&str], name_mask: &str) -> MultiRenameRequest {
    MultiRenameRequest {
        names: names.iter().map(|name| (*name).to_owned()).collect(),
        rule: RenameRule {
            name_mask: name_mask.to_owned(),
            ..RenameRule::default()
        },
        ..MultiRenameRequest::default()
    }
}

fn plan_of(outcome: Outcome) -> RenamePlan {
    match outcome {
        Outcome::RenamePreview { plan, .. } => plan,
        other => panic!("a preview, got {other:?}"),
    }
}

async fn preview(engine: &Engine, request: MultiRenameRequest) -> RenamePlan {
    let previewed = engine.dispatch(Command::MultiRenamePreview(request)).await;
    plan_of(previewed.expect("previews"))
}

/// The new name and the conflict of every entry.
fn lines(plan: &RenamePlan) -> Vec<(&str, Option<Conflict>)> {
    plan.items
        .iter()
        .map(|item| (item.new.as_str(), item.conflict))
        .collect()
}

/// `request` with the names its preview shows now, as the window hands it to `apply`.
async fn shown(engine: &Engine, request: MultiRenameRequest) -> MultiRenameRequest {
    let plan = preview(engine, request.clone()).await;
    MultiRenameRequest {
        expected: Some(plan.items.into_iter().map(|item| item.new).collect()),
        ..request
    }
}

async fn applied(engine: &Engine, request: MultiRenameRequest) -> Result<JobSnapshot, EngineError> {
    let outcome = engine.dispatch(Command::MultiRenameApply(request)).await?;
    let Outcome::RenameRun { job, .. } = outcome else {
        panic!("a rename run, got {outcome:?}");
    };
    let ended = tokio::time::timeout(Duration::from_secs(10), engine.ops().wait(job.id)).await;
    Ok(ended.expect("in time").expect("known"))
}

fn there(root: &Path, name: &str) -> bool {
    root.join(name).exists()
}

#[tokio::test]
async fn values_stand_in_the_names_and_a_missing_one_is_a_conflict() {
    let (_root, engine) = test_support::engine(FILES).await;
    fake::attach(&engine, Duration::ZERO);
    let names = ["a.val", "b.val", "c.val", "d.txt", "e.val"];
    let plan = preview(&engine, request(&names, "[C]_[=fake.size.px]")).await;
    let missing = Some(Conflict::FieldMissing);
    assert_eq!(
        lines(&plan),
        [
            ("1_7.val", None),
            ("2_9.val", None),
            ("c.val", missing),
            ("d.txt", missing),
            ("5_.._.._x_y.val", None),
        ]
    );
    assert_eq!(plan.items[2].change, Change::Unchanged);
}

#[tokio::test]
async fn a_rule_without_a_field_asks_no_plugin() {
    let (_root, engine) = test_support::engine(FILES).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    preview(&engine, request(&["a.val"], "[N]_[C]")).await;
    assert_eq!(seen.opened.load(Atomic::Relaxed), 0);
}

#[tokio::test]
async fn a_field_no_plugin_has_is_refused_before_a_file_is_read() {
    let (_root, engine) = test_support::engine(FILES).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    for mask in [
        "[=fake.size]_[=fake.width]",
        "[=other.size]",
        "[=fake.size.mm]",
    ] {
        let refused = engine
            .dispatch(Command::MultiRenamePreview(request(&["a.val"], mask)))
            .await
            .expect_err(mask);
        assert_eq!(refused.code(), "rename_mask_field_unknown", "{mask}");
    }
    assert!(seen.calls().is_empty());
}

#[tokio::test]
async fn what_is_not_read_in_time_is_pending_and_there_the_next_time() {
    let (root, engine) = test_support::engine_with_db(&[("a.val", "7"), ("b.val", "8")]).await;
    fake::attach(&engine, Duration::from_millis(400));
    let hurried = MultiRenameRequest {
        values_within: Some(20),
        ..request(&["a.val", "b.val"], "x[=fake.size]")
    };
    let plan = preview(&engine, hurried.clone()).await;
    let pending = Some(Conflict::FieldPending);
    assert_eq!(lines(&plan), [("a.val", pending), ("b.val", pending)]);
    assert_eq!(plan.pending_count(), 2);
    let refused = applied(&engine, hurried.clone()).await.expect_err("waits");
    assert_eq!(refused.code(), "rename_plan_conflicts");
    assert!(there(root.path(), "a.val"), "no name with a hole");

    let patient = MultiRenameRequest {
        values_within: None,
        ..hurried.clone()
    };
    let plan = preview(&engine, patient).await;
    assert_eq!(lines(&plan), [("x7.val", None), ("x8.val", None)]);
    let plan = preview(&engine, hurried).await;
    assert_eq!(plan.pending_count(), 0, "the values are kept");
}

#[tokio::test]
async fn a_slow_file_does_not_hold_up_the_quick_ones() {
    let (_root, engine) = test_support::engine(&[("a.val", "slow 1"), ("b.val", "2")]).await;
    let seen = fake::attach(&engine, Duration::ZERO);
    preview(&engine, request(&["a.val", "b.val"], "[=fake.size]")).await;
    let asked = [("a.val", false), ("b.val", false), ("a.val", true)];
    assert_eq!(
        seen.calls(),
        asked.map(|(name, slow)| (name.to_owned(), slow))
    );
}

#[tokio::test]
async fn apply_renames_to_the_names_shown_and_undo_brings_them_back() {
    let (root, engine) = test_support::engine_with_db(FILES).await;
    fake::attach(&engine, Duration::ZERO);
    let shown = shown(&engine, request(&["a.val", "e.val"], "[=fake.size]")).await;
    let done = applied(&engine, shown).await.expect("runs");
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert!(there(root.path(), "7.val") && there(root.path(), ".._.._x_y.val"));
    let undone = engine.dispatch(Command::MultiRenameUndo).await;
    let Ok(Outcome::RenameRun { job, .. }) = undone else {
        panic!("an undo, got {undone:?}");
    };
    engine.ops().wait(job.id).await.expect("known");
    assert!(there(root.path(), "a.val") && there(root.path(), "e.val"));
}

#[tokio::test]
async fn a_value_that_changed_since_the_preview_renames_nothing() {
    let (root, engine) = test_support::engine_with_db(FILES).await;
    fake::attach(&engine, Duration::ZERO);
    let shown = shown(&engine, request(&["a.val"], "[=fake.size]")).await;
    fs::write(root.path().join("a.val"), "12345").expect("write");
    let refused = applied(&engine, shown).await.expect_err("another name");
    assert_eq!(refused.code(), "rename_preview_outdated");
    assert!(there(root.path(), "a.val"));
    assert!(!there(root.path(), "12345.val") && !there(root.path(), "7.val"));
}

/// A file the read guard keeps from MCP has no value for an agent: the same answer as a file
/// without one, and nothing of the value in it.
#[tokio::test]
async fn an_agent_gets_no_value_of_a_refused_file() {
    fn refuses_secret(path: &Path) -> Option<&'static str> {
        path.ends_with("secret.val").then_some("credentials")
    }
    let files = [("secret.val", "424242"), ("empty.val", "none")];
    let (root, engine) = test_support::engine_with_db(&files).await;
    assert!(engine.attach_read_judge(refuses_secret));
    let seen = fake::attach(&engine, Duration::ZERO);
    let asked = request(&["secret.val", "empty.val"], "x[=fake.size]");
    let answer = engine
        .dispatch_mcp(Command::MultiRenamePreview(asked.clone()))
        .await
        .expect("previews");
    let text = serde_json::to_string(&answer).expect("serializes");
    assert!(!text.contains("424242"), "{text}");
    let plan = plan_of(answer);
    assert_eq!(plan.items[0].conflict, Some(Conflict::FieldMissing));
    assert_eq!(plan.items[0].conflict, plan.items[1].conflict);
    assert!(seen.calls().iter().all(|(name, _)| name != "secret.val"));
    let refused = engine
        .dispatch_mcp(Command::MultiRenameApply(asked))
        .await
        .expect_err("a conflict");
    assert_eq!(refused.code(), "rename_plan_conflicts");
    assert!(!refused.to_string().contains("424242"));
    assert!(there(root.path(), "secret.val"));
}

#[tokio::test]
async fn a_preset_keeps_the_placeholder_with_or_without_its_plugin() {
    let (_root, engine) = test_support::engine_with_db(&[]).await;
    let rule = request(&[], "[=gone.width.px]").rule;
    let saved = engine
        .dispatch(Command::MultiRenamePresetSave {
            name: "Sizes".to_owned(),
            rule: rule.clone(),
        })
        .await;
    assert!(saved.is_ok(), "{saved:?}");
    let listed = engine.dispatch(Command::MultiRenamePresetList).await;
    let Ok(Outcome::RenamePresets { presets, .. }) = listed else {
        panic!("the presets, got {listed:?}");
    };
    assert_eq!(presets[0].rule, rule);
}

#[tokio::test]
async fn every_kind_of_value_is_written_for_a_name() {
    let (_root, engine) = test_support::engine(&[]).await;
    fake::attach(&engine, Duration::ZERO);
    let catalogue = engine.content_plugins().await;
    let name = |value| written(&catalogue, &fake::field(), value);
    let text = |text: &str| FieldValue::Text(text.to_owned());
    assert_eq!(name(Some(ContentValue::Integer(-3))), text("-3"));
    assert_eq!(name(Some(ContentValue::Float(8.2944))), text("8.294"));
    assert_eq!(
        name(Some(ContentValue::Date("2025-11-19".to_owned()))),
        text("2025-11-19")
    );
    assert_eq!(
        name(Some(ContentValue::Time("10:05:00".to_owned()))),
        text("10.05.00")
    );
    assert_eq!(name(Some(ContentValue::Boolean(true))), text("yes"));
    assert_eq!(
        name(Some(ContentValue::Choice(9))),
        FieldValue::Missing,
        "no such choice"
    );
    assert_eq!(name(None), FieldValue::Missing);
    let FieldValue::Text(at) = name(Some(ContentValue::Datetime(
        "2025-06-15T12:30:45+00:00".to_owned(),
    ))) else {
        panic!("an instant");
    };
    // Local time: the minutes may differ by the zone, the form does not.
    assert_eq!(at.len(), "2025-06-15 12.30.45".len(), "{at}");
    assert!(at.starts_with("2025-06-1") && at.ends_with(".45"), "{at}");
    for (number, written) in [(2.0, "2"), (0.5, "0.5"), (-0.0001, "0"), (100.0, "100")] {
        assert_eq!(fraction(number), written);
    }
}
