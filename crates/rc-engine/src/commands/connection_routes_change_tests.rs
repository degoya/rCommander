//! Panels, transfers and imports after a connection changed (RC-130-23), over SFTP and FTP
//! against in-process servers: a panel leaves the old server, a copy under way ends there, and
//! an import counts as a change in the window does.

use std::time::Duration;

use rc_db::connections::{ImportCandidate, ImportStatus, ImportTarget};
use rc_ops::{JobOptions, JobState};
use rc_remote::{
    OfferedKey,
    ftp::test_server::{self, Options as FtpOptions, TestServer as FtpServer},
    testkit::{PASSWORD, ServerOptions, SftpServe, TestServer, host_key_a},
    trust,
};
use rc_vfs::BackendId;

use crate::{
    AuthMethod, Command, ConnectionDraft, ConnectionId, ConnectionKind, ConnectionPatch, Engine,
    Outcome, PanelId, SecretKind, SecretParam, TransferRequest,
    remote::sftp::tests::{Harness, harness},
    test_support::{connection_with_password, expect_job, store_secret},
};

/// Another SSH server with a home of its own, its key trusted.
async fn second_server(engine: &Engine) -> (tempfile::TempDir, TestServer) {
    let served = tempfile::tempdir().expect("served");
    std::fs::create_dir_all(served.path().join("home/tester")).expect("home");
    std::fs::write(served.path().join("home/tester/big.bin"), b"another").expect("file");
    let mut serve = SftpServe::new(served.path());
    serve.home = "/home/tester".to_owned();
    let server = TestServer::start(ServerOptions {
        sftp: Some(serve),
        ..ServerOptions::new(host_key_a())
    })
    .await;
    let offered = OfferedKey::from_public_key(host_key_a().public_key()).expect("a key");
    let db = engine.db().expect("db");
    trust::trust(db, "127.0.0.1", server.port, offered)
        .await
        .expect("trusted");
    (served, server)
}

/// A click on the server's drive button in the right panel.
async fn open_right(engine: &Engine, id: ConnectionId) {
    engine
        .dispatch(Command::ChangeDrive {
            panel: Some(PanelId::Right),
            drive: format!("server:{id}"),
        })
        .await
        .expect("the server opens");
    assert_eq!(shown_right(engine).connection_id(), Some(id.0));
}

fn shown_right(engine: &Engine) -> BackendId {
    engine.panel(PanelId::Right).path.backend
}

async fn change(engine: &Engine, id: ConnectionId, patch: ConnectionPatch) {
    engine
        .dispatch(Command::UpdateConnection { id, patch })
        .await
        .expect("changed");
}

fn port(port: u16) -> ConnectionPatch {
    ConnectionPatch {
        port: Some(i64::from(port)),
        ..ConnectionPatch::default()
    }
}

fn renamed() -> ConnectionPatch {
    ConnectionPatch {
        name: Some("renamed".to_owned()),
        ..ConnectionPatch::default()
    }
}

#[tokio::test]
async fn a_panel_leaves_the_old_sftp_server() {
    let base = harness().await;
    let engine = &base.engine;
    let (_served, two) = second_server(engine).await;
    open_right(engine, base.id).await;
    change(engine, base.id, renamed()).await;
    assert_eq!(shown_right(engine), BackendId::sftp(base.id.0));

    change(engine, base.id, port(two.port)).await;
    assert_eq!(shown_right(engine), BackendId::Local);
    open_right(engine, base.id).await;
    assert_eq!((base.server.accepts(), two.accepts()), (1, 1));
}

/// Not knowing where the connection leads is no reason to throw a panel out.
#[tokio::test]
async fn a_route_that_does_not_read_changes_nothing() {
    let base = harness().await;
    let engine = &base.engine;
    open_right(engine, base.id).await;
    let before = engine.open_routes().await;
    engine.db().expect("db").clone().close().await;
    engine.connections_changed(&[], before).await;
    assert_eq!(shown_right(engine), BackendId::sftp(base.id.0));
    assert!(engine.ssh_session(base.id).is_some(), "the session stays");
}

