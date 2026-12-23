//! RC-120-41: a file-system plugin's tree behind the gates and guards a server's files are
//! behind: asked before anything goes there, the read, write and delete guards on its paths, also while
//! the job runs and inside an archive in the tree - and no call of an agent ever puts the
//! plugin's questions to a person.

use std::{fs, sync::Arc, sync::atomic::Ordering, time::Duration};

use rc_engine::{
    Command, CursorTarget, JobSnapshot, JobState, PanelId,
    plugins::tree_testing::{FULL, FakeTree},
};
use serde_json::{Value, json};

use crate::test_support::{Built, Fixture, call, call_confirmed};

/// `root/` with `a.txt` and `out/`, the tree `mem:///` whose plugin asks at every call, and codes
/// allowed or not.
async fn setup(codes: bool) -> (Built, Arc<FakeTree>) {
    let fixture = Fixture::new();
    fs::write(fixture.root().join("a.txt"), b"a").expect("write");
    fs::create_dir(fixture.root().join("out")).expect("mkdir");
    let fixture = if codes { fixture.with_codes() } else { fixture };
    let built = fixture.build().await;
    let fake = FakeTree::planted(&built.engine, FULL);
    fake.asks.store(true, Ordering::SeqCst);
    (built, fake)
}

async fn finished(built: &Built, answer: &Value) -> JobSnapshot {
    let id = answer["id"]
        .as_u64()
        .unwrap_or_else(|| panic!("a job: {answer}"));
    tokio::time::timeout(Duration::from_secs(20), built.engine.ops().wait(id))
        .await
        .expect("in time")
        .expect("known")
}

fn unasked(fake: &FakeTree) {
    assert_eq!(
        fake.answered.load(Ordering::SeqCst),
        0,
        "the plugin's questions reached somebody"
    );
}

#[tokio::test]
async fn the_reading_tools_take_a_location_and_the_read_guard_holds() {
    let (built, fake) = setup(false).await;
    fake.dir("/docs")
        .file("/docs/x.txt", b"hello")
        .dir("/docs/.ssh")
        .file("/docs/.ssh/id_ed25519", b"key");
    let agent = built.client().await;

    let listed = call(&agent, "list_dir", json!({ "path": "mem:///docs" })).await;
    let names = listed["entries"].as_array().expect("entries");
    assert!(
        names.iter().any(|entry| entry["name"] == "x.txt"),
        "{listed}"
    );
    let stat = call(&agent, "files_stat", json!({ "path": "mem:///docs/x.txt" })).await;
    assert_eq!(stat["entry"]["size"], 5, "{stat}");
    let read = json!({ "path": "mem:///docs/x.txt" });
    let read = call(&agent, "files_read_text", read).await;
    assert_eq!(read["text"], "hello", "{read}");

    for tool in ["files_read_text", "files_read_hex"] {
        for path in [
            "mem:///docs/.ssh/id_ed25519",
            "MEM:///docs/x/../.ssh/id_ed25519",
        ] {
            let refused = call(&agent, tool, json!({ "path": path })).await;
            assert_eq!(
                refused["code"], "sensitive_path",
                "{tool} {path}: {refused}"
            );
        }
    }
    unasked(&fake);
}

#[tokio::test]
async fn a_copy_into_a_tree_asks_as_one_onto_a_server_does() {
    let (built, fake) = setup(true).await;
    fake.dir("/up");
    let agent = built.client().await;
    let arguments = json!({ "sources": ["a.txt"], "target": "mem:///up" });
    let asked = call(&agent, "ops_copy", arguments.clone()).await;
    assert_eq!(asked["confirmation_required"], true, "{asked}");
    let host = asked["arguments"]
        .as_array()
        .expect("arguments")
        .iter()
        .find(|shown| shown["name"] == "remote_host")
        .expect("the tree is named");
    assert_eq!(host["value"], "mem:///", "{asked}");

    let queued = call_confirmed(&agent, "ops_copy", arguments).await;
    let done = finished(&built, &queued).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert_eq!(fake.bytes("/up/a.txt").as_deref(), Some(&b"a"[..]));
    unasked(&fake);

    let (built, fake) = setup(false).await;
    let agent = built.client().await;
    let arguments = json!({ "sources": ["a.txt"], "target": "mem:///" });
    let refused = call(&agent, "ops_copy", arguments).await;
    assert_eq!(refused["code"], "headless_ask_denied", "{refused}");
    assert!(fake.bytes("/a.txt").is_none());
}

