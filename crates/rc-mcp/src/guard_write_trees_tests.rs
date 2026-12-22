//! RC-120-89: what a copy brings out of an archive, where a folder already below the target
//! leads, and what a rename makes of a folder's content.

use std::{fs, path::PathBuf, time::Duration};

use rc_engine::{BackendId, Command, PanelId, VfsPath};
use rmcp::model::CallToolResult;
use serde_json::{Value, json};

use super::WriteGuard;
use super::places::in_a_chain;
use crate::McpContext;
use crate::test_support::{Fixture, call};

fn text_of(refusal: &CallToolResult) -> String {
    refusal
        .content
        .first()
        .and_then(|content| content.as_text())
        .map(|text| text.text.clone())
        .unwrap_or_default()
}

/// Waits for the job `answer` queued.
async fn finished(context: &McpContext, answer: &Value) {
    let id = answer["id"]
        .as_u64()
        .unwrap_or_else(|| panic!("a job: {answer}"));
    tokio::time::timeout(Duration::from_secs(10), context.engine().ops().wait(id))
        .await
        .expect("in time")
        .expect("known");
}

/// A folder of an archive is judged by what lies below it, as a local one is, and so is an
/// archive's root; a harmless one is copied.
#[tokio::test]
async fn a_folder_copied_out_of_an_archive_is_judged_by_its_entries() {
    let fixture = Fixture::new();
    let at = |rel: &str| fixture.root().join(rel);
    for dir in ["pkg/.git/hooks", "plain/sub", "out"] {
        fs::create_dir_all(at(dir)).expect("mkdir");
    }
    fs::write(at("pkg/.git/hooks/pre-commit"), b"h").expect("write");
    fs::write(at("plain/sub/a.txt"), b"a").expect("write");
    let built = fixture.build().await;
    let client = built.client().await;
    let packed = call(
        &client,
        "archives_pack",
        json!({ "sources": ["pkg", "plain"], "target": "a.zip" }),
    )
    .await;
    finished(&built.context, &packed).await;
    let zip = built.root.path().join("a.zip");
    built
        .engine
        .dispatch(Command::Navigate {
            panel: Some(PanelId::Left),
            path: zip.display().to_string(),
        })
        .await
        .expect("into the archive");

    for tool in ["ops_copy", "ops_move"] {
        let copy = json!({ "panel": "left", "sources": ["pkg"], "target": "out" });
        let refused = call(&client, tool, copy).await;
        assert_eq!(refused["code"], "protected_target", "{tool}: {refused}");
    }
    let root = json!({ "panel": "left", "sources": ["/"], "target": "out" });
    let refused = call(&client, "ops_copy", root).await;
    assert_eq!(refused["code"], "protected_target", "{refused}");

    // A file has no tree, a harmless folder nothing protected below it.
    for source in ["plain", "plain/sub/a.txt"] {
        let copy = json!({ "panel": "left", "sources": [source], "target": "out" });
        let queued = call(&client, "ops_copy", copy).await;
        assert!(queued["id"].as_u64().is_some(), "{source}: {queued}");
        finished(&built.context, &queued).await;
    }
    assert!(!built.root.path().join("out/pkg").exists());
    assert!(built.root.path().join("out/plain/sub/a.txt").is_file());

    // An archive no panel shows: nothing can be judged, so nothing is copied.
    let mut backend = built.engine.panel(PanelId::Left).path.backend;
    if let BackendId::Archive { outer, .. } = &mut backend {
        outer.path = built.root.path().join("b.zip");
    }
    let source = VfsPath {
        backend,
        path: PathBuf::from("/plain"),
    };
    let guard = WriteGuard {
        data_dirs: Vec::new(),
        program_dirs: Vec::new(),
    };
    let dest = VfsPath::local(built.root.path().join("out/again"));
    let refused = guard.refuse_copy(&built.engine, &source, &dest).await;
    let said = refused.as_ref().map(text_of).unwrap_or_default();
    assert!(said.contains("panel_changed"), "{said}");
}

