//! Sessions after their connection changed (RC-130-23), against in-process SSH servers: the next
//! use goes to the new address, user or jump host, what is open ends on the old server, and a
//! change that is no other route keeps the session.

use std::time::Duration;

use rc_remote::testkit::TestServer;
use tokio::io::AsyncReadExt as _;

use super::super::jump_test_support::{Bench, free_port};
use crate::{
    Command, ConnectionDraft, ConnectionId, ConnectionPatch, CredentialDraft, CredentialFields,
    CredentialPatch, ForwardDraft, ForwardsOutcome, Outcome, SaveConnectionRequest,
    SaveCredentialRequest, SaveFields, SaveForwardRequest, SecretChange, SecretKind, SecretParam,
    SessionChannel, SshExecRequest,
};

const SOON: Duration = Duration::from_secs(10);

async fn run(bench: &Bench, id: ConnectionId, command: &str) -> String {
    let request = SshExecRequest {
        connection_id: id,
        command: command.to_owned(),
        stdin: None,
        timeout_secs: None,
        max_output_bytes: None,
    };
    match bench.engine.dispatch(Command::SshExec(request)).await {
        Ok(Outcome::SshExec(output)) => output.stdout,
        other => panic!("ran: {other:?}"),
    }
}

async fn change(bench: &Bench, id: ConnectionId, patch: ConnectionPatch) {
    bench
        .engine
        .dispatch(Command::UpdateConnection { id, patch })
        .await
        .expect("changed");
}

fn port_of(server: &TestServer) -> ConnectionPatch {
    ConnectionPatch {
        port: Some(i64::from(server.port)),
        ..ConnectionPatch::default()
    }
}

#[tokio::test]
async fn a_changed_address_gets_a_session_on_the_new_server() {
    let bench = Bench::new().await;
    let (one, two) = (Bench::server(false).await, Bench::server(false).await);
    let id = bench.connection("box", one.port, None, true).await;
    bench.trust(two.port).await;
    run(&bench, id, "whoami").await;
    change(&bench, id, port_of(&two)).await;
    assert_eq!(bench.engine.ssh_session(id), None, "the old one left");
    assert_eq!(run(&bench, id, "whoami").await, "ran: whoami");
    assert_eq!((one.accepts(), two.accepts()), (1, 1));
}

/// A change nobody told this engine about - another window's - is found at the next use.
#[tokio::test]
async fn an_address_changed_behind_the_engine_is_found_at_the_next_use() {
    let bench = Bench::new().await;
    let (one, two) = (Bench::server(false).await, Bench::server(false).await);
    let id = bench.connection("box", one.port, None, true).await;
    bench.trust(two.port).await;
    run(&bench, id, "whoami").await;
    bench
        .db
        .update_connection(id, &port_of(&two))
        .await
        .expect("changed");
    run(&bench, id, "whoami").await;
    assert_eq!((one.accepts(), two.accepts()), (1, 1));
}

#[tokio::test]
async fn a_changed_user_logs_in_again() {
    let bench = Bench::new().await;
    let server = Bench::server(false).await;
    let id = bench.connection("box", server.port, None, true).await;
    run(&bench, id, "whoami").await;
    let patch = ConnectionPatch {
        username: Some("somebody".to_owned()),
        ..ConnectionPatch::default()
    };
    change(&bench, id, patch).await;
    run(&bench, id, "whoami").await;
    assert_eq!(server.accepts(), 2);
}

/// The connection behind a jump host follows it: its own fields did not change.
#[tokio::test]
async fn a_changed_jump_host_moves_the_connections_behind_it() {
    let bench = Bench::new().await;
    let (one, two) = (Bench::server(true).await, Bench::server(true).await);
    let goal = Bench::server(false).await;
    let jump = bench.connection("bastion", one.port, None, true).await;
    let id = bench
        .connection("target", goal.port, Some(jump), true)
        .await;
    bench.trust(two.port).await;
    run(&bench, id, "whoami").await;
    let target = format!("connection_id={}", id.0);
    bench
        .engine
        .allow_mcp_for_session("s", "ssh_exec", Some(target.clone()), None);

    change(&bench, jump, port_of(&two)).await;
    assert_eq!(bench.engine.ssh_session(id), None, "the old way is left");
    assert!(
        !bench
            .engine
            .mcp_allowed_for_session("s", "ssh_exec", Some(&target)),
        "the permission was for the server reached before"
    );
    run(&bench, id, "whoami").await;
    assert_eq!((one.direct_opens(), two.direct_opens()), (1, 1));

    // Directly now: neither jump host carries it.
    let direct = ConnectionPatch {
        jump_id: Some(0),
        ..ConnectionPatch::default()
    };
    change(&bench, id, direct).await;
    run(&bench, id, "whoami").await;
    assert_eq!((one.direct_opens(), two.direct_opens()), (1, 1));
    assert_eq!(goal.accepts(), 3);
}

