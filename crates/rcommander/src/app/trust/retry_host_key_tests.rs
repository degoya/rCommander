//! RC-130-101 through `apply`, against an engine over a database and an SSH server in this process
//! whose key nobody trusts: a yes to the question for its key goes on with what the question
//! stopped - a panel, the manager's Test, the quick connection, "Run command" -, "Cancel" does not.

use rc_engine::{
    AuthMethod, CancellationToken, Command, ConnectionDraft, ConnectionId, OfferedKey, Outcome,
    PanelId,
};
use rc_remote::testkit::{PASSWORD, ServerOptions, SftpServe, TestServer, host_key_a, host_key_b};
use rc_vault::SecretString;
use tempfile::TempDir;

use crate::{
    app::{
        Effect, Message,
        connections::ConnMsg,
        harness::{self, Harness},
        hostkeys::{Choice, HostKeyMsg},
        quick_connect::{QuickMsg, QuickPhase},
        ssh_exec::ExecMsg,
        trust::Asked,
    },
    i18n::{error_text, t},
};

/// The app over a database, a server serving `served` and the connection "box" to it.
struct Setup {
    _root: TempDir,
    _served: TempDir,
    server: TestServer,
    harness: Harness,
    id: ConnectionId,
}

async fn setup() -> Setup {
    let root = harness::tree(&[("a.txt", "a"), ("sub/", "")]);
    let served = harness::tree(&[("home/tester/readme.txt", "hello")]);
    let mut serve = SftpServe::new(served.path());
    serve.home = "/home/tester".to_owned();
    let server = TestServer::start(ServerOptions {
        sftp: Some(serve),
        ..ServerOptions::new(host_key_a())
    })
    .await;
    let mut harness = Harness::with_db(root.path()).await;
    let engine = harness.app.engine().clone();
    engine
        .dispatch(Command::CreateVault {
            password: "master-password-1".into(),
        })
        .await
        .expect("the vault");
    let created = engine
        .dispatch(Command::CreateConnection {
            folder_id: None,
            connection: ConnectionDraft {
                port: Some(i64::from(server.port)),
                username: Some("tester".into()),
                auth_method: AuthMethod::Password,
                ..ConnectionDraft::new("box", "127.0.0.1")
            },
        })
        .await
        .expect("created");
    let Outcome::Connection { connection } = created else {
        panic!("a connection, got {created:?}");
    };
    engine
        .dispatch(harness::password_change(connection.id, Some(PASSWORD)))
        .await
        .expect("stored");
    harness.settle().await;
    Setup {
        _root: root,
        _served: served,
        server,
        harness,
        id: connection.id,
    }
}

async fn choose(harness: &mut Harness, choice: Choice) {
    let id = harness.app.host_keys.shown_id().expect("the dialog");
    harness
        .send(Message::HostKey(HostKeyMsg::Choose(id, choice)))
        .await;
    harness.settle().await;
}

/// "Open in panel": the question stands, the panel says nothing and shows what it showed.
async fn open_in_panel(setup: &mut Setup) -> PanelId {
    let harness = &mut setup.harness;
    harness.press("Ctrl+F").await;
    harness
        .send(Message::Connections(ConnMsg::Files(setup.id)))
        .await;
    harness.settle().await;
    let panel = harness.app.active;
    assert_eq!(harness.app.pane(panel).error, None, "the dialog asks");
    assert_eq!(connection_shown(harness, panel), None);
    panel
}

fn connection_shown(harness: &Harness, panel: PanelId) -> Option<i64> {
    harness.app.pane(panel).state.path.backend.connection_id()
}

/// Files the question of a connection to a server with the key `b` of the test kit.
async fn ask(harness: &mut Harness) -> Asked {
    let key = OfferedKey::from_public_key(host_key_b().public_key()).expect("a key");
    let engine = harness.app.engine().clone();
    let error = engine
        .check_host_key("files.example.org", 22, key)
        .await
        .expect_err("unknown");
    harness.settle().await;
    super::asked(&engine, &error).expect("an open question")
}

#[tokio::test]
async fn a_yes_opens_the_server_in_the_same_panel() {
    for choice in [Choice::TrustAndSave, Choice::ConnectOnce] {
        let mut setup = setup().await;
        let panel = open_in_panel(&mut setup).await;
        choose(&mut setup.harness, choice).await;
        assert_eq!(
            connection_shown(&setup.harness, panel),
            Some(setup.id.0),
            "{choice:?}"
        );
        assert!(setup.harness.app.host_keys.shown().is_none(), "{choice:?}");
        assert!(setup.harness.app.trust_attempts.0.is_empty());
    }
}

#[tokio::test]
async fn cancel_connects_to_nothing() {
    let mut setup = setup().await;
    let panel = open_in_panel(&mut setup).await;
    let before = setup.server.accepts();
    choose(&mut setup.harness, Choice::Cancel).await;
    assert_eq!(connection_shown(&setup.harness, panel), None);
    assert_eq!(setup.server.accepts(), before, "no connection again");
    assert!(setup.harness.app.trust_attempts.0.is_empty());
    assert!(setup.harness.app.host_keys.shown().is_none());
}

