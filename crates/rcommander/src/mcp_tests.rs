//! The acceptance check of RC-010-01: an agent's `navigate`, over HTTP and over stdio, moves the
//! panel the window shows.

use std::{fs, path::PathBuf};

use rc_db::Db;
use rc_engine::PanelId;
use rc_mcp::{HttpHandle, McpToken, instance, proxy_io};
use rmcp::{
    RoleClient, ServiceExt as _,
    model::CallToolRequestParams,
    service::RunningService,
    transport::{
        StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use serde_json::json;
use tempfile::TempDir;

use rc_mcp::config::{ENABLED_KEY, PORT_KEY};

use super::{McpServer, McpStatus, launch, restart, start};
use crate::app::harness::Harness;
use crate::app::harness::headless_engine;

/// The app over `root/` (with `docs/a.txt`), its MCP server started as the window starts it.
struct Running {
    root: TempDir,
    harness: Harness,
    db: Db,
    handle: HttpHandle,
}

impl Running {
    fn instance_file(&self) -> PathBuf {
        self.root.path().join("data").join(instance::INSTANCE_FILE)
    }

    fn docs(&self) -> PathBuf {
        self.root.path().join("docs")
    }

    fn left_path(&self) -> PathBuf {
        self.harness.app.pane(PanelId::Left).state.path.path.clone()
    }
}

async fn running() -> Running {
    let root = tempfile::tempdir().expect("temp dir");
    fs::create_dir(root.path().join("docs")).expect("mkdir");
    fs::write(root.path().join("docs").join("a.txt"), b"a").expect("write");
    let engine = headless_engine(root.path()).await;
    let db = Db::open_in_memory().await.expect("db");
    let harness = Harness::new(engine.clone());
    let instance_file = root.path().join("data").join(instance::INSTANCE_FILE);
    let (handle, status) = start(engine, db.clone(), Some(instance_file)).await;
    let handle = handle.expect("the server runs");
    assert_eq!(status, McpStatus::Serving(handle.addr()));
    Running {
        root,
        harness,
        db,
        handle,
    }
}

async fn navigate(client: &RunningService<RoleClient, ()>, path: &str) {
    let arguments = json!({ "path": path });
    // Whether it worked shows in the panel; that is what the tests look at.
    let _answer = client
        .call_tool(
            CallToolRequestParams::new("navigate".to_owned())
                .with_arguments(arguments.as_object().cloned().unwrap_or_default()),
        )
        .await
        .expect("navigate answers");
}

#[tokio::test]
async fn an_agents_navigate_over_http_moves_the_panel_on_screen() {
    let mut running = running().await;
    assert_eq!(running.left_path(), running.root.path());
    let token = McpToken::load_or_create(&running.db)
        .await
        .expect("the server's token");
    let transport = StreamableHttpClientTransport::from_config(
        StreamableHttpClientTransportConfig::with_uri(running.handle.mcp_url())
            .auth_header(token.expose().to_owned()),
    );
    let client = ().serve(transport).await.expect("client");
    navigate(&client, "docs").await;

    running.harness.settle().await;
    assert_eq!(running.left_path(), running.docs());
    assert_eq!(
        running.harness.app.pane(PanelId::Left).entries()[0].name,
        "a.txt"
    );
    client.cancel().await.expect("closes");
    running.handle.shutdown().await.expect("stops");
}

/// `rcommander mcp` from WSL forwards stdio to the running app; this is that path.
#[tokio::test]
async fn an_agents_navigate_over_stdio_moves_the_panel_on_screen() {
    let mut running = running().await;
    let target = instance::read(&running.instance_file()).expect("the instance file");
    let (client_side, proxy_side) = tokio::io::duplex(64 * 1024);
    let (read, write) = tokio::io::split(proxy_side);
    let proxy = tokio::spawn(async move { proxy_io(&target, read, write).await });
    let client = ().serve(client_side).await.expect("client");
    navigate(&client, "docs").await;

    running.harness.settle().await;
    assert_eq!(running.left_path(), running.docs());
    client.cancel().await.expect("closes");
    proxy.await.expect("joins").expect("the proxy ends cleanly");
    let instance_file = running.instance_file();
    running.handle.shutdown().await.expect("stops");
    assert!(!instance_file.exists(), "the instance file goes with it");
}

#[tokio::test]
async fn the_setting_switches_the_server_off() {
    let root = tempfile::tempdir().expect("temp dir");
    let engine = headless_engine(root.path()).await;
    let db = Db::open_in_memory().await.expect("db");
    db.set(ENABLED_KEY, &false).await.expect("stored");
    let (handle, status) = start(engine, db, None).await;
    assert!(handle.is_none());
    assert_eq!(status, McpStatus::Off);
}

#[tokio::test]
async fn a_port_in_use_leaves_the_app_running_and_says_why() {
    let root = tempfile::tempdir().expect("temp dir");
    let engine = headless_engine(root.path()).await;
    let taken = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = taken.local_addr().expect("its address").port();
    let db = Db::open_in_memory().await.expect("db");
    db.set(PORT_KEY, &port).await.expect("stored");
    let (handle, status) = start(engine, db.clone(), None).await;
    assert!(handle.is_none());
    let McpStatus::Failed(reason) = status else {
        panic!("a failure, got {status:?}");
    };
    let token = McpToken::load_or_create(&db).await.expect("token");
    assert!(
        !reason.contains(token.expose()),
        "the reason never carries the token"
    );
}

/// The acceptance check of RC-010-09: switched off in the dialog, the endpoint stops answering
/// at once, without a restart of the app.
#[tokio::test]
async fn switched_off_the_endpoint_stops_answering() {
    let root = tempfile::tempdir().expect("temp dir");
    let engine = headless_engine(root.path()).await;
    let db = Db::open_in_memory().await.expect("db");
    let (handle, status) = start(engine.clone(), db.clone(), None).await;
    let McpStatus::Serving(addr) = status else {
        panic!("serving, got {status:?}");
    };
    tokio::net::TcpStream::connect(addr)
        .await
        .expect("the endpoint answers");
    let server: McpServer = std::sync::Arc::new(std::sync::Mutex::new(handle));

    db.set(ENABLED_KEY, &false).await.expect("stored");
    let status = restart(server.clone(), engine, db, None).await;
    assert_eq!(status, McpStatus::Off);
    assert!(server.lock().expect("lock").is_none());
    assert!(
        tokio::net::TcpStream::connect(addr).await.is_err(),
        "nothing listens any more"
    );
}

/// RC-080-66: with `mcp.token.rotate_on_start` on, each app start writes a new token into the
/// instance file and the old one stops working; off, as before, the token stays.
#[tokio::test]
async fn each_start_writes_a_new_token_only_where_the_setting_asks() {
    let root = tempfile::tempdir().expect("temp dir");
    let engine = headless_engine(root.path()).await;
    let db = Db::open_in_memory().await.expect("db");
    let file = root.path().join("data").join(instance::INSTANCE_FILE);
    let started = |db: Db| {
        let (engine, file) = (engine.clone(), file.clone());
        async move {
            let (handle, _) = launch(engine, db, Some(file.clone())).await;
            let handle = handle.expect("the server runs");
            let written = instance::read(&file).expect("instance file");
            (handle, written)
        }
    };

    let (handle, first) = started(db.clone()).await;
    handle.shutdown().await.expect("stops");
    let (handle, kept) = started(db.clone()).await;
    assert_eq!(kept.token, first.token, "off: the token stays");
    handle.shutdown().await.expect("stops");

    db.set(rc_engine::settings::MCP_TOKEN_ROTATE_ON_START_KEY, &true)
        .await
        .expect("stored");
    let (handle, renewed) = started(db.clone()).await;
    assert_ne!(renewed.token, first.token, "on: a new token");
    assert!(instance::probe(&renewed).await);
    let old = instance::Instance {
        token: first.token.clone(),
        ..renewed.clone()
    };
    assert!(!instance::probe(&old).await, "the old token stops working");
    handle.shutdown().await.expect("stops");
}

/// RC-130-21: with the server switched off a guarded job of a saved list still finds its guards:
/// a plain file is copied, a key is not; nothing serves.
#[tokio::test]
async fn a_saved_list_runs_with_the_server_switched_off() {
    use rc_engine::{Command, ErrorPolicy, JobKind, JobOptions, Outcome, VfsPath};
    use rc_ops::JobSpec;

    let root = tempfile::tempdir().expect("temp dir");
    let at = |rel: &str| root.path().join(rel);
    fs::create_dir(at(".ssh")).expect("mkdir");
    fs::write(at(".ssh/id_rsa"), b"key").expect("write");
    fs::write(at("a.txt"), b"a").expect("write");
    let engine = headless_engine(root.path()).await;
    let db = Db::open_in_memory().await.expect("db");
    db.set(ENABLED_KEY, &false).await.expect("stored");
    assert!(engine.attach_db(db.clone()));
    let entries = ["a.txt", ".ssh/id_rsa"].map(|source| {
        let spec = JobSpec {
            kind: JobKind::Copy {
                sources: vec![VfsPath::local(at(source))],
                target: VfsPath::local(at("out")),
            },
            options: JobOptions {
                on_error: ErrorPolicy::Skip,
                read_guarded: true,
                ..JobOptions::default()
            },
        };
        serde_json::to_string(&spec).expect("json")
    });
    db.save_queue("Later", true, &entries).await.expect("saved");

    // As the app starts: the lists first, then the server.
    let restored = engine.restore_queue_lists().await.expect("restored");
    let (handle, status) = launch(engine.clone(), db, None).await;
    assert!(handle.is_none());
    assert_eq!(status, McpStatus::Off);
    let [Outcome::QueueLoaded { list, jobs, .. }] = restored.as_slice() else {
        panic!("one list, got {restored:?}");
    };
    engine
        .dispatch(Command::QueueStart { list: list.id })
        .await
        .expect("started");
    for (job, code) in jobs.iter().zip([None, Some("sensitive_path")]) {
        let wait = engine.ops().wait(job.id);
        let done = tokio::time::timeout(std::time::Duration::from_secs(10), wait)
            .await
            .expect("in time")
            .expect("known");
        let failed = done.failures.first().map(|failure| failure.code.as_str());
        assert_eq!(failed, code, "{done:?}");
    }
    assert!(at("out").join("a.txt").is_file());
    assert!(!at("out").join("id_rsa").exists());
}
