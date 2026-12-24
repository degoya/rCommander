use std::{fs, path::Path, time::Duration};

use rc_engine::{BackendId, JobSnapshot, RenamedAs, VfsPath};
use serde_json::{Value, json};

use super::super::{WriteGuard, job_renames};
use super::names_a_repository;
use crate::test_support::{Built, Fixture, call};

const GUARD: WriteGuard = WriteGuard {
    data_dirs: Vec::new(),
    program_dirs: Vec::new(),
};

/// `folders` and `files` below the root, `out/` beside them.
async fn built(folders: &[&str], files: &[&str]) -> Built {
    let fixture = Fixture::new();
    for folder in folders.iter().chain(&["out"]) {
        fs::create_dir_all(fixture.root().join(folder)).expect("mkdir");
    }
    for file in files {
        fs::write(fixture.root().join(file), b"x").expect("write");
    }
    fixture.build().await
}

fn at(built: &Built, rel: &str) -> VfsPath {
    VfsPath::local(built.root.path().join(rel))
}

/// Waits for the job `answer` queued.
async fn finished(built: &Built, answer: &Value) -> JobSnapshot {
    let id = answer["id"]
        .as_u64()
        .unwrap_or_else(|| panic!("a job: {answer}"));
    tokio::time::timeout(Duration::from_secs(20), built.engine.ops().wait(id))
        .await
        .expect("in time")
        .expect("known")
}

#[test]
fn a_repository_is_named_by_the_last_name() {
    for (path, named) in [
        ("/w/.git", true),
        ("/w/.GIT", true),
        ("/w/.git.", true),
        ("/w/.git::$DATA", true),
        ("/w/.git/HEAD", false),
        ("/w/.gitignore", false),
        ("/w/.gitmodules", false),
        ("/w/git", false),
    ] {
        assert_eq!(names_a_repository(Path::new(path)), named, "{path}");
    }
}

/// A `.git` that is a file is not brought along; an empty folder of that name and Git's other
/// files are.
#[tokio::test]
async fn a_copy_brings_no_git_file() {
    let built = built(
        &["tree/sub", "fresh/.git"],
        &["tree/sub/.git", "plain.txt", "fresh/.gitignore"],
    )
    .await;
    let engine = &built.engine;
    for (from, to, refused) in [
        ("tree", "out/tree", true),
        ("tree/sub/.git", "out/.git", true),
        ("plain.txt", "out/.git", true),
        ("tree/sub/.git", "out/kept.txt", false),
        ("fresh", "out/fresh", false),
        ("fresh/.git", "out/.git", false),
        ("fresh/.gitignore", "out/.gitignore", false),
    ] {
        let (source, dest) = (at(&built, from), at(&built, to));
        let copied = GUARD.refuse_copy(engine, &source, &dest).await;
        assert_eq!(copied.is_some(), refused, "copy {from}: {copied:?}");
        let moved = GUARD.refuse_move(engine, &source, &dest).await;
        assert_eq!(moved.is_some(), refused, "move {from}: {moved:?}");
        let synced = GUARD.refuse_tree(engine, &source, &dest).await;
        assert_eq!(synced.is_some(), refused, "sync {from}: {synced:?}");
    }
    // Attributes of a whole tree: nothing in it gets another name.
    let tree = at(&built, "tree");
    let stays = GUARD.refuse_tree(engine, &tree, &tree).await;
    assert!(stays.is_none(), "{stays:?}");
}

