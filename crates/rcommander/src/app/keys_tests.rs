//! Escape while a server keeps a panel waiting (RC-130-39): the key goes past the queued commands
//! and the panel says that it was stopped.

use std::time::Duration;

use rc_engine::{AuthMethod, Command, ConnectionDraft, ConnectionKind, Outcome};

use crate::app::{Effect, Job, Message, escape::escape, harness::Harness, run_job};

#[tokio::test]
async fn escape_stops_the_wait_for_a_silent_server() {
    let (_root, mut harness) = Harness::temp_with_db().await;
    // It takes the connection and never greets.
    let server = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = server.local_addr().expect("address").port();
    let engine = harness.app.engine().clone();
    let created = engine
        .dispatch(Command::CreateConnection {
            folder_id: None,
            connection: ConnectionDraft {
                kind: ConnectionKind::Ftp,
                port: Some(i64::from(port)),
                auth_method: AuthMethod::Anonymous,
                ..ConnectionDraft::new("silent", "127.0.0.1")
            },
        })
        .await;
    let Ok(Outcome::Connection { connection }) = created else {
        panic!("a connection, got {created:?}");
    };
    harness.settle().await;

    let panel = harness.app.active;
    let before = engine.panel_path(panel);
    let job = Job {
        panel,
        commands: vec![Command::ChangeDrive {
            panel: Some(panel),
            drive: format!("server:{}", connection.id),
        }],
    };
    let running = tokio::spawn({
        let engine = engine.clone();
        async move { run_job(&engine, job).await }
    });
    for _ in 0..500 {
        if engine.io_stalled() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(engine.io_stalled(), "the wait is one Escape may stop");

    let effects = harness.app.apply(Message::Key(escape()));
    assert!(
        matches!(effects.as_slice(), [Effect::Task(_)]),
        "beside the queued commands, not behind them"
    );
    // What that task runs; the harness runs no tasks.
    engine
        .dispatch(Command::CancelIo { panel: Some(panel) })
        .await
        .expect("cancelled");
    let done = tokio::time::timeout(Duration::from_secs(5), running)
        .await
        .expect("ends at once")
        .expect("the job ran");
    assert!(matches!(done, Message::Done(at, Err("cancelled")) if at == panel));
    assert_eq!(engine.panel_path(panel), before, "the panel stays");
}