/// A channel open during the change - a terminal, a command - stays on the old server; its
/// session closes with it, long before its idle time.
#[tokio::test]
async fn an_open_channel_ends_on_the_old_server_and_takes_its_session_along() {
    let bench = Bench::new().await;
    let (one, two) = (Bench::server(false).await, Bench::server(false).await);
    let id = bench.connection("box", one.port, None, true).await;
    bench.trust(two.port).await;
    let SessionChannel { channel, lease } = bench.engine.ssh_channel(id).await.expect("open");
    let old = std::sync::Arc::clone(lease.live());

    change(&bench, id, port_of(&two)).await;
    run(&bench, id, "whoami").await;
    assert_eq!(two.accepts(), 1, "new work goes to the new server");
    assert!(!old.session.is_closed());
    channel.exec(true, "still here").await.expect("exec");
    let mut out = Vec::new();
    channel
        .into_stream()
        .read_to_end(&mut out)
        .await
        .expect("read");
    assert_eq!(out, b"ran: still here");
    assert!(!old.session.is_closed(), "the channel holds it");

    drop(lease);
    tokio::time::timeout(SOON, old.session.closed())
        .await
        .expect("closed with its last channel");
    assert!(
        bench.engine.ssh_session(id).is_some(),
        "the new session stays"
    );
    assert_eq!(one.accepts(), 1);
}

#[tokio::test]
async fn a_change_while_the_session_comes_up_leaves_none_on_the_old_server() {
    let bench = Bench::new().await;
    let (one, two) = (Bench::server(false).await, Bench::server(false).await);
    let id = bench.connection("box", one.port, None, true).await;
    bench.trust(two.port).await;
    let (_session, ()) = tokio::join!(bench.engine.session(id, true), async {
        while one.accepts() == 0 {
            tokio::task::yield_now().await;
        }
        change(&bench, id, port_of(&two)).await;
    });
    run(&bench, id, "whoami").await;
    assert_eq!((one.accepts(), two.accepts()), (1, 1));
}

#[tokio::test]
async fn a_change_that_is_no_other_route_keeps_the_session() {
    let bench = Bench::new().await;
    let server = Bench::server(false).await;
    let id = bench.connection("box", server.port, None, true).await;
    run(&bench, id, "whoami").await;
    for patch in [
        ConnectionPatch {
            name: Some("renamed".to_owned()),
            ..ConnectionPatch::default()
        },
        ConnectionPatch {
            start_directory: Some("/srv".to_owned()),
            notes: Some("moved racks".to_owned()),
            ..ConnectionPatch::default()
        },
        // Written again as it is.
        port_of(&server),
    ] {
        change(&bench, id, patch).await;
        assert!(bench.engine.ssh_session(id).is_some(), "it stays");
    }
    run(&bench, id, "whoami").await;
    assert_eq!(server.accepts(), 1);
}

#[tokio::test]
async fn a_shared_credential_s_new_user_logs_its_connections_in_again() {
    let bench = Bench::new().await;
    let server = Bench::server(false).await;
    bench.trust(server.port).await;
    let save = SaveCredentialRequest {
        fields: CredentialFields::Create {
            folder_id: None,
            credential: CredentialDraft {
                name: "ops".into(),
                username: Some("deploy".into()),
            },
        },
        secrets: vec![SecretChange::Set {
            kind: SecretKind::Password,
            value: SecretParam::from(rc_remote::testkit::PASSWORD),
        }],
    };
    let saved = bench.engine.dispatch(Command::SaveCredential(save)).await;
    let Ok(Outcome::Credential { credential }) = saved else {
        panic!("a credential: {saved:?}");
    };
    let request = SaveConnectionRequest {
        fields: SaveFields::Create {
            folder_id: None,
            connection: ConnectionDraft {
                port: Some(i64::from(server.port)),
                ..ConnectionDraft::new("box", "127.0.0.1")
            },
        },
        secrets: Vec::new(),
        login_script: None,
        favourite: None,
        credential: Some(Some(credential.id)),
    };
    let saved = bench
        .engine
        .dispatch(Command::SaveConnection(request))
        .await;
    let Ok(Outcome::Connection { connection }) = saved else {
        panic!("a connection: {saved:?}");
    };
    run(&bench, connection.id, "whoami").await;
    let update = SaveCredentialRequest {
        fields: CredentialFields::Update {
            id: credential.id,
            patch: CredentialPatch {
                username: Some("somebody".into()),
                ..CredentialPatch::default()
            },
        },
        secrets: Vec::new(),
    };
    bench
        .engine
        .dispatch(Command::SaveCredential(update))
        .await
        .expect("changed");
    run(&bench, connection.id, "whoami").await;
    assert_eq!(server.accepts(), 2);
}

#[tokio::test]
async fn the_port_forwards_of_a_moved_connection_stop() {
    let bench = Bench::new().await;
    let (one, two) = (Bench::server(true).await, Bench::server(true).await);
    let id = bench.connection("box", one.port, None, true).await;
    let request = SaveForwardRequest {
        connection_id: id,
        id: None,
        forward: ForwardDraft {
            bind_address: "127.0.0.1".to_owned(),
            bind_port: i64::from(free_port()),
            target_host: "127.0.0.1".to_owned(),
            target_port: 9,
            auto_start: false,
            name: None,
        },
    };
    let saved = bench.engine.dispatch(Command::SaveForward(request)).await;
    let Ok(Outcome::Forwards(outcome)) = saved else {
        panic!("saved: {saved:?}");
    };
    let ForwardsOutcome::Forward { forward } = *outcome else {
        panic!("a forward");
    };
    bench
        .engine
        .dispatch(Command::StartForward {
            id: forward.forward.id,
        })
        .await
        .expect("started");
    let renamed = ConnectionPatch {
        name: Some("renamed".to_owned()),
        ..ConnectionPatch::default()
    };
    change(&bench, id, renamed).await;
    assert_eq!(bench.engine.running_forwards().len(), 1);
    change(&bench, id, port_of(&two)).await;
    assert!(bench.engine.running_forwards().is_empty());
}