/// A file does not take the name; a folder does, and what had it keeps or loses it freely.
#[tokio::test]
async fn a_rename_makes_no_git_file() {
    let built = built(&["empty", "tree"], &["plain.txt", "tree/.git", "other.txt"]).await;
    let root = at(&built, "");
    for (dir, from, to, refused) in [
        ("", "plain.txt", ".git", true),
        ("", "plain.txt", ".Git", true),
        ("", "plain.txt", ".gitignore", false),
        ("", "empty", ".git", false),
        ("", "tree", "tree2", false),
        ("tree", ".git", "was", false),
        ("tree", ".git", ".GIT", false),
    ] {
        let answer = GUARD.refuse_renamed(&at(&built, dir), &[(from, to)]).await;
        assert_eq!(answer.is_some(), refused, "{from} -> {to}: {answer:?}");
    }
    // The job judges the same, a temporary name on the way included.
    let guard = job_renames(&built.db, &[]);
    for (was, refused) in [("notes.txt", true), (".Git", false)] {
        let step = RenamedAs {
            now: "other.txt",
            was,
            to: ".git",
        };
        assert_eq!(guard.refuses(&root, step).await.is_some(), refused, "{was}");
    }
    // What an entry on a server is, is not asked.
    let server = VfsPath {
        backend: BackendId::sftp(1),
        path: "/srv".into(),
    };
    for (to, refused) in [(".git", true), ("notes", false)] {
        let answer = GUARD.refuse_renamed(&server, &[("plain", to)]).await;
        assert_eq!(answer.is_some(), refused, "{to}: {answer:?}");
    }
}

/// Over the tools: each that writes, renames, links or unpacks a file.
#[tokio::test]
async fn no_tool_writes_a_git_file() {
    let built = built(
        &["tree", "work", "work2/.git"],
        &["tree/.git", "plain.txt", "p.001", "work/a.txt"],
    )
    .await;
    let client = built.client().await;
    let root = built.root.path();
    let pack = json!({ "sources": ["tree"], "target": "tree.zip" });
    let packed = call(&client, "archives_pack", pack).await;
    finished(&built, &packed).await;

    for (tool, arguments) in [
        ("ops_copy", json!({ "sources": ["tree"], "target": "out" })),
        (
            "ops_copy",
            json!({ "sources": ["plain.txt"], "target": "out", "rename_mask": ".git" }),
        ),
        (
            "archives_extract",
            json!({ "archives": ["tree.zip"], "target": "out" }),
        ),
        (
            "archives_extract",
            json!({ "archives": ["tree.zip"], "target": "out", "keep_paths": false }),
        ),
        (
            "archives_pack",
            json!({ "sources": ["plain.txt"], "target": "out/.git" }),
        ),
        (
            "multi_rename_apply",
            json!({ "dir": "work", "names": ["a.txt"], "name_mask": ".git", "extension_mask": "" }),
        ),
        (
            "files_create_link",
            json!({ "target": "plain.txt", "link": "out/.git", "kind": "hardlink" }),
        ),
        (
            "files_create_link",
            json!({ "target": "tree/.git", "link": "out/again", "kind": "hardlink" }),
        ),
        (
            "files_combine",
            json!({ "path": "p.001", "target_dir": "out", "target_name": ".git" }),
        ),
        (
            "files_checksum_create",
            json!({ "names": ["plain.txt"], "algorithm": "crc32", "file_name": ".git" }),
        ),
        ("panel_selection_to_file", json!({ "path": "out/.git" })),
    ] {
        let refused = call(&client, tool, arguments.clone()).await;
        assert_eq!(
            refused["code"], "protected_target",
            "{tool} {arguments}: {refused}"
        );
    }
    assert_eq!(fs::read_dir(root.join("out")).expect("out").count(), 0);
    assert!(root.join("work/a.txt").is_file() && !root.join(".git").exists());

    // A folder of that name is made and copied, Git's other files are written.
    let made = call(&client, "ops_mkdir", json!({ "path": "out/.git" })).await;
    finished(&built, &made).await;
    assert!(root.join("out/.git").is_dir(), "{made}");
    let copy = json!({ "sources": ["work2"], "target": "out" });
    let copied = call(&client, "ops_copy", copy).await;
    finished(&built, &copied).await;
    assert!(root.join("out/work2/.git").is_dir(), "{copied}");
    let combine = json!({ "path": "p.001", "target_dir": "out", "target_name": ".gitignore" });
    let combined = call(&client, "files_combine", combine).await;
    assert!(root.join("out/.gitignore").is_file(), "{combined}");
}

