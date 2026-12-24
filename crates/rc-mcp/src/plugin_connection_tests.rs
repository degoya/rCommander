//! RC-130-09: a connection plugin's connection is a server to an agent: it is named with its
//! address before anything goes there, and the read, write and delete guards judge its paths
//! `<scheme>://<id>/` at the start and while the job runs.

use std::{fs, sync::Arc, sync::atomic::Ordering, time::Duration};

use rc_db::PluginConnectionDraft;
use rc_engine::{JobSnapshot, JobState, plugins::tree_testing::FakeTree};
use serde_json::{Value, json};

use crate::test_support::{Built, Fixture, call, call_confirmed};

/// `root/` with `a.txt` and `out/`, the stored connection `Backups`, its tree in memory and what
/// its locations start with. The plugin asks at every call.
async fn setup(codes: bool) -> (Built, Arc<FakeTree>, String) {
    let fixture = Fixture::new();
    fs::write(fixture.root().join("a.txt"), b"a").expect("write");
    fs::create_dir(fixture.root().join("out")).expect("mkdir");
    let fixture = if codes { fixture.with_codes() } else { fixture };
    let built = fixture.build().await;
    let stored = PluginConnectionDraft {
        folder_id: None,
        name: "Backups".to_owned(),
        plugin_id: "019d0000-0000-7000-8000-0000000000e1".to_owned(),
        plugin_key: "a2V5".to_owned(),
        address: "https://storage.example.net/base".to_owned(),
        fields: [("bucket".to_owned(), "canary-bucket".to_owned())].into(),
        approved: true,
        signed_slots: None,
    };
    let id = built.db.create_plugin_connection(&stored).await;
    let id = id.expect("stored").0;
    let fake = FakeTree::connected(&built.engine, id, "Backups");
    fake.asks.store(true, Ordering::SeqCst);
    (built, fake, format!("mem://{id}"))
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
async fn a_copy_there_asks_and_names_the_server() {
    let (built, fake, at) = setup(true).await;
    fake.dir("/up");
    let agent = built.client().await;
    let arguments = json!({ "sources": ["a.txt"], "target": format!("{at}/up") });
    let asked = call(&agent, "ops_copy", arguments.clone()).await;
    assert_eq!(asked["confirmation_required"], true, "{asked}");
    let host = asked["arguments"]
        .as_array()
        .expect("arguments")
        .iter()
        .find(|shown| shown["name"] == "remote_host")
        .expect("the server is named");
    assert_eq!(
        host["value"],
        format!("{at}/ (Backups)"),
        "an agent is told no address: {asked}"
    );
    for hidden in ["storage.example.net", ":443", "canary-bucket"] {
        assert!(!asked.to_string().contains(hidden), "{asked}");
    }

    let queued = call_confirmed(&agent, "ops_copy", arguments).await;
    let done = finished(&built, &queued).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert_eq!(fake.bytes("/up/a.txt").as_deref(), Some(&b"a"[..]));
    unasked(&fake);

    let (built, fake, at) = setup(false).await;
    let agent = built.client().await;
    let arguments = json!({ "sources": ["a.txt"], "target": format!("{at}/") });
    let refused = call(&agent, "ops_copy", arguments).await;
    assert_eq!(refused["code"], "headless_ask_denied", "{refused}");
    assert!(fake.bytes("/a.txt").is_none());
}

/// The person at the window sees where it goes: the host and the port, nothing else of the address.
#[tokio::test]
async fn the_window_is_told_the_host_and_the_agent_is_not() {
    let (built, _fake, at) = setup(false).await;
    let target = json!({ "sources": ["a.txt"], "target": format!("{at}/") });
    let remote = crate::remote_ask::remote(&built.context, "ops_copy", target.as_object()).await;
    let remote = remote.expect("a server");
    assert_eq!(
        remote.host,
        format!("{at}/ (Backups, storage.example.net:443)")
    );
    assert_eq!(remote.told().host, format!("{at}/ (Backups)"));
    assert!(remote.grant().contains("storage.example.net:443"));
}

#[tokio::test]
async fn protected_places_are_neither_read_nor_written_nor_taken() {
    let (built, fake, at) = setup(true).await;
    fake.dir("/p")
        .file("/p/x.txt", b"hello")
        .dir("/p/.ssh")
        .file("/p/.ssh/authorized_keys", b"k")
        .file("/p/.ssh/id_ed25519", b"key");
    let agent = built.client().await;
    let read = json!({ "path": format!("{at}/p/x.txt") });
    let read = call(&agent, "files_read_text", read).await;
    assert_eq!(read["text"], "hello", "{read}");
    for path in ["/p/.ssh/id_ed25519", "/p/x/../.ssh/id_ed25519"] {
        let read = json!({ "path": format!("{at}{path}") });
        let refused = call(&agent, "files_read_text", read).await;
        assert_eq!(refused["code"], "sensitive_path", "{path}: {refused}");
    }
    for (tool, arguments) in [
        ("ops_mkdir", json!({ "path": format!("{at}/p/.git/hooks") })),
        (
            "ops_copy",
            json!({ "sources": ["a.txt"], "target": format!("{at}/p/.ssh") }),
        ),
        (
            "ops_move",
            json!({ "sources": [format!("{at}/p/.ssh/authorized_keys")], "target": "out" }),
        ),
    ] {
        let refused = call_confirmed(&agent, tool, arguments).await;
        assert_eq!(refused["code"], "protected_target", "{tool}: {refused}");
    }
    assert!(fake.has("/p/.ssh/authorized_keys") && !fake.has("/p/.ssh/a.txt"));

    let delete = json!({ "sources": [format!("{at}/p")], "permanent": true });
    let asked = call(&agent, "ops_delete", delete.clone()).await;
    assert_eq!(asked["confirmation_required"], true, "{asked}");
    assert!(fake.has("/p"));
    let queued = call_confirmed(&agent, "ops_delete", delete).await;
    finished(&built, &queued).await;
    assert!(!fake.has("/p"));
    unasked(&fake);
}

/// What a folder there brings is seen by the job only: each entry is judged as it is written
/// here, and as it is read there.
#[tokio::test]
async fn a_folder_is_judged_entry_by_entry_while_the_job_runs() {
    let (built, fake, at) = setup(true).await;
    fake.dir("/p")
        .file("/p/plain.txt", b"x")
        .dir("/p/.git")
        .dir("/p/.git/hooks")
        .file("/p/.git/hooks/pre-commit", b"h");
    let agent = built.client().await;
    let arguments = json!({ "sources": [format!("{at}/p")], "target": "out" });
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

/// The codes of the failures of every job a synchronization queued, once they ended.
async fn failures(built: &Built, answer: &Value) -> Vec<String> {
    let jobs = answer["jobs"]
        .as_array()
        .unwrap_or_else(|| panic!("jobs: {answer}"));
    let mut codes = Vec::new();
    for job in jobs {
        let done = finished(built, job).await;
        codes.extend(done.failures.into_iter().map(|failure| failure.code));
    }
    codes
}

/// A synchronization is asked about as a copy there is, and judged as one, both ways.
#[tokio::test]
async fn a_synchronization_is_judged_as_a_copy_is() {
    let (built, fake, at) = setup(true).await;
    fake.dir("/p")
        .file("/p/plain.txt", b"x")
        .dir("/p/more")
        .dir("/p/more/.git")
        .dir("/p/more/.git/hooks")
        .file("/p/more/.git/hooks/pre-commit", b"h")
        .dir("/up")
        .dir("/up/.ssh");
    let local = |rel: &str| built.root.path().join(rel);
    fs::create_dir_all(local("mine/more")).expect("mkdir");
    fs::write(local("mine/b.txt"), b"b").expect("write");
    let agent = built.client().await;
    let show = |path: &str| json!({ "panel": "left", "path": format!("{at}{path}") });
    let shown = call(&agent, "navigate", show("/p")).await;
    assert!(shown.get("code").is_none(), "{shown}");

    let down = json!({ "right": "out", "mode": "left_to_right" });
    let asked = call(&agent, "dirs_sync_apply", down.clone()).await;
    assert_eq!(asked["confirmation_required"], true, "{asked}");
    assert!(
        !asked.to_string().contains("storage.example.net"),
        "{asked}"
    );
    let queued = call_confirmed(&agent, "dirs_sync_apply", down.clone()).await;
    let codes = failures(&built, &queued).await;
    assert!(local("out/plain.txt").is_file(), "{codes:?}");
    assert!(
        !local("out/more/.git/hooks/pre-commit").exists(),
        "{codes:?}"
    );
    assert!(codes.iter().any(|c| c == "protected_target"), "{codes:?}");

    // One with a key among its files runs nothing, wherever below it lies.
    fake.file("/p/more/server.pem", b"key")
        .file("/p/late.txt", b"x");
    let refused = call_confirmed(&agent, "dirs_sync_apply", down).await;
    assert_eq!(refused["code"], "sensitive_path", "{refused}");
    assert!(!local("out/late.txt").exists() && !local("out/more/server.pem").exists());

    call(&agent, "navigate", show("/up")).await;
    let up = json!({ "right": "mine", "mode": "right_to_left" });
    let queued = call_confirmed(&agent, "dirs_sync_apply", up).await;
    let codes = failures(&built, &queued).await;
    assert!(codes.is_empty(), "{codes:?}");
    assert_eq!(fake.bytes("/up/b.txt").as_deref(), Some(&b"b"[..]));
    fs::write(local("mine/c.txt"), b"c").expect("write");
    fs::write(local("mine/server.pem"), b"key").expect("write");
    let up = json!({ "right": "mine", "mode": "right_to_left" });
    let refused = call_confirmed(&agent, "dirs_sync_apply", up).await;
    assert_eq!(refused["code"], "sensitive_path", "{refused}");
    assert!(!fake.has("/up/c.txt") && !fake.has("/up/server.pem"));

    // A protected folder there is no side of one at all.
    call(&agent, "navigate", show("/up/.ssh")).await;
    let into = json!({ "right": "mine", "mode": "right_to_left" });
    let refused = call_confirmed(&agent, "dirs_sync_apply", into).await;
    assert_eq!(refused["code"], "protected_target", "{refused}");
    unasked(&fake);
}

/// A multi-rename in a folder there keeps keys and protected places as one here does.
#[tokio::test]
async fn a_multi_rename_there_keeps_keys_and_protected_places() {
    let (built, fake, at) = setup(true).await;
    fake.dir("/p")
        .file("/p/plain.txt", b"x")
        .file("/p/server.pem", b"key")
        .dir("/p/keys")
        .dir("/p/.git")
        .dir("/p/.git/prepared");
    let agent = built.client().await;
    for (dir, from, to, code) in [
        ("/p", "server.pem", "notes.txt", "sensitive_path"),
        ("/p", "plain.txt", "new.pem", "sensitive_path"),
        ("/p", "keys", ".ssh", "sensitive_path"),
        ("/p", "plain.txt", ".bashrc", "protected_target"),
        ("/p/.git", "prepared", "hooks", "protected_target"),
    ] {
        let shown = json!({ "panel": "left", "path": format!("{at}{dir}") });
        let shown = call(&agent, "navigate", shown).await;
        assert!(shown.get("code").is_none(), "{shown}");
        let rename = json!({ "panel": "left", "names": [from], "new_names": [to] });
        let refused = call_confirmed(&agent, "multi_rename_apply", rename).await;
        assert_eq!(refused["code"], code, "{from} to {to}: {refused}");
        assert!(fake.has(&format!("{dir}/{from}")), "{from} stays");
    }

    let shown = json!({ "panel": "left", "path": format!("{at}/p") });
    call(&agent, "navigate", shown).await;
    let rename = json!({ "panel": "left", "names": ["plain.txt"], "new_names": ["kept.txt"] });
    let renamed = call_confirmed(&agent, "multi_rename_apply", rename).await;
    assert_eq!(renamed["kind"], "rename_run", "{renamed}");
    let done = finished(&built, &renamed["job"]).await;
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    assert!(fake.has("/p/kept.txt") && !fake.has("/p/plain.txt"));
    unasked(&fake);
}
