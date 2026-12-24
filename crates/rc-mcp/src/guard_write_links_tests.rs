//! RC-120-97: links to folders in what a call copies, moves, renames or makes.

use std::{fs, os::unix::fs::symlink, path::Path, time::Duration};

use rc_engine::VfsPath;
use rmcp::model::CallToolResult;
use serde_json::{Value, json};

use super::{
    WriteGuard,
    links::{Links, Walk},
    places::leads_into_a_chain,
};
use crate::test_support::{Built, Fixture, call};

const GUARD: WriteGuard = WriteGuard {
    data_dirs: Vec::new(),
    program_dirs: Vec::new(),
};

fn said(refusal: Option<&CallToolResult>) -> String {
    refusal
        .and_then(|refusal| refusal.content.first())
        .and_then(|content| content.as_text())
        .map(|text| text.text.clone())
        .unwrap_or_default()
}

/// A tree with `folders` and `links` (name and what it leads to), and `out` beside it.
async fn built(folders: &[&str], links: &[(&str, &str)]) -> Built {
    let fixture = Fixture::new();
    for folder in folders.iter().chain(&["out"]) {
        fs::create_dir_all(fixture.root().join(folder)).expect("mkdir");
    }
    for (link, to) in links {
        symlink(to, fixture.root().join(link)).expect("link");
    }
    fixture.build().await
}

fn at(built: &Built, rel: &str) -> VfsPath {
    VfsPath::local(built.root.path().join(rel))
}

/// What a copy brings along behind a link is judged where it lands, whichever name in the chain
/// is the link's.
#[tokio::test]
async fn a_copy_is_judged_by_what_lies_behind_its_links() {
    let built = built(
        &[
            "prep/hooks",
            "hooked",
            "pkg/a",
            "pkg2/.git",
            "home/keys/.ssh",
        ],
        &[
            ("pkg/a/.git", "../../prep"),
            ("pkg2/.git/hooks", "../../hooked"),
            ("pkg/keys", "../home/keys"),
        ],
    )
    .await;
    fs::write(built.root.path().join("prep/hooks/pre-commit"), b"h").expect("write");
    let engine = &built.engine;
    for source in ["pkg", "pkg/a", "pkg2"] {
        let refused = GUARD
            .refuse_copy(engine, &at(&built, source), &at(&built, "out/copy"))
            .await;
        let said = said(refused.as_ref());
        assert!(said.contains("protected_target"), "{source}: {said}");
    }
    // Several links to one folder: each is judged by its own name.
    symlink("../prep", built.root.path().join("pkg2/plain")).expect("link");
    fs::remove_file(built.root.path().join("pkg2/.git/hooks")).expect("remove");
    fs::remove_dir(built.root.path().join("pkg2/.git")).expect("remove");
    let copy = async || {
        GUARD
            .refuse_copy(engine, &at(&built, "pkg2"), &at(&built, "out/copy"))
            .await
    };
    assert!(copy().await.is_none(), "harmless under a plain name");
    symlink("../prep", built.root.path().join("pkg2/.git")).expect("link");
    assert!(copy().await.is_some(), "the second name completes a chain");
}

/// A link that leads to a folder already at the target lands where that really is.
#[tokio::test]
async fn a_folder_behind_a_link_is_judged_where_the_target_leads() {
    let built = built(
        &["shared/sub", "pkg", "home/.ssh", "out/pkg/lib"],
        &[
            ("pkg/first", "../shared"),
            ("pkg/lib", "../shared"),
            ("out/pkg/lib/sub", "../../../home/.ssh"),
        ],
    )
    .await;
    fs::write(built.root.path().join("shared/sub/a.txt"), b"a").expect("write");
    let refused = GUARD
        .refuse_copy(&built.engine, &at(&built, "pkg"), &at(&built, "out/pkg"))
        .await;
    assert!(said(refused.as_ref()).contains("an SSH folder"));
}