#[tokio::test]
async fn a_panel_leaves_the_old_ftp_server() {
    let base = harness().await;
    let engine = &base.engine;
    let one = FtpServer::start(FtpOptions::default()).await;
    let two = FtpServer::start(FtpOptions::default()).await;
    let draft = ConnectionDraft {
        kind: ConnectionKind::Ftp,
        port: Some(i64::from(one.port)),
        username: Some("tester".to_owned()),
        auth_method: AuthMethod::Password,
        ..ConnectionDraft::new("files", "127.0.0.1")
    };
    let id = connection_with_password(engine, draft, test_server::PASSWORD).await;
    let backend = BackendId::Ftp {
        connection_id: id.0,
    };
    open_right(engine, id).await;
    let began = engine.ops().server_of(&backend).expect("named");
    change(engine, id, renamed()).await;
    assert_eq!(shown_right(engine), backend);

    change(engine, id, port(two.port)).await;
    assert_eq!(shown_right(engine), BackendId::Local);
    open_right(engine, id).await;
    assert_eq!(two.passwords_received(), 1);
    // What a transfer compares before it goes on after a lost connection.
    let now = engine.ops().server_of(&backend).expect("named");
    assert_ne!(began, now);
}

/// The copy holds the old server's session until it ended; the session then closes, long before
/// its idle time.
#[tokio::test]
async fn a_copy_under_way_ends_on_the_old_server() {
    let base: Harness = harness().await;
    let engine = &base.engine;
    let (_served, two) = second_server(engine).await;
    let data: Vec<u8> = (0..8_usize * 1024 * 1024)
        .map(|index| u8::try_from(index % 251).expect("below 251"))
        .collect();
    std::fs::write(base.served.path().join("home/tester/big.bin"), &data).expect("file");
    open_right(engine, base.id).await;
    let old = engine.session(base.id, true).await.expect("open");
    let queued = engine
        .dispatch(Command::OpsCopy(TransferRequest {
            panel: Some(PanelId::Right),
            sources: vec!["big.bin".to_owned()],
            target: None,
            options: JobOptions::default(),
            rename_mask: None,
        }))
        .await
        .expect("queued");
    let job = expect_job(queued).id;
    engine.ops().pause(job).expect("under way");

    change(engine, base.id, port(two.port)).await;
    assert!(!old.session.is_closed(), "the copy holds it");
    engine.ops().resume(job).expect("resumed");
    let done = engine.ops().wait(job).await.expect("known");
    assert_eq!(done.state, JobState::Completed, "{done:?}");
    let local = engine.panel(PanelId::Left).path.path.join("big.bin");
    assert!(std::fs::read(local).expect("copied") == data);
    assert_eq!((base.server.accepts(), two.accepts()), (1, 0));
    tokio::time::timeout(Duration::from_secs(10), old.session.closed())
        .await
        .expect("closed once the copy ended");
}

/// An import that moves a connection does what the form does: a session on the new server, no
/// panel on the old one, no permission of an agent left.
#[tokio::test]
async fn an_import_that_moves_a_connection_counts_as_a_change() {
    let base = harness().await;
    let engine = &base.engine;
    let (_served, two) = second_server(engine).await;
    let target = ImportTarget::RootPath(vec!["Imported".to_owned()]);
    let candidate = |port: u16| ImportCandidate {
        key: "web".to_owned(),
        selected: true,
        draft: ConnectionDraft {
            port: Some(i64::from(port)),
            username: Some("tester".to_owned()),
            ..ConnectionDraft::new("web", "127.0.0.1")
        },
    };
    let made = engine
        .import_group("test", &target, &mut [candidate(base.server.port)], false)
        .await
        .expect("imported");
    let ImportStatus::Created { id } = made.statuses[0] else {
        panic!("created: {made:?}");
    };
    engine
        .dispatch(store_secret(
            id,
            SecretKind::Password,
            SecretParam::from(PASSWORD),
        ))
        .await
        .expect("password stored");
    open_right(engine, id).await;
    let grant = format!("connection_id={}", id.0);
    engine.allow_mcp_for_session("s", "ssh_exec", Some(grant.clone()), None);

    let moved = engine
        .import_group("test", &target, &mut [candidate(two.port)], false)
        .await
        .expect("imported again");
    assert_eq!(moved.statuses, [ImportStatus::Updated { id }]);
    assert_eq!(shown_right(engine), BackendId::Local);
    assert!(!engine.mcp_allowed_for_session("s", "ssh_exec", Some(&grant)));
    let connected = engine.dispatch(Command::ConnectSession { id }).await;
    assert!(matches!(connected, Ok(Outcome::Session(_))));
    assert_eq!((base.server.accepts(), two.accepts()), (1, 1));
}
