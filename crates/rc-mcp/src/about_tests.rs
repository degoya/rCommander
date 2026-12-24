//! RC-130-31: an answer holds for the server its question named, in the window, for a code and
//! for a session's grant; the same name leading elsewhere by then runs nothing.

use std::{fs, time::Duration};

use rc_db::Db;
use rc_engine::{
    AuthMethod, Command, CommandClass, ConnectionDraft, ConnectionId, ConnectionKind,
    ConnectionPatch, McpAnswer, PanelId,
};
use rmcp::{ServiceExt as _, handler::server::wrapper::Parameters, schemars, tool, tool_router};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    RcMcpServer,
    answer::{ToolResult, json_result},
    ask::{Gate, ask},
    gate_settings::GateSettings,
    remote_ask::Remote,
    test_support::{Built, Fixture, call, person},
};

fn ftp(name: &str, host: &str) -> ConnectionDraft {
    ConnectionDraft {
        kind: ConnectionKind::Ftp,
        auth_method: AuthMethod::Anonymous,
        ..ConnectionDraft::new(name, host)
    }
}

async fn saved(db: &Db, draft: &ConnectionDraft) -> ConnectionId {
    let saved = db.create_connection(None, draft).await;
    saved.expect("the person saved it").id
}

/// `a.txt` in the root and two servers the person saved: `backup` and `other`.
async fn setup(codes: bool) -> (Built, ConnectionId, ConnectionId) {
    let fixture = Fixture::new();
    fs::write(fixture.root().join("a.txt"), b"a").expect("write");
    let fixture = if codes { fixture.with_codes() } else { fixture };
    let mut built = fixture.build().await;
    built.context.answer_within(Duration::from_secs(30));
    if !codes {
        built.engine.attach_window();
    }
    let backup = saved(&built.db, &ftp("backup", "a.example")).await;
    let other = saved(&built.db, &ftp("other", "b.example")).await;
    (built, backup, other)
}

/// `backup` is the name of the `other` server from now on.
async fn swap_names(db: Db, backup: ConnectionId, other: ConnectionId) {
    for (id, name) in [(backup, "old"), (other, "backup")] {
        let patch = ConnectionPatch {
            name: Some(name.to_owned()),
            ..ConnectionPatch::default()
        };
        db.update_connection(id, &patch).await.expect("renamed");
    }
}

fn copy() -> Value {
    json!({ "sources": ["a.txt"], "target": "ftp://backup/up" })
}

#[tokio::test]
async fn a_copy_allowed_for_one_server_does_not_go_to_another_of_its_name() {
    for answer in [McpAnswer::Allow, McpAnswer::AllowForSession] {
        let (built, backup, other) = setup(false).await;
        let agent = built.client().await;
        let meanwhile = swap_names(built.db.clone(), backup, other);
        let asked = person(&built.engine, answer, meanwhile);
        let refused = call(&agent, "ops_copy", copy()).await;
        assert_eq!(refused["code"], "target_changed", "{answer:?}: {refused}");
        let question = asked.await.expect("joins");
        let server = question.arguments.iter().find(|a| a.name == "remote_host");
        assert_eq!(
            server.map(|server| server.value.as_str()),
            Some("ftp://backup (a.example:21)")
        );
        assert!(built.engine.ops().jobs().is_empty(), "nothing queued");
        assert!(built.engine.mcp_grants().is_empty(), "nothing granted");
    }
}

#[tokio::test]
async fn a_code_for_one_server_asks_anew_about_another_of_its_name() {
    let (built, backup, other) = setup(true).await;
    let agent = built.client().await;
    let asked = call(&agent, "ops_copy", copy()).await;
    let mut again = copy();
    again["confirmation"] = asked["confirmation"].clone();
    swap_names(built.db.clone(), backup, other).await;
    let anew = call(&agent, "ops_copy", again).await;
    assert_eq!(anew["confirmation_required"], true, "{anew}");
    let shown = anew["arguments"].to_string();
    assert!(shown.contains("ftp://backup (b.example:21)"), "{anew}");
    assert!(built.engine.ops().jobs().is_empty(), "nothing queued");
}

