use std::{fs, path::Path, sync::Arc, time::Duration};

use rc_engine::settings::{MCP_CODE_MODE_KEY, SCAN_ENABLED_KEY};
use rc_scan::{Reason, Scanner, testing::FakeScanner};
use rmcp::{RoleClient, service::RunningService};
use serde_json::{Value, json};

use crate::test_support::{Built, Fixture, call, call_confirmed};

/// What stands in the checked files and nowhere else.
const CANARY: &str = "canary-51c0d2";

/// `a.txt`, a folder `mixed` with a key store in it, and a scripted scanner; the virus check as
/// delivered.
async fn set_up(scanner: FakeScanner) -> (Built, Arc<FakeScanner>) {
    let fixture = Fixture::new().with_codes();
    let root = fixture.root();
    fs::write(root.join("a.txt"), CANARY).expect("write");
    fs::create_dir_all(root.join("mixed/.ssh")).expect("mkdir");
    fs::write(root.join("mixed/b.txt"), CANARY).expect("write");
    fs::write(root.join("mixed/.ssh/id_ed25519"), CANARY).expect("write");
    let built = fixture.build().await;
    let scanner = Arc::new(scanner);
    assert!(
        built
            .engine
            .use_scanner(Arc::clone(&scanner) as Arc<dyn Scanner>)
    );
    (built, scanner)
}

async fn switch(built: &Built, on: bool) {
    built.db.set(SCAN_ENABLED_KEY, &on).await.expect("switched");
}

async fn is_listed(client: &RunningService<RoleClient, ()>) -> bool {
    let tools = client.list_all_tools().await.expect("tools");
    tools.iter().any(|tool| tool.name == "files_scan")
}

