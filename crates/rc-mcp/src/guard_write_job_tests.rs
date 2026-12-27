//! The write guard while a job runs: what a queued job writes is judged when it writes it, not
//! only when the call is made (RC-120-40).

use std::{fs, path::Path, time::Duration};

use rc_engine::{JobSnapshot, JobState, RenamedAs, VfsPath};
use serde_json::{Value, json};

use crate::McpContext;
use crate::test_support::{Built, Fixture, call};

/// Waits for the job `answer` queued.
async fn finished(context: &McpContext, answer: &Value) -> JobSnapshot {
    let id = answer["id"]
        .as_u64()
        .unwrap_or_else(|| panic!("a job: {answer}"));
    tokio::time::timeout(Duration::from_secs(10), context.engine().ops().wait(id))
        .await
        .expect("in time")
        .expect("known")
}

/// The tools' jobs wait in the default list from now on: by default they start at once, which a
/// paused list does not hold.
async fn in_the_queue(built: &Built) {
    built
        .context
        .db
        .set("queue.tools_at_once", &false)
        .await
        .expect("set");
}

/// The archive is another one when the held job starts: its protected entry is refused, the
/// others are unpacked.
#[tokio::test]
async fn an_archive_exchanged_while_the_job_waits_is_judged_again() {
    let fixture = Fixture::new();
    let at = |rel: &str| fixture.root().join(rel);
    for dir in ["plain", "other/.git/hooks", "out"] {
        fs::create_dir_all(at(dir)).expect("mkdir");
    }
    fs::write(at("plain/a.txt"), b"a").expect("write");
    fs::write(at("other/b.txt"), b"b").expect("write");
    fs::write(at("other/.git/hooks/pre-commit"), b"h").expect("write");
    let built = fixture.build().await;
    let client = built.client().await;
    for (sources, target) in [("plain", "a.zip"), ("other", "b.zip")] {
        let packed = call(
            &client,
            "archives_pack",
            json!({ "sources": [sources], "target": target }),
        )
        .await;
        let done = finished(&built.context, &packed).await;
        assert_eq!(done.state, JobState::Completed);
    }
    let at = |rel: &str| built.root.path().join(rel);
    let refused = json!({ "archives": ["b.zip"], "target": "out" });
    let refused = call(&client, "archives_extract", refused).await;
    assert_eq!(refused["code"], "protected_target", "{refused}");

    in_the_queue(&built).await;
    built.engine.ops().pause_list(0).expect("the default list");
    let queued = json!({ "archives": ["a.zip"], "target": "out" });
    let queued = call(&client, "archives_extract", queued).await;
    assert_eq!(queued["state"], "queued", "held: {queued}");
    fs::rename(at("b.zip"), at("a.zip")).expect("exchanged");
    built.engine.ops().start_list(0).expect("started");

    let done = finished(&built.context, &queued).await;
    assert!(at("out/other/b.txt").is_file(), "{done:?}");
    assert!(
        !at("out/other/.git/hooks/pre-commit").exists(),
        "a protected entry was written: {done:?}"
    );
    // The folder and the file in it.
    let codes: Vec<_> = done.failures.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(codes, ["protected_target"; 2], "{done:?}");
}

/// A folder that gets a protected entry while its copy or move waits: that entry stays where it
/// is, the rest arrives.
#[tokio::test]
async fn a_folder_changed_while_its_job_waits_is_judged_again() {
    let built = Fixture::new().build().await;
    let client = built.client().await;
    let at = |rel: &str| built.root.path().join(rel);
    fs::create_dir_all(at("out")).expect("mkdir");
    for tool in ["ops_copy", "ops_move"] {
        fs::create_dir_all(at(tool)).expect("mkdir");
        fs::write(at(tool).join("a.txt"), b"a").expect("write");
        built.engine.ops().pause_list(0).expect("the default list");
        let queued = json!({ "sources": [tool], "target": "out" });
        let queued = call(&client, tool, queued).await;
        fs::create_dir_all(at(tool).join(".git/hooks")).expect("mkdir");
        fs::write(at(tool).join(".git/hooks/pre-commit"), b"h").expect("write");
        built.engine.ops().start_list(0).expect("started");

        let done = finished(&built.context, &queued).await;
        assert!(at("out").join(tool).join("a.txt").is_file(), "{done:?}");
        assert!(
            !at("out").join(tool).join(".git/hooks/pre-commit").exists(),
            "{tool}: a protected entry was written: {done:?}"
        );
        assert!(
            at(tool).join(".git/hooks/pre-commit").is_file(),
            "{tool}: the source is gone: {done:?}"
        );
        assert!(
            done.failures.iter().any(|f| f.code == "protected_target"),
            "{done:?}"
        );
    }
}