/// A folder already below the target that is a link is judged where it leads; one that leads to
/// a harmless place is not refused.
#[cfg(unix)]
#[tokio::test]
async fn a_link_below_the_target_is_judged_where_it_leads() {
    use std::os::unix::fs::symlink;

    let built = Fixture::new().build().await;
    let real = fs::canonicalize(built.root.path()).expect("real root");
    let at = |rel: &str| real.join(rel);
    for dir in [
        "home/.ssh",
        "home/docs",
        "src/pkg/keys/deep",
        "src/pkg/docs",
        "bad/pkg",
        "good/pkg",
    ] {
        fs::create_dir_all(at(dir)).expect("mkdir");
    }
    fs::write(at("src/pkg/keys/deep/a.txt"), b"a").expect("write");
    fs::write(at("src/pkg/docs/b.txt"), b"b").expect("write");
    symlink(at("home/.ssh"), at("bad/pkg/keys")).expect("link");
    symlink(at("home/docs"), at("good/pkg/docs")).expect("link");
    let guard = WriteGuard {
        data_dirs: Vec::new(),
        program_dirs: Vec::new(),
    };
    let source = VfsPath::local(at("src/pkg"));
    let bad = VfsPath::local(at("bad/pkg"));
    let refused = guard.refuse_copy(&built.engine, &source, &bad).await;
    let said = refused.as_ref().map(text_of).unwrap_or_default();
    assert!(said.contains("protected_target"), "{said}");
    assert!(said.contains("an SSH folder"), "{said}");
    let good = VfsPath::local(at("good/pkg"));
    let free = guard.refuse_copy(&built.engine, &source, &good).await;
    assert!(free.is_none(), "{free:?}");
}

/// A folder that takes a name of a protected chain is judged by its content; any other rename,
/// one of a folder with a Git repository in it included, stays free (RC-110-19).
#[tokio::test]
async fn a_rename_is_judged_by_what_the_new_name_makes_of_the_content() {
    let root = tempfile::tempdir().expect("temp dir");
    for dir in ["prep/hooks", "conf/autostart", "repo/.git/hooks", "empty"] {
        fs::create_dir_all(root.path().join(dir)).expect("mkdir");
    }
    let guard = WriteGuard {
        data_dirs: Vec::new(),
        program_dirs: Vec::new(),
    };
    let dir = VfsPath::local(root.path());
    for (from, to, refused) in [
        ("prep", ".git", true),
        ("prep", ".GIT", true),
        ("conf", ".config", true),
        ("prep", "prep-new", false),
        ("prep", ".config", false),
        ("repo", "repo-new", false),
        ("empty", ".git", false),
    ] {
        let answer = guard.refuse_renamed(&dir, &[(from, to)]).await;
        assert_eq!(answer.is_some(), refused, "{from} -> {to}: {answer:?}");
        if let Some(answer) = answer {
            assert!(text_of(&answer).contains("protected_target"));
        }
    }
    assert!(in_a_chain(&PathBuf::from(".Git.")), "as Windows opens it");
    assert!(!in_a_chain(&PathBuf::from("notes")));
}

/// Over the tools: a rename into such a name, and an undo that would bring it back.
#[tokio::test]
async fn no_rename_or_undo_gives_a_prepared_folder_a_protected_name() {
    let fixture = Fixture::new();
    let at = |rel: &str| fixture.root().join(rel);
    for dir in ["prep/hooks", "work/.git/hooks"] {
        fs::create_dir_all(at(dir)).expect("mkdir");
    }
    let built = fixture.build().await;
    let client = built.client().await;
    let root = built.root.path();
    let rename = |dir: &str, from: &str, to: &str| {
        json!({
            "dir": root.join(dir).display().to_string(),
            "names": [from], "name_mask": to, "extension_mask": "",
        })
    };
    let refused = call(&client, "multi_rename_apply", rename("", "prep", ".git")).await;
    assert_eq!(refused["code"], "protected_target", "{refused}");
    assert!(root.join("prep/hooks").is_dir());

    let away = call(&client, "multi_rename_apply", rename("work", ".git", "was")).await;
    assert!(away.get("code").is_none(), "{away}");
    assert!(root.join("work/was/hooks").is_dir(), "{away}");
    let undone = call(&client, "multi_rename_undo", json!({})).await;
    assert_eq!(undone["code"], "protected_target", "{undone}");
    assert!(root.join("work/was/hooks").is_dir());
}
