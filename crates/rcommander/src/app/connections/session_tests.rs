//! Ctrl+Shift+F, Test, and the login-script editor over the manager, through `apply` and a real
//! engine on an in-memory database.

use rc_engine::{
    AuthMethod, AuthUsed, Command, ConnectionDraft, ConnectionId, ConnectionKind, FtpTestReport,
    OfferedKey, Outcome, PanelView, SessionTestReport, VfsPath,
};
use rc_vfs::BackendId;
use tempfile::TempDir;

use super::super::ConnMsg;
use crate::app::harness::chord;
use crate::{
    app::{Effect, Message, harness::Harness},
    i18n::{error_text, t},
};

async fn harness() -> (TempDir, Harness) {
    Harness::temp_with_db().await
}

#[tokio::test]
async fn ctrl_shift_f_closes_the_connection_of_the_active_panel() {
    let (_root, mut harness) = harness().await;
    let keys = chord("Ctrl+Shift+F");
    // A local folder has no connection: the key is taken and does nothing.
    let local = harness.app.disconnect_key(&keys, PanelView::Files);
    assert!(local.is_some_and(|effects| effects.is_empty()));
    let active = harness.app.active;
    harness.app.panes[active.index()].state.path = VfsPath {
        backend: BackendId::Ftp { connection_id: 7 },
        path: "/pub".into(),
    };
    let effects = harness
        .app
        .disconnect_key(&keys, PanelView::Files)
        .expect("taken");
    assert!(
        matches!(
            effects.as_slice(),
            [Effect::Dispatch(panel, commands)]
                if *panel == active
                    && commands.as_slice()
                        == [Command::DisconnectSession { id: ConnectionId(7) }]
        ),
        "one disconnect of connection 7"
    );
    // A terminal keeps the chord, and other chords are the keymap's.
    assert!(
        harness
            .app
            .disconnect_key(&keys, PanelView::Terminal)
            .is_none()
    );
    assert!(
        harness
            .app
            .disconnect_key(&chord("Ctrl+F"), PanelView::Files)
            .is_none()
    );
}

#[tokio::test]
async fn test_reports_how_the_stored_connection_went() {
    let (_root, mut harness) = harness().await;
    // A port nothing listens on.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .expect("a free port")
        .port();
    let draft = ConnectionDraft {
        kind: ConnectionKind::Ftp,
        port: Some(i64::from(port)),
        auth_method: AuthMethod::Anonymous,
        ..ConnectionDraft::new("gone", "127.0.0.1")
    };
    let created = harness
        .app
        .engine()
        .dispatch(Command::CreateConnection {
            folder_id: None,
            connection: draft,
        })
        .await
        .expect("created");
    let Outcome::Connection { connection } = created else {
        panic!("a connection, got {created:?}");
    };
    harness.press("Ctrl+F").await;
    // While it runs (RC-120-20): the note says so, and Test waits for the answer.
    let manager = harness.app.connections.as_mut().expect("open");
    let effects = manager.session_message(ConnMsg::Test(connection.id));
    assert_eq!(effects.len(), 1, "the test runs");
    assert!(manager.testing);
    assert_eq!(
        manager.note,
        Some((t!("connections.testing").to_owned(), false))
    );
    harness
        .send(Message::Connections(ConnMsg::Test(connection.id)))
        .await;
    let manager = harness.app.connections.as_ref().expect("open");
    assert!(!manager.testing, "the answer ends the test");
    assert_eq!(
        manager.note,
        Some((error_text("ftp_connect_failed"), true)),
        "the failure stands under the form"
    );
}

/// RC-120-57: a test that went well names the key exchange below its sentence, SSH's as the TLS
/// group; plain FTP has none and no line for it.
#[tokio::test]
async fn a_test_that_went_well_names_the_key_exchange() {
    let ftp = |protocol, key_exchange: Option<&str>| {
        Outcome::ConnectionTested(FtpTestReport {
            connection: ConnectionId(1),
            protocol,
            key_exchange: key_exchange.map(str::to_owned),
        })
    };
    let ssh = Outcome::SessionTested(SessionTestReport {
        connection_id: ConnectionId(1),
        login: AuthUsed::Password,
        host_key: OfferedKey {
            algorithm: "ssh-ed25519".to_owned(),
            fingerprint: "SHA256:x".to_owned(),
            public_key: "x".to_owned(),
        },
        key_exchange: Some("mlkem768x25519-sha256".to_owned()),
        duration_ms: 1,
        hops: Vec::new(),
    });
    let (_root, mut harness) = harness().await;
    harness.press("Ctrl+F").await;
    let manager = harness.app.connections.as_mut().expect("open");
    for (outcome, name) in [
        (ssh, Some("mlkem768x25519-sha256")),
        (
            ftp(ConnectionKind::Ftps, Some("X25519MLKEM768")),
            Some("X25519MLKEM768"),
        ),
        (ftp(ConnectionKind::Ftp, None), None),
    ] {
        manager.tested(Ok(outcome));
        let mut expected = t!("connections.tested").to_owned();
        if let Some(name) = name {
            expected.push('\n');
            expected.push_str(&t!("connections.tested_key_exchange", name = name));
        }
        assert_eq!(manager.note, Some((expected, false)));
    }
}

#[tokio::test]
async fn the_login_script_editor_opens_over_the_manager_and_escape_closes_it_first() {
    let (_root, mut harness) = harness().await;
    harness.press("Ctrl+F").await;
    assert!(
        harness.app.connections.is_some(),
        "Ctrl+F opens the manager"
    );
    harness
        .send(Message::Connections(ConnMsg::LoginScripts))
        .await;
    assert!(harness.app.login_scripts.is_some(), "the editor is open");
    harness.press("Escape").await;
    assert!(
        harness.app.login_scripts.is_none(),
        "Escape closes the editor"
    );
    assert!(harness.app.connections.is_some(), "and leaves the manager");
    harness
        .send(Message::Connections(ConnMsg::LoginScripts))
        .await;
    harness.send(Message::CloseLoginScripts).await;
    assert!(
        harness.app.login_scripts.is_none(),
        "Close closes it as well"
    );
}

/// Through the window's keys: Ctrl+Shift+F on a panel that shows an FTP connection reaches the
/// engine as `connections.disconnect` - for a connection that is gone, its error stands in the
/// panel's status line.
#[tokio::test]
async fn ctrl_shift_f_reaches_the_engine_from_the_file_list() {
    let (_root, mut harness) = harness().await;
    let active = harness.app.active;
    harness.app.panes[active.index()].state.path = VfsPath {
        backend: BackendId::Ftp { connection_id: 99 },
        path: "/".into(),
    };
    harness.press("Ctrl+Shift+F").await;
    assert_eq!(
        harness.app.pane(active).error,
        Some(error_text("connection_not_found"))
    );
}