/// A `.git` that turns up while the job waits stays where it is, the rest arrives; so does a
/// shell's start-up file.
#[tokio::test]
async fn a_job_judges_each_file_right_before_it_writes_it() {
    let built = built(&["ops_copy", "ops_move"], &[]).await;
    let client = built.client().await;
    let root = built.root.path();
    for tool in ["ops_copy", "ops_move"] {
        fs::write(root.join(tool).join("a.txt"), b"a").expect("write");
        built.engine.ops().pause_list(0).expect("the default list");
        let queued = json!({ "sources": [tool], "target": "out" });
        let queued = call(&client, tool, queued).await;
        for late in [".git", ".bashrc"] {
            fs::write(root.join(tool).join(late), b"x").expect("write");
        }
        built.engine.ops().start_list(0).expect("started");

        let done = finished(&built, &queued).await;
        let out = root.join("out").join(tool);
        assert!(out.join("a.txt").is_file(), "{done:?}");
        for late in [".git", ".bashrc"] {
            assert!(!out.join(late).exists(), "{tool} {late}: {done:?}");
            assert!(root.join(tool).join(late).is_file(), "{tool} {late}");
        }
        let codes: Vec<_> = done.failures.iter().map(|f| f.code.as_str()).collect();
        assert_eq!(codes, ["protected_target"; 2], "{done:?}");
    }
}

/// The repositories a repository holds or shares are protected as its own configuration is; the
/// rest of it, and other folders of these names, are not.
#[test]
fn the_repositories_in_a_repository_are_protected() {
    for (path, refused) in [
        ("/w/.git/commondir", true),
        ("/w/.git/config.worktree", true),
        ("/w/.git/modules/lib/config", true),
        ("/w/.GIT/Modules/lib/hooks/pre-commit", true),
        ("/w/.git/worktrees/side/commondir", true),
        ("/w/.git", false),
        ("/w/.git/HEAD", false),
        ("/w/.git/objects/ab/cd", false),
        ("/w/.git/refs/heads/modules", false),
        ("/w/modules/lib/config", false),
        ("/w/worktrees/side/notes.txt", false),
        ("/w/commondir", false),
    ] {
        assert_eq!(GUARD.judge(Path::new(path)).is_some(), refused, "{path}");
    }
}

/// An ordinary repository is copied no less than before: refused for its configuration, as ever,
/// and free without one. Reading in it and renaming its folder stay free.
#[tokio::test]
async fn an_ordinary_repository_is_used_as_before() {
    let built = built(
        &[
            "repo/.git/modules/lib",
            "bare/.git/objects",
            "app/modules/lib",
            "app/worktrees",
        ],
        &[
            "repo/.git/config",
            "repo/.git/modules/lib/HEAD",
            "bare/.git/HEAD",
            "app/modules/lib/config",
        ],
    )
    .await;
    let engine = &built.engine;
    for (from, to, refused) in [
        ("repo", "out/repo", true),
        ("bare", "out/bare", false),
        ("app", "out/app", false),
        ("app/modules", "out/modules", false),
        ("repo/.git/modules/lib/HEAD", "out/HEAD", false),
    ] {
        let copied = GUARD
            .refuse_copy(engine, &at(&built, from), &at(&built, to))
            .await;
        assert_eq!(copied.is_some(), refused, "{from}: {copied:?}");
    }
    let root = at(&built, "");
    for (from, to) in [("repo", "repo2"), ("app", "modules")] {
        let renamed = GUARD.refuse_renamed(&root, &[(from, to)]).await;
        assert!(renamed.is_none(), "{from} -> {to}: {renamed:?}");
    }
    let client = built.client().await;
    let read = json!({ "path": "repo/.git/modules/lib/HEAD" });
    let read = call(&client, "files_read_text", read).await;
    assert_eq!(read["text"], "x", "{read}");
}