/// The job of `answer` once it has finished, as `ops_list` shows it.
async fn finished(client: &RunningService<RoleClient, ()>, answer: &Value) -> Value {
    let id = answer["id"]
        .as_u64()
        .unwrap_or_else(|| panic!("a job: {answer}"));
    for _ in 0..1000 {
        let listed = call(client, "ops_list", json!({ "job": id })).await;
        let job = listed["jobs"].get(0).unwrap_or(&listed).clone();
        if job["state"] == "completed" {
            return job;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("job {id} did not finish");
}

/// Off, the tool is not listed, not described to a program, and a call says that it is off - a
/// program's as well. On, it is there at once.
#[tokio::test]
async fn switched_off_there_is_no_tool() {
    let (built, scanner) = set_up(FakeScanner::default()).await;
    built
        .db
        .set(MCP_CODE_MODE_KEY, &true)
        .await
        .expect("code mode");
    let client = built.client().await;
    let arguments = json!({ "paths": ["a.txt"] });
    let program = json!({
        "code": "try { return await rc.call(\"files_scan\", {paths: [\"a.txt\"]}); } \
                 catch (error) { return error.code; }"
    });
    assert!(!is_listed(&client).await);
    let refused = call(&client, "files_scan", arguments.clone()).await;
    assert_eq!(refused["code"], "scan_off", "{refused}");
    let run = call(&client, "code_execute", program.clone()).await;
    assert_eq!(run["result"], "scan_off", "{run}");
    let api = call(&client, "code_api", json!({})).await;
    assert!(!api.to_string().contains("files_scan"), "{api}");
    assert!(!scanner.touched());

    switch(&built, true).await;
    assert!(is_listed(&client).await);
    let api = call(&client, "code_api", json!({})).await;
    assert!(api.to_string().contains("files_scan"), "{api}");
    let queued = call(&client, "files_scan", arguments).await;
    finished(&client, &queued).await;
    assert_eq!(scanner.asked().len(), 1);

    switch(&built, false).await;
    assert!(!is_listed(&client).await);
}

/// Neither the answers nor the audit log hold a file's content.
#[tokio::test]
async fn nothing_of_the_content_is_answered_or_logged() {
    let (built, scanner) = set_up(FakeScanner::default()).await;
    switch(&built, true).await;
    let client = built.client().await;
    let queued = call(&client, "files_scan", json!({ "paths": ["a.txt"] })).await;
    let job = finished(&client, &queued).await;
    assert_eq!(scanner.asked().len(), 1);
    let text = job.to_string();
    assert!(text.contains("a.txt") && text.contains("clear"), "{text}");
    assert!(!text.contains(CANARY) && !queued.to_string().contains(CANARY));
    let rows = built.db.mcp_audit_log(None, 50).await.expect("log");
    assert!(rows.iter().any(|row| row.tool == "files_scan"));
    assert!(rows.iter().all(|row| !row.arguments.contains(CANARY)));
}

/// A key store is refused when it is named and left out when it lies in a named folder.
#[tokio::test]
async fn keys_are_not_read() {
    let (built, scanner) = set_up(FakeScanner::default()).await;
    switch(&built, true).await;
    let client = built.client().await;
    for path in ["mixed/.ssh", "mixed/.ssh/id_ed25519"] {
        let refused = call(&client, "files_scan", json!({ "paths": ["a.txt", path] })).await;
        assert_eq!(refused["code"], "sensitive_path", "{path}: {refused}");
    }
    assert!(!scanner.touched());

    let queued = call(&client, "files_scan", json!({ "paths": ["mixed"] })).await;
    let job = finished(&client, &queued).await;
    let asked: Vec<String> = scanner.asked().into_iter().map(|had| had.name).collect();
    assert_eq!(asked, ["b.txt"]);
    assert!(job.to_string().contains("kept_from_agents"), "{job}");
}

#[tokio::test]
async fn it_checks_named_files_of_this_computer_only() {
    let (built, scanner) = set_up(FakeScanner::default()).await;
    switch(&built, true).await;
    let client = built.client().await;
    let none = call(&client, "files_scan", json!({ "paths": [] })).await;
    assert_eq!(none["code"], "no_sources", "{none}");

    let server = json!({
        "name": "nas", "host": "127.0.0.1", "kind": "ftp", "auth_method": "anonymous"
    });
    call_confirmed(&client, "connections_create", server).await;
    let refused = call(
        &client,
        "files_scan",
        json!({ "paths": ["a.txt", "ftp://nas/pub/x"] }),
    )
    .await;
    assert_eq!(refused["code"], "scan_local_only", "{refused}");
    assert!(!scanner.touched());
}

/// An archive on this computer is looked into on request; a key packed into it stays unread, and an
/// encrypted one is not called clear.
#[tokio::test]
async fn it_looks_into_archives_of_this_computer() {
    let (built, scanner) = set_up(FakeScanner::default()).await;
    switch(&built, true).await;
    let client = built.client().await;
    for name in ["tree.zip", "encrypted-aes.zip"] {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../rc-vfs/tests/fixtures/archives")
            .join(name);
        fs::copy(fixture, built.root.path().join(name)).expect("copied");
    }
    let one = json!({ "paths": ["tree.zip"], "archives": true });
    let queued = call(&client, "files_scan", one).await;
    let job = finished(&client, &queued).await;
    assert!(job.to_string().contains("/docs/readme.md"), "{job}");
    // The archive and its eight files.
    assert_eq!(scanner.asked().len(), 9);

    let locked = json!({ "paths": ["encrypted-aes.zip"] });
    let queued = call(&client, "files_scan", locked).await;
    let job = finished(&client, &queued).await;
    let counts = &job["report"]["report"]["counts"];
    assert_eq!(counts["clear"], 0, "{job}");
    assert_eq!(counts["reasons"][0]["reason"], "encrypted", "{job}");
}

#[tokio::test]
async fn without_a_scanner_it_says_why() {
    for reason in [
        Reason::NoScanner,
        Reason::ScannerRefused,
        Reason::ScannerTimeout,
        Reason::ScannerAnswer,
    ] {
        let (built, _scanner) = set_up(FakeScanner::missing(reason)).await;
        switch(&built, true).await;
        let client = built.client().await;
        let refused = call(&client, "files_scan", json!({ "paths": ["a.txt"] })).await;
        assert_eq!(refused["code"], "scan_no_scanner", "{refused}");
        assert_eq!(refused["reason"], reason.code(), "{refused}");
    }
}

/// Files of credentials and rCommander's own data - by their name, a copy of the database by its
/// content - are refused when they are named, also behind a link, and left out of a named folder.
#[tokio::test]
async fn credentials_and_rcommanders_own_data_are_not_read() {
    let (built, scanner) = set_up(FakeScanner::default()).await;
    switch(&built, true).await;
    let client = built.client().await;
    let root = built.root.path();
    let work = root.join("work");
    fs::create_dir(&work).expect("mkdir");
    fs::write(work.join("plain.txt"), "harmless").expect("write");
    let named = [
        ".env",
        ".env.local",
        "rcommander.db",
        "rcommander.db-wal",
        "mcp-instance.json",
    ];
    for name in named {
        fs::write(work.join(name), CANARY).expect("write");
    }
    let database = root.join("database.bin");
    rc_db::Db::open(&database)
        .await
        .expect("a database")
        .close()
        .await;
    fs::copy(&database, work.join("notes.bin")).expect("copied");

    let mut kept: Vec<String> = named.iter().map(|name| format!("work/{name}")).collect();
    kept.push("work/notes.bin".to_owned());
    let left_out = kept.len();
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(work.join(".env"), root.join("env.txt")).expect("link");
        symlink(work.join("notes.bin"), root.join("notes.txt")).expect("link");
        symlink(&work, root.join("linked")).expect("link");
        for path in [
            "env.txt",
            "notes.txt",
            "linked/.env",
            "linked/rcommander.db",
            "linked/notes.bin",
        ] {
            kept.push(path.to_owned());
        }
    }
    for path in &kept {
        let refused = call(&client, "files_scan", json!({ "paths": ["a.txt", path] })).await;
        assert_eq!(refused["code"], "sensitive_path", "{path}: {refused}");
    }
    assert!(!scanner.touched());

    let queued = call(&client, "files_scan", json!({ "paths": ["work"] })).await;
    let job = finished(&client, &queued).await;
    let asked: Vec<String> = scanner.asked().into_iter().map(|had| had.name).collect();
    assert_eq!(asked, ["plain.txt"]);
    let counts = &job["report"]["report"]["counts"];
    assert_eq!(counts["clear"], 1, "{job}");
    assert_eq!(counts["unchecked"], left_out, "{job}");
    assert_eq!(counts["reasons"][0]["reason"], "kept_from_agents", "{job}");
    assert_eq!(counts["reasons"][0]["files"], left_out, "{job}");
    assert!(!job.to_string().contains(CANARY), "{job}");
}