#[tokio::test]
async fn a_panel_that_moved_meanwhile_stays_where_it_is() {
    let mut setup = setup().await;
    let panel = open_in_panel(&mut setup).await;
    let harness = &mut setup.harness;
    harness
        .app
        .engine()
        .dispatch(Command::Navigate {
            panel: Some(panel),
            path: "sub".into(),
        })
        .await
        .expect("moved");
    harness.settle().await;
    choose(harness, Choice::TrustAndSave).await;
    assert_eq!(connection_shown(harness, panel), None);
}

/// A replaced key is a yes of its own two steps.
#[tokio::test]
async fn a_replaced_key_goes_on_too() {
    let mut setup = setup().await;
    let engine = setup.harness.app.engine().clone();
    let other = OfferedKey::from_public_key(host_key_b().public_key()).expect("a key");
    engine
        .check_host_key("127.0.0.1", setup.server.port, other)
        .await
        .expect_err("unknown");
    setup.harness.settle().await;
    choose(&mut setup.harness, Choice::TrustAndSave).await;

    let panel = open_in_panel(&mut setup).await;
    choose(&mut setup.harness, Choice::Replace).await;
    assert_eq!(connection_shown(&setup.harness, panel), None, "not yet");
    choose(&mut setup.harness, Choice::ConfirmReplace).await;
    assert_eq!(connection_shown(&setup.harness, panel), Some(setup.id.0));
}

#[tokio::test]
async fn the_managers_test_runs_again_after_the_yes() {
    let mut setup = setup().await;
    let harness = &mut setup.harness;
    harness.press("Ctrl+F").await;
    harness
        .send(Message::Connections(ConnMsg::Test(setup.id)))
        .await;
    harness.settle().await;
    let note = |harness: &Harness| {
        let manager = harness.app.connections.as_ref().expect("the manager");
        assert!(!manager.testing, "no test runs");
        manager.note.clone().expect("a note")
    };
    assert_eq!(note(harness), (error_text("host_key_unknown"), true));
    choose(harness, Choice::TrustAndSave).await;
    let (text, failed) = note(harness);
    assert!(!failed, "{text}");
    assert!(text.starts_with(t!("connections.tested")), "{text}");
}

#[tokio::test]
async fn the_quick_connection_goes_on_after_a_yes_alone() {
    for (choice, phase) in [
        (Choice::TrustAndSave, QuickPhase::Connecting),
        (
            Choice::Cancel,
            QuickPhase::Failed(error_text("host_key_unknown")),
        ),
    ] {
        let (_root, mut harness) = Harness::temp_with_db().await;
        harness.press("Ctrl+N").await;
        for message in [
            QuickMsg::Host("files.example.org".to_owned()),
            QuickMsg::User("tester".to_owned()),
            QuickMsg::Password(SecretString::from("typed-secret")),
        ] {
            harness.send(Message::QuickConnect(message)).await;
        }
        let asked = ask(&mut harness).await;
        let stopped = QuickMsg::Stopped(CancellationToken::new(), asked, "host_key_unknown");
        harness.send(Message::QuickConnect(stopped)).await;
        choose(&mut harness, choice).await;
        let dialog = harness.app.quick.as_ref().expect("the dialog");
        assert_eq!(dialog.phase, phase);
        assert_eq!(dialog.asked, None);
    }
}

/// What was typed since is not sent by an old yes.
#[tokio::test]
async fn an_edited_quick_connection_waits_for_its_button() {
    let (_root, mut harness) = Harness::temp_with_db().await;
    harness.press("Ctrl+N").await;
    let asked = ask(&mut harness).await;
    for message in [
        QuickMsg::Stopped(CancellationToken::new(), asked, "host_key_unknown"),
        QuickMsg::Host("other.example.org".to_owned()),
    ] {
        harness.send(Message::QuickConnect(message)).await;
    }
    choose(&mut harness, Choice::TrustAndSave).await;
    let dialog = harness.app.quick.as_ref().expect("the dialog");
    assert_eq!(dialog.phase, QuickPhase::Editing);
}

#[tokio::test]
async fn a_command_runs_again_unless_another_was_typed() {
    for (typed, runs) in [(None, true), (Some("reboot"), false)] {
        let (_root, mut harness) = Harness::temp_with_db().await;
        let send = async |harness: &mut Harness, message| {
            harness.send(Message::SshExec(message)).await;
        };
        let open = ExecMsg::Open {
            connection: ConnectionId(7),
            name: "web".to_owned(),
        };
        send(&mut harness, open).await;
        send(&mut harness, ExecMsg::Command("uptime".to_owned())).await;
        let started = harness.app.apply(Message::SshExec(ExecMsg::Run));
        assert!(matches!(started.as_slice(), [Effect::Task(_)]));
        let asked = ask(&mut harness).await;
        let stopped = ExecMsg::Stopped(1, asked, "host_key_unknown");
        send(&mut harness, stopped).await;
        if let Some(typed) = typed {
            send(&mut harness, ExecMsg::Command(typed.to_owned())).await;
        }
        choose(&mut harness, Choice::TrustAndSave).await;
        let dialog = harness.app.ssh_exec.as_ref().expect("the dialog");
        assert_eq!(dialog.is_running(), runs, "{typed:?}");
    }
}