/// A folder that gets a file of a protected name while its copy or move waits (RC-130-21): that
/// file stays where it is, the others arrive.
#[tokio::test]
async fn a_file_that_came_while_its_job_waited_is_judged_again() {
    let built = Fixture::new().build().await;
    let client = built.client().await;
    let at = |rel: &str| built.root.path().join(rel);
    fs::create_dir_all(at("out")).expect("mkdir");
    for tool in ["ops_copy", "ops_move"] {
        fs::create_dir_all(at(tool)).expect("mkdir");
        fs::write(at(tool).join("a.txt"), b"a").expect("write");
        built.engine.ops().pause_list(0).expect("the default list");
        let queued = json!({ "sources": [tool], "target": "out" });
        let queued = call(&client, tool, queued).await;
        fs::write(at(tool).join(".gitconfig"), b"g").expect("write");
        built.engine.ops().start_list(0).expect("started");

        let done = finished(&built.context, &queued).await;
        let out = at("out").join(tool);
        assert!(out.join("a.txt").is_file(), "{done:?}");
        assert!(!out.join(".gitconfig").exists(), "{tool}: {done:?}");
        assert!(at(tool).join(".gitconfig").is_file(), "{tool}: {done:?}");
        let codes: Vec<_> = done.failures.iter().map(|f| f.code.as_str()).collect();
        assert_eq!(codes, ["protected_target"], "{done:?}");
    }
}

/// The multi-rename of `names` to `new_names` as it ended, with `change` made while it waited.
async fn renamed_after(
    names: Value,
    new_names: Value,
    change: impl FnOnce(&Path),
) -> (Built, JobSnapshot) {
    let fixture = Fixture::new();
    for dir in ["repo/.git/hooks", "plain", "prepared"] {
        fs::create_dir_all(fixture.root().join(dir)).expect("mkdir");
    }
    fs::write(fixture.root().join("repo/.git/hooks/pre-commit"), b"h").expect("write");
    fs::write(fixture.root().join("prepared/a.txt"), b"a").expect("write");
    let built = fixture.build().await;
    in_the_queue(&built).await;
    let client = built.client().await;
    built.engine.ops().pause_list(0).expect("the default list");
    let renamed = json!({ "names": names, "new_names": new_names });
    // The call waits for its job, which is held meanwhile.
    let act = async {
        while built.engine.ops().jobs().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        change(built.root.path());
        built.engine.ops().start_list(0).expect("started");
    };
    let (answer, ()) = tokio::join!(call(&client, "multi_rename_apply", renamed), act);
    let done = finished(&built.context, &answer["job"]).await;
    (built, done)
}

/// A folder that gets a protected entry while its multi-rename waits keeps its name.
#[tokio::test]
async fn a_folder_changed_while_its_rename_waits_is_judged_again() {
    let (built, done) = renamed_after(json!(["prepared"]), json!([".git"]), |root| {
        fs::create_dir_all(root.join("prepared/hooks")).expect("mkdir");
        fs::write(root.join("prepared/hooks/pre-commit"), b"h").expect("write");
    })
    .await;
    let root = built.root.path();
    assert!(
        !root.join(".git").exists(),
        "renamed all the same: {done:?}"
    );
    assert!(root.join("prepared/hooks/pre-commit").is_file(), "{done:?}");
    assert_eq!(done.state, JobState::Failed);
    let codes: Vec<_> = done.failures.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(codes, ["protected_target"], "{done:?}");
}

/// Two folders swapped through a temporary name, one with a Git repository in it: nothing below
/// them becomes protected that was not, so the job renames them.
#[tokio::test]
async fn a_swap_of_folders_passes_the_judge_of_its_job() {
    let (built, done) =
        renamed_after(json!(["repo", "plain"]), json!(["plain", "repo"]), |_| {}).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert!(
        built
            .root
            .path()
            .join("plain/.git/hooks/pre-commit")
            .is_file()
    );
}