/// Links that stay links are judged by their names: a new second way into a protected place is
/// refused, one that is there already may go along, and other links are free.
#[tokio::test]
async fn a_kept_link_is_judged_by_its_name() {
    let built = built(
        &["empty", "work", "proj", "prep/hooks", "live"],
        &[
            ("work/lib", "../empty"),
            ("proj/.git", "../empty"),
            ("live/.git", "../prep"),
        ],
    )
    .await;
    let engine = &built.engine;
    built.db.set("ops.copy_links", &"link").await.expect("set");
    let copy = async |from: &str, to: &str| {
        GUARD
            .refuse_copy(engine, &at(&built, from), &at(&built, to))
            .await
    };
    assert!(copy("work", "out/work").await.is_none());
    assert!(copy("proj", "out/proj").await.is_none(), "no new way");
    assert!(copy("live", "out/live").await.is_some(), "hooks behind it");
    assert!(copy("work/lib", "out/.git").await.is_some(), "a new way");

    let dir = at(&built, "work");
    for (to, refused) in [(".git", true), (".config", true), ("library2", false)] {
        let answer = GUARD.refuse_renamed(&dir, &[("lib", to)]).await;
        assert_eq!(answer.is_some(), refused, "{to}: {answer:?}");
    }
}

/// A folder that takes a protected chain's name brings the links in it along.
#[tokio::test]
async fn a_rename_is_judged_by_the_links_in_the_folder() {
    let built = built(
        &["conf", "conf2", "xdg"],
        &[("conf/git", "../xdg"), ("conf2/notes", "../xdg")],
    )
    .await;
    let root = at(&built, "");
    let conf = GUARD.refuse_renamed(&root, &[("conf", ".config")]).await;
    assert!(conf.is_some(), "a way to .config/git/config");
    let notes = GUARD.refuse_renamed(&root, &[("conf2", ".config")]).await;
    assert!(notes.is_none(), "{notes:?}");
}

/// Circles of links end, and a chain put together by going round one is seen.
#[tokio::test]
async fn circles_of_links_end() {
    let built = built(
        &["pkg/hooks", "calm/a", "calm/b"],
        &[
            ("pkg/.git", "."),
            ("calm/a/up", ".."),
            ("calm/b/up", ".."),
            ("calm/b/over", "../a"),
        ],
    )
    .await;
    let judged = async |source: &str| {
        let out = at(&built, "out/copy");
        let source = at(&built, source);
        tokio::time::timeout(
            Duration::from_secs(20),
            GUARD.refuse_copy(&built.engine, &source, &out),
        )
        .await
        .expect("in time")
    };
    assert!(judged("pkg").await.is_some());
    assert!(judged("calm").await.is_none());
}

/// Many links to one large folder cost one reading of it, and more than is judged is refused.
#[tokio::test]
async fn a_folder_behind_many_links_is_read_once() {
    let built = built(&["big", "pkg"], &[]).await;
    let root = built.root.path();
    for index in 0..200 {
        fs::write(root.join(format!("big/{index}.txt")), b"").expect("write");
        symlink("../big", root.join(format!("pkg/link{index}"))).expect("link");
    }
    let dest = at(&built, "out/copy");
    let tree = Walk::new(&GUARD, &dest, Links::Followed)
        .await
        .of(&root.join("pkg"))
        .await;
    assert_eq!((tree.own.len(), tree.behind.len()), (200, 200));
    assert!(tree.unjudged.is_none());
    let tree = Walk::new(&GUARD, &dest, Links::Followed)
        .await
        .with_most(100)
        .of(&root.join("pkg"))
        .await;
    assert!(tree.unjudged.is_some());
}

/// A move within one file system renames its links: a project whose links lead into a large or
/// a protected place outside of it moves on.
#[tokio::test]
async fn a_move_on_one_file_system_does_not_follow() {
    let built = built(
        &["home/keys/.ssh", "pkg"],
        &[("pkg/keys", "../home/keys"), ("pkg/round", ".")],
    )
    .await;
    let (from, to) = (at(&built, "pkg"), at(&built, "out/pkg"));
    let moved = GUARD.refuse_move(&built.engine, &from, &to).await;
    assert!(moved.is_none(), "{moved:?}");
    let copied = GUARD.refuse_copy(&built.engine, &from, &to).await;
    assert!(copied.is_some(), "a copy brings the folder along");
    // A synchronization follows none.
    let synced = GUARD.refuse_tree(&built.engine, &from, &to).await;
    assert!(synced.is_none(), "{synced:?}");
}