/// A number keeps its connection, but not where that leads.
#[tokio::test]
async fn a_command_allowed_for_one_host_does_not_run_on_another() {
    let (built, _, _) = setup(false).await;
    let web = saved(&built.db, &ConnectionDraft::new("web", "web.example")).await;
    let gate = saved(&built.db, &ConnectionDraft::new("gate", "gate.example")).await;
    let agent = built.client().await;
    let host = ConnectionPatch {
        host: Some("staging.example".to_owned()),
        ..ConnectionPatch::default()
    };
    let user = ConnectionPatch {
        username: Some("root".to_owned()),
        ..ConnectionPatch::default()
    };
    let jump = ConnectionPatch {
        jump_id: Some(gate.0),
        ..ConnectionPatch::default()
    };
    for patch in [host, user, jump] {
        let db = built.db.clone();
        let changed = patch.clone();
        let asked = person(&built.engine, McpAnswer::AllowForSession, async move {
            db.update_connection(web, &changed).await.expect("changed");
        });
        let exec = json!({ "connection_id": web.0, "command": "uptime" });
        let refused = call(&agent, "ssh_exec", exec).await;
        assert_eq!(refused["code"], "target_changed", "{patch:?}: {refused}");
        asked.await.expect("joins");
        assert!(built.engine.mcp_grants().is_empty(), "nothing granted");
    }
}

/// A new host the person saved meanwhile is no other host.
#[tokio::test]
async fn a_new_host_known_by_the_time_of_the_answer_is_saved() {
    let (built, _, _) = setup(false).await;
    let agent = built.client().await;
    let db = built.db.clone();
    let asked = person(&built.engine, McpAnswer::Allow, async move {
        saved(&db, &ftp("first", "new.example")).await;
    });
    let new = json!({ "name": "second", "host": "new.example", "kind": "ftp", "auth_method": "anonymous" });
    let answer = call(&agent, "connections_save", new).await;
    assert_eq!(answer["name"], "second", "{answer}");
    asked.await.expect("joins");
}

/// The grant was looked up for one server, and by the time of the run the name is another's.
#[tokio::test]
async fn a_grant_for_one_server_does_not_run_on_another() {
    let (built, backup, other) = setup(false).await;
    let settings = GateSettings::load(&built.db).await.expect("settings");
    let server = Remote::of("ftp://backup (a.example:21)".to_owned());
    let engine = &built.engine;
    engine.allow_mcp_for_session("s1", "ops_copy", Some(server.grant()), None);
    let arguments = copy();
    let gate = || {
        ask(
            &built.context,
            &settings,
            "s1",
            "ops_copy",
            CommandClass::Write,
            arguments.as_object(),
            Some(&server),
        )
    };
    let granted = gate().await.expect("gates");
    assert!(matches!(granted, Gate::Run(Some(_))), "{granted:?}");
    swap_names(built.db.clone(), backup, other).await;
    let Gate::Answer(refused) = gate().await.expect("gates") else {
        panic!("refused");
    };
    assert_eq!(refused.is_error, Some(true));
}

#[derive(Deserialize, schemars::JsonSchema)]
struct HeldParams {
    #[serde(default)]
    panel: Option<String>,
}

#[tool_router(router = held_test_router, vis = "pub(crate)")]
impl RcMcpServer {
    /// Under the name of a tool that writes where the other panel shows.
    #[tool(
        name = "ops_copy",
        description = "Test only: moves the right panel and answers what the call holds of both."
    )]
    async fn test_held(&self, Parameters(params): Parameters<HeldParams>) -> ToolResult {
        let engine = &self.context.engine;
        let docs = Command::Navigate {
            panel: Some(PanelId::Right),
            path: "docs".to_owned(),
        };
        engine.dispatch(docs).await.expect("navigates");
        json_result(&json!({
            "panel": params.panel,
            "folder": engine.mcp_folder(PanelId::Right).path,
            "shows": engine.panel(PanelId::Right).path.path,
        }))
    }
}

/// A copy no question is asked about runs on the panels it was judged on: its own named, and
/// both folders pinned before the tool starts.
#[tokio::test]
async fn an_unasked_copy_is_held_to_the_panels_it_was_judged_on() {
    let fixture = Fixture::new();
    fs::create_dir(fixture.root().join("docs")).expect("mkdir");
    let built = fixture.build().await;
    let root = built.root.path().display().to_string();
    let docs = built.root.path().join("docs").display().to_string();
    let (server_side, client_side) = tokio::io::duplex(64 * 1024);
    let server = RcMcpServer::with_router(built.context.clone(), RcMcpServer::held_test_router());
    tokio::spawn(async move {
        if let Ok(running) = server.serve(server_side).await {
            let _ = running.waiting().await;
        }
    });
    let agent = ().serve(client_side).await.expect("client");
    let ran = call(&agent, "ops_copy", json!({})).await;
    assert_eq!(ran["shows"], json!(docs), "{ran}");
    assert_eq!(ran["folder"], json!(root), "{ran}");
    assert_eq!(ran["panel"], "left", "{ran}");
}