/// A folder with a Git repository's name in another case goes back to it from a temporary name:
/// what it holds was protected before. One that had another name first does not.
#[tokio::test]
async fn a_temporary_name_does_not_hide_the_first_one() {
    let built = Fixture::new().build().await;
    let hooks = built.root.path().join(".rc-rename-1/hooks");
    fs::create_dir_all(&hooks).expect("mkdir");
    fs::write(hooks.join("pre-commit"), b"h").expect("write");
    let dir = VfsPath::local(built.root.path());
    let guard = super::job_renames(&built.context.db, &[]);
    for (was, refused) in [(".Git", false), ("prepared", true)] {
        let step = RenamedAs {
            now: ".rc-rename-1",
            was,
            to: ".git",
        };
        assert_eq!(guard.refuses(&dir, step).await.is_some(), refused, "{was}");
    }
}

/// RC-130-21: a list saved through MCP and loaded at the next start, with no MCP server there:
/// its jobs keep to the protected places and files; a plain copy arrives.
#[tokio::test]
async fn a_list_restored_at_the_start_keeps_its_guards() {
    let fixture = Fixture::new();
    let at = |rel: &str| fixture.root().join(rel);
    for dir in [".ssh", "out"] {
        fs::create_dir_all(at(dir)).expect("mkdir");
    }
    fs::write(at(".ssh/id_rsa"), b"key").expect("write");
    fs::write(at("a.txt"), b"a").expect("write");
    fs::write(at("b.txt"), b"b").expect("write");
    let built = fixture.build().await;
    let client = built.client().await;
    built.engine.ops().pause_list(0).expect("the default list");
    let mut jobs = Vec::new();
    for (source, target) in [("a.txt", ".ssh"), (".ssh/id_rsa", "out"), ("b.txt", "out")] {
        let request = rc_engine::TransferRequest {
            panel: None,
            sources: vec![source.into()],
            target: Some(target.into()),
            options: rc_engine::JobOptions {
                on_error: rc_engine::ErrorPolicy::Skip,
                ..rc_engine::JobOptions::default()
            },
            rename_mask: None,
        };
        let queued = built
            .engine
            .dispatch(rc_engine::Command::OpsCopy(request))
            .await;
        match queued.expect("queued") {
            rc_engine::Outcome::Job(job) => jobs.push(job.id),
            other => panic!("a job, got {other:?}"),
        }
    }
    let created = json!({ "name": "Later", "jobs": jobs });
    let created = call(&client, "queue_create", created).await;
    let list = created["lists"][1]["id"].as_u64().expect("the new list");
    let saved = json!({ "list": list, "restore_on_start": true });
    let saved = call(&client, "queue_save", saved).await;
    assert_eq!(saved["saved"]["entries"], 3, "{saved}");

    let engine = crate::test_support::headless(built.root.path()).await;
    assert!(engine.attach_db(built.db.clone()));
    crate::attach_guards(&engine, &built.db);
    let restored = engine.restore_queue_lists().await.expect("restored");
    let [rc_engine::Outcome::QueueLoaded { list, jobs, .. }] = restored.as_slice() else {
        panic!("one list, got {restored:?}");
    };
    assert_eq!(jobs.len(), 3, "{restored:?}");
    engine.ops().start_list(list.id).expect("started");
    let mut codes = Vec::new();
    for job in jobs {
        let done = tokio::time::timeout(Duration::from_secs(10), engine.ops().wait(job.id))
            .await
            .expect("in time")
            .expect("known");
        assert!(done.options.read_guarded, "{done:?}");
        codes.push(done.failures.first().map(|failure| failure.code.clone()));
    }
    let codes: Vec<Option<&str>> = codes.iter().map(Option::as_deref).collect();
    assert_eq!(
        codes,
        [Some("protected_target"), Some("sensitive_path"), None]
    );
    let at = |rel: &str| built.root.path().join(rel);
    assert!(!at(".ssh/a.txt").exists());
    assert!(!at("out/id_rsa").exists());
    assert!(at("out/b.txt").is_file());
}