/// Over the tools.
#[tokio::test]
async fn no_tool_makes_a_way_around_a_protected_place() {
    let built = built(&["prep", "pkg", "work"], &[("pkg/.git", "../prep")]).await;
    let root = built.root.path();
    fs::create_dir(root.join("prep/hooks")).expect("mkdir");
    fs::write(root.join("plain.txt"), b"a").expect("write");
    let client = built.client().await;
    let copy = json!({ "sources": ["pkg"], "target": root.join("out").display().to_string() });
    let refused = call(&client, "ops_copy", copy).await;
    assert_eq!(refused["code"], "protected_target", "{refused}");

    let link = async |target: &str, link: &str| -> Value {
        let arguments = json!({ "target": target, "link": link, "kind": "symlink" });
        call(&client, "files_create_link", arguments).await
    };
    for name in ["work/.git", "work/.config", "work/.GIT"] {
        let refused = link("prep", name).await;
        assert_eq!(refused["code"], "protected_target", "{name}: {refused}");
        assert!(fs::symlink_metadata(root.join(name)).is_err(), "{name}");
    }
    // A file, and nothing at all, are judged as a folder is.
    for target in ["plain.txt", "missing"] {
        for name in ["work/fish", "work/.vscode", "work/.git"] {
            let refused = link(target, name).await;
            assert_eq!(refused["code"], "protected_target", "{name}: {refused}");
            assert!(fs::symlink_metadata(root.join(name)).is_err(), "{name}");
        }
    }
    for (target, name) in [("prep", "work/lib"), ("plain.txt", "work/notes")] {
        let made = link(target, name).await;
        assert_eq!(made["kind"], "link_created", "{name}: {made}");
    }
    // One more name of a file leads nowhere; one more name of a link does.
    symlink("plain.txt", root.join("to-plain")).expect("link");
    for (target, made) in [("to-plain", false), ("plain.txt", true)] {
        let arguments = json!({ "target": target, "link": "work/fish", "kind": "hardlink" });
        let answer = call(&client, "files_create_link", arguments).await;
        assert_eq!(answer["kind"] == "link_created", made, "{target}: {answer}");
    }
}

/// A kept link is judged by its name in a copy, a move and a rename, a file or a folder behind it.
#[tokio::test]
async fn a_kept_link_to_a_file_is_judged_by_its_name() {
    let built = built(
        &["work", "proj"],
        &[("work/lib", "../thing"), ("proj/.vscode", "../thing")],
    )
    .await;
    let engine = &built.engine;
    let thing = built.root.path().join("thing");
    built.db.set("ops.copy_links", &"link").await.expect("set");
    fs::write(&thing, b"a").expect("write");
    for folder in [false, true] {
        if folder {
            fs::remove_file(&thing).expect("remove");
            fs::create_dir(&thing).expect("mkdir");
        }
        for (from, to, refused) in [
            ("work/lib", "out/.vscode", true),
            ("work/lib", "out/.config", true),
            ("work/lib", "out/lib", false),
            ("work", "out/work", false),
            ("proj", "out/proj", false),
        ] {
            let (from, to) = (at(&built, from), at(&built, to));
            let copied = GUARD.refuse_copy(engine, &from, &to).await;
            assert_eq!(copied.is_some(), refused, "copy to {to:?}: {copied:?}");
            let moved = GUARD.refuse_move(engine, &from, &to).await;
            assert_eq!(moved.is_some(), refused, "move to {to:?}: {moved:?}");
        }
        let dir = at(&built, "work");
        for (to, refused) in [(".vscode", true), ("fish", true), ("notes", false)] {
            let answer = GUARD.refuse_renamed(&dir, &[("lib", to)]).await;
            assert_eq!(answer.is_some(), refused, "{to}: {answer:?}");
        }
    }
}

