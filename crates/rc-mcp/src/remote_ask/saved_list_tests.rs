//! RC-130-31: loading a saved transfer list asks about the servers its jobs write to, and loads
//! the list that was asked about only.

use std::{path::PathBuf, time::Duration};

use rc_engine::{
    AuthMethod, BackendId, ConnectionDraft, ConnectionKind, JobKind, JobOptions, McpAnswer, VfsPath,
};
use serde_json::json;

use crate::test_support::{Built, Fixture, call, person};

/// The FTP connection `name` to `<name>.example`.
async fn server(built: &Built, name: &str) -> BackendId {
    let draft = ConnectionDraft {
        kind: ConnectionKind::Ftp,
        auth_method: AuthMethod::Anonymous,
        ..ConnectionDraft::new(name, format!("{name}.example"))
    };
    let saved = built.db.create_connection(None, &draft).await;
    BackendId::Ftp {
        connection_id: saved.expect("the person saved it").id.0,
    }
}

/// A saved copy of `a.txt` into the folder `up` of `backend`.
fn copy_to(built: &Built, backend: &BackendId) -> String {
    let up = match backend {
        BackendId::Local => built.root.path().join("up"),
        _ => PathBuf::from("/up"),
    };
    let kind = JobKind::Copy {
        sources: vec![VfsPath::local(built.root.path().join("a.txt"))],
        target: VfsPath {
            backend: backend.clone(),
            path: up,
        },
    };
    json!({ "kind": kind, "options": JobOptions::default() }).to_string()
}

/// The list `Nightly` with a copy to each of `targets`, saved under one id.
async fn saved(built: &Built, targets: &[&BackendId]) -> i64 {
    let texts: Vec<String> = targets.iter().map(|to| copy_to(built, to)).collect();
    let saved = built.db.save_queue("Nightly", false, &texts).await;
    saved.expect("saved").id
}

#[tokio::test]
async fn loading_a_list_asks_about_every_server_it_writes_to() {
    let built = Fixture::new().with_codes().build().await;
    let one = server(&built, "one").await;
    let two = server(&built, "two").await;
    let here = BackendId::Local;
    let agent = built.client().await;
    for (targets, host) in [
        (vec![&one, &one], "ftp://one (one.example:21)"),
        (
            vec![&here, &one, &two],
            "2 servers: ftp://one (one.example:21), ftp://two (two.example:21)",
        ),
    ] {
        let id = saved(&built, &targets).await;
        let before = built.engine.ops().jobs().len();
        let asked = call(&agent, "queue_load", json!({ "saved": id })).await;
        assert_eq!(asked["confirmation_required"], true, "{asked}");
        let shown = asked["arguments"].as_array().expect("arguments");
        let named = |name: &str| {
            let found = shown.iter().find(|argument| argument["name"] == name);
            found.map(|argument| argument["value"].clone())
        };
        assert_eq!(named("remote_host"), Some(json!(host)), "{asked}");
        assert_eq!(named("item_name"), Some(json!("Nightly")), "{asked}");
        assert_eq!(built.engine.ops().jobs().len(), before, "nothing queued");

        let confirmed = json!({ "saved": id, "confirmation": asked["confirmation"] });
        let loaded = call(&agent, "queue_load", confirmed).await;
        let jobs = loaded["jobs"].as_array().map(Vec::len);
        assert_eq!(jobs, Some(targets.len()), "{loaded}");
        for job in built.engine.ops().jobs() {
            let _ = built.engine.ops().cancel(job.id);
        }
    }
}

#[tokio::test]
async fn a_list_that_stays_on_this_machine_loads_unasked() {
    let built = Fixture::new().build().await;
    let id = saved(&built, &[&BackendId::Local]).await;
    let agent = built.client().await;
    let loaded = call(&agent, "queue_load", json!({ "saved": id })).await;
    assert_eq!(loaded["list"]["started"], false, "{loaded}");
    assert_eq!(loaded["jobs"].as_array().map(Vec::len), Some(1), "{loaded}");
}

#[tokio::test]
async fn a_list_saved_again_during_the_question_is_not_loaded() {
    let mut built = Fixture::new().build().await;
    built.context.answer_within(Duration::from_secs(30));
    built.engine.attach_window();
    let one = server(&built, "one").await;
    let two = server(&built, "two").await;
    let agent = built.client().await;
    // To another server, and to the same one with one more job.
    for (after, code) in [
        (vec![&two], "target_changed"),
        (vec![&one, &one], "queue_changed"),
    ] {
        let id = saved(&built, &[&one]).await;
        let texts: Vec<String> = after.iter().map(|to| copy_to(&built, to)).collect();
        let db = built.db.clone();
        let asked = person(&built.engine, McpAnswer::Allow, async move {
            let again = db.save_queue("Nightly", false, &texts).await;
            assert_eq!(again.expect("saved again").id, id);
        });
        let refused = call(&agent, "queue_load", json!({ "saved": id })).await;
        assert_eq!(refused["code"], code, "{refused}");
        asked.await.expect("joins");
        assert!(built.engine.ops().jobs().is_empty(), "nothing queued");
    }
}
