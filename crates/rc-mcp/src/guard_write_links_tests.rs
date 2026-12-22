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
    for (target, name) in [("prep", "work/lib"), ("plain.txt", "work/fish")] {
        let made = link(target, name).await;
        assert_eq!(made["kind"], "link_created", "{name}: {made}");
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