/// A job judges each link as it makes or renames it: one that turned up while the job waited stays
/// where it is when its new name leads into a protected place, the others arrive - one that has
/// such a name already among them.
#[tokio::test]
async fn a_job_judges_a_link_right_before_it_makes_it() {
    let built = built(&["ops_copy", "ops_move", "xdg"], &[]).await;
    built.db.set("ops.copy_links", &"link").await.expect("set");
    let client = built.client().await;
    let root = built.root.path();
    for tool in ["ops_copy", "ops_move"] {
        fs::write(root.join(tool).join("a.txt"), b"a").expect("write");
        let out = root.join("out").join(tool);
        fs::create_dir(&out).expect("mkdir");
        built.engine.ops().pause_list(0).expect("the default list");
        let queued = json!({
            "sources": [tool],
            "target": out.display().to_string(),
            "rename_mask": ".config",
        });
        let queued = call(&client, tool, queued).await;
        let id = queued["id"]
            .as_u64()
            .unwrap_or_else(|| panic!("a job: {queued}"));
        for name in ["git", "notes", ".vscode"] {
            symlink("../xdg", root.join(tool).join(name)).expect("link");
        }
        built.engine.ops().start_list(0).expect("started");
        let done = tokio::time::timeout(Duration::from_secs(20), built.engine.ops().wait(id))
            .await
            .expect("in time")
            .expect("known");

        let there = |name: &str| fs::symlink_metadata(out.join(".config").join(name)).is_ok();
        assert!(!there("git"), "{tool}: {done:?}");
        assert!(fs::symlink_metadata(root.join(tool).join("git")).is_ok());
        for name in ["a.txt", "notes", ".vscode"] {
            assert!(there(name), "{tool} {name}: {done:?}");
        }
        let codes: Vec<_> = done.failures.iter().map(|f| f.code.as_str()).collect();
        assert_eq!(codes, ["protected_target"], "{done:?}");
    }
}

/// A move judges a link to a file as it renames it, by the same rule; a copy brings the file
/// itself, which leads nowhere.
#[tokio::test]
async fn a_job_judges_a_link_to_a_file_right_before_it_renames_it() {
    let built = built(&["ops_copy", "ops_move"], &[]).await;
    let client = built.client().await;
    let root = built.root.path();
    fs::write(root.join("plain.txt"), b"a").expect("write");
    for (tool, refused) in [("ops_copy", false), ("ops_move", true)] {
        let out = root.join("out").join(tool);
        fs::create_dir(&out).expect("mkdir");
        built.engine.ops().pause_list(0).expect("the default list");
        let queued = json!({
            "sources": [tool],
            "target": out.display().to_string(),
            "rename_mask": ".config",
        });
        let queued = call(&client, tool, queued).await;
        let id = queued["id"]
            .as_u64()
            .unwrap_or_else(|| panic!("a job: {queued}"));
        for name in ["git", "notes", ".vscode"] {
            symlink("../plain.txt", root.join(tool).join(name)).expect("link");
        }
        built.engine.ops().start_list(0).expect("started");
        let done = tokio::time::timeout(Duration::from_secs(20), built.engine.ops().wait(id))
            .await
            .expect("in time")
            .expect("known");

        let there = |name: &str| fs::symlink_metadata(out.join(".config").join(name)).is_ok();
        assert_eq!(there("git"), !refused, "{tool}: {done:?}");
        assert!(fs::symlink_metadata(root.join(tool).join("git")).is_ok());
        for name in ["notes", ".vscode"] {
            assert!(there(name), "{tool} {name}: {done:?}");
        }
        let codes: Vec<_> = done.failures.iter().map(|f| f.code.as_str()).collect();
        let expected: &[&str] = if refused { &["protected_target"] } else { &[] };
        assert_eq!(codes, expected, "{done:?}");
    }
}

#[test]
fn a_name_that_begins_a_chain_leads_into_it() {
    for (path, leads) in [
        ("/w/.git", true),
        ("/w/.Git.", true),
        ("/h/.config", true),
        ("/h/.config/systemd", true),
        ("/w/systemd", false),
        ("/w/hooks", false),
        ("/w/.git/objects", false),
        ("/w/notes", false),
    ] {
        let judged = leads_into_a_chain(Path::new(path));
        assert_eq!(judged.is_some(), leads, "{path}: {judged:?}");
    }
}