#[tokio::test]
async fn protected_places_of_a_tree_are_neither_written_nor_taken() {
    let (built, fake) = setup(true).await;
    fake.dir("/p")
        .dir("/p/.ssh")
        .file("/p/.ssh/authorized_keys", b"k");
    let agent = built.client().await;
    for (tool, arguments) in [
        ("ops_mkdir", json!({ "path": "mem:///p/.git/hooks" })),
        (
            "ops_copy",
            json!({ "sources": ["a.txt"], "target": "mem:///p/.ssh" }),
        ),
        (
            "ops_move",
            json!({ "sources": ["mem:///p/.ssh/authorized_keys"], "target": "out" }),
        ),
    ] {
        let refused = call_confirmed(&agent, tool, arguments).await;
        assert_eq!(refused["code"], "protected_target", "{tool}: {refused}");
    }
    assert!(fake.has("/p/.ssh/authorized_keys") && !fake.has("/p/.ssh/a.txt"));

    // Deleting asks, whatever the policy says of writing.
    let delete = json!({ "sources": ["mem:///p"], "permanent": true });
    let asked = call(&agent, "ops_delete", delete.clone()).await;
    assert_eq!(asked["confirmation_required"], true, "{asked}");
    assert!(fake.has("/p"));
    let queued = call_confirmed(&agent, "ops_delete", delete).await;
    finished(&built, &queued).await;
    assert!(!fake.has("/p"));
    unasked(&fake);
}

/// What a folder of the tree brings is seen by the job only: each entry is judged as it is
/// written here, and as it is read there.
#[tokio::test]
async fn a_folder_of_a_tree_is_judged_entry_by_entry_while_the_job_runs() {
    let (built, fake) = setup(true).await;
    fake.dir("/p")
        .file("/p/plain.txt", b"x")
        .dir("/p/.git")
        .dir("/p/.git/hooks")
        .file("/p/.git/hooks/pre-commit", b"h");
    let agent = built.client().await;
    let arguments = json!({ "sources": ["mem:///p"], "target": "out" });
    // Added while the job waits: a key that is there already refuses the call.
    built.engine.ops().pause_list(0).expect("the default list");
    let queued = call_confirmed(&agent, "ops_copy", arguments).await;
    fake.file("/p/server.pem", b"key");
    built.engine.ops().start_list(0).expect("started");
    let done = finished(&built, &queued).await;
    let out = built.root.path().join("out/p");
    assert!(out.join("plain.txt").is_file(), "{done:?}");
    assert!(!out.join(".git/hooks/pre-commit").exists(), "{done:?}");
    assert!(!out.join("server.pem").exists(), "{done:?}");
    let codes: Vec<_> = done.failures.iter().map(|f| f.code.as_str()).collect();
    assert!(codes.contains(&"protected_target"), "{done:?}");
    assert!(codes.contains(&"sensitive_path"), "{done:?}");
    unasked(&fake);
}

/// The person opens the archive `name` in `folder` in the left panel, asked nothing by the plugin.
async fn show_archive(built: &Built, fake: &FakeTree, folder: &str, name: &str) {
    fake.asks.store(false, Ordering::SeqCst);
    let panel = Some(PanelId::Left);
    for command in [
        Command::Navigate {
            panel,
            path: folder.to_owned(),
        },
        Command::SetCursor {
            panel,
            target: CursorTarget::Name(name.to_owned()),
        },
        Command::OpenEntry { panel },
    ] {
        built.engine.dispatch(command).await.expect("shown");
    }
    fake.asks.store(true, Ordering::SeqCst);
}

#[tokio::test]
async fn an_archive_in_a_tree_is_read_under_the_same_guard() {
    let (built, fake) = setup(true).await;
    let at = |rel: &str| built.root.path().join(rel);
    fs::create_dir(at("p")).expect("mkdir");
    fs::write(at("p/x.txt"), b"hello").expect("write");
    let agent = built.client().await;
    let packed = json!({ "sources": ["p"], "target": "a.zip" });
    let packed = call(&agent, "archives_pack", packed).await;
    assert_eq!(finished(&built, &packed).await.state, JobState::Completed);
    let zip = fs::read(at("a.zip")).expect("packed");
    fake.file("/a.zip", &zip)
        .dir("/.ssh")
        .file("/.ssh/a.zip", &zip);

    show_archive(&built, &fake, "mem:///", "a.zip").await;
    let read = json!({ "panel": "left", "path": "p/x.txt" });
    let read = call(&agent, "files_read_text", read).await;
    assert_eq!(read["text"], "hello", "{read}");

    // The archive's own place is judged as well.
    show_archive(&built, &fake, "mem:///.ssh", "a.zip").await;
    let read = json!({ "panel": "left", "path": "p/x.txt" });
    let refused = call(&agent, "files_read_text", read).await;
    assert_eq!(refused["code"], "sensitive_path", "{refused}");
    unasked(&fake);
}
