//! `ops_delete` out of a duplicate result (RC-130-53): refused with `last_copies` though the
//! person said yes, until the call says `delete_last_copies` - which the question shows.

use std::{fs, path::Path, time::Duration};

use rc_engine::{CommandClass, McpAnswer, PanelId};
use serde_json::{Value, json};

use crate::test_support::{Built, Fixture, call, call_confirmed, person};
use crate::tools::class_of;

/// `root/` with `a.txt` and `sub/a.txt`, copies of each other.
fn files() -> Fixture {
    let fixture = Fixture::new();
    fs::create_dir(fixture.root().join("sub")).expect("mkdir");
    fs::write(fixture.root().join("a.txt"), "same").expect("write");
    fs::write(fixture.root().join("sub/a.txt"), "same").expect("write");
    fixture
}

fn both(root: &Path) -> Value {
    json!([
        root.join("a.txt").display().to_string(),
        root.join("sub").join("a.txt").display().to_string(),
    ])
}

/// Feeds the group into the left panel; `seen` as the call gives it.
async fn feed(built: &Built, seen: Value) -> Value {
    let client = built.client().await;
    let fed = call(
        &client,
        "panel_feed_paths",
        json!({ "panel": "left", "paths": both(built.root.path()), "groups": [0, 0], "seen": seen }),
    )
    .await;
    for _ in 0..500 {
        let state = built.engine.panel(PanelId::Left);
        if state.flat.as_ref().is_none_or(|flat| !flat.loading) {
            return fed;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the flat view did not finish");
}

#[tokio::test]
async fn the_last_copies_go_only_with_the_flag() {
    let built = files().with_codes().build().await;
    feed(&built, json!([])).await;
    let client = built.client().await;
    let mut args = json!({ "sources": both(built.root.path()), "permanent": true });
    // Also when the call names the panel that shows no result.
    for panel in ["left", "right"] {
        args["panel"] = json!(panel);
        let refused = call_confirmed(&client, "ops_delete", args.clone()).await;
        assert_eq!(refused["code"], "last_copies", "{refused}");
    }
    assert!(built.engine.ops().jobs().is_empty(), "nothing submitted");

    args["delete_last_copies"] = json!(true);
    let asked = call(&client, "ops_delete", args.clone()).await;
    assert_eq!(asked["confirmation_required"], true, "{asked}");
    let shown = asked["arguments"].as_array().expect("arguments");
    assert!(
        shown.contains(&json!({ "name": "delete_last_copies", "value": "true" })),
        "{asked}"
    );
    args["confirmation"] = asked["confirmation"].clone();
    let queued = call(&client, "ops_delete", args).await;
    assert!(queued.get("code").is_none(), "{queued}");
    for job in built.engine.ops().jobs() {
        let done = built.engine.ops().wait(job.id);
        tokio::time::timeout(Duration::from_secs(20), done)
            .await
            .expect("in time")
            .expect("known");
    }
    assert!(!built.root.path().join("sub").join("a.txt").exists());
}

/// The search's own size and time decide, not what the panel found when it was fed.
#[tokio::test]
async fn a_copy_other_than_the_search_saw_does_not_count() {
    let built = files().with_codes().build().await;
    let found = json!([{ "size": 4, "modified_unix": 7 }, { "size": 4, "modified_unix": 7 }]);
    feed(&built, found).await;
    let client = built.client().await;
    let args = json!({ "panel": "left", "sources": ["a.txt"], "permanent": true });
    let refused = call_confirmed(&client, "ops_delete", args).await;
    assert_eq!(refused["code"], "last_copies", "{refused}");
    assert!(built.root.path().join("a.txt").exists());
}

/// With a window the person is asked whatever the flag says, and a no deletes nothing.
#[tokio::test]
async fn the_flag_does_not_pass_the_person_by() {
    let mut built = files().build().await;
    built.context.answer_within(Duration::from_secs(30));
    built.engine.attach_window();
    feed(&built, json!([])).await;
    let client = built.client().await;
    let answer = person(&built.engine, McpAnswer::Deny, async {});
    let args = json!({
        "sources": both(built.root.path()), "permanent": true, "delete_last_copies": true,
    });
    let refused = call(&client, "ops_delete", args).await;
    let question = answer.await.expect("asked");
    assert_eq!(question.class, CommandClass::Destructive);
    assert!(question.session.is_none(), "never allowed for a session");
    assert!(
        question
            .arguments
            .iter()
            .any(|shown| shown.name == "delete_last_copies" && shown.value == "true"),
        "{question:?}"
    );
    assert!(refused.get("code").is_some(), "{refused}");
    assert!(built.root.path().join("a.txt").exists());
}

#[tokio::test]
async fn a_misspelled_flag_is_refused() {
    let built = files().with_codes().build().await;
    let client = built.client().await;
    let args = json!({ "sources": ["a.txt"], "delete_last_copy": true });
    let refused = call(&client, "ops_delete", args).await;
    assert_eq!(refused["code"], "invalid_params", "{refused}");
    let seen = feed(&built, json!([{ "bytes": 4 }, { "bytes": 4 }])).await;
    assert_eq!(seen["code"], "invalid_params", "{seen}");
}

#[test]
fn the_flag_keeps_the_class() {
    let args = json!({ "sources": ["a.txt"], "delete_last_copies": true });
    let args = args.as_object().cloned().expect("object");
    assert_eq!(
        class_of("ops_delete", Some(&args), CommandClass::Destructive),
        CommandClass::Destructive
    );
}
