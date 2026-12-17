//! A connection whose login script misses its password (RC-120-76): the window asks, the answer
//! runs the refused commands again, Escape runs nothing.

use rc_engine::{
    Command, ConnectionDraft, ConnectionId, LoginScriptDraft, Outcome, PanelId, Pattern,
    ScriptSecretRef, Step,
};
use rc_vault::SecretString;

use super::{LoginPassword, LoginPasswordMsg};
use crate::app::{Effect, Job, Message, connections::ConnMsg, harness::Harness, run_job};

/// The shell the window asks for on a connection with a script that sends its password.
async fn refused(harness: &mut Harness) -> ConnectionId {
    let engine = harness.app.engine();
    let Ok(Outcome::Connection { connection }) = engine
        .dispatch(Command::CreateConnection {
            folder_id: None,
            connection: ConnectionDraft::new("web", "127.0.0.1"),
        })
        .await
    else {
        panic!("a connection");
    };
    let Ok(Outcome::LoginScript { script }) = engine
        .dispatch(Command::CreateLoginScript {
            script: LoginScriptDraft {
                name: "to root".into(),
                steps: vec![
                    Step::WaitFor {
                        pattern: Pattern::new("(?i)password.*:").expect("a pattern"),
                        timeout_ms: None,
                    },
                    Step::SendSecret {
                        source: ScriptSecretRef::ConnectionPassword,
                        newline: true,
                    },
                ],
                step_timeout_ms: None,
                total_timeout_ms: None,
            },
        })
        .await
    else {
        panic!("a script");
    };
    engine
        .dispatch(Command::AssignLoginScript {
            connection_id: connection.id,
            script_id: Some(script.id),
        })
        .await
        .expect("assigned");
    let job = Job {
        panel: PanelId::Left,
        commands: vec![Command::OpenSshTerminal {
            connection_id: connection.id,
            panel: Some(PanelId::Left),
            cwd: None,
            size: None,
        }],
    };
    let message = run_job(engine, job).await;
    harness.app.apply(message);
    connection.id
}

fn asked(harness: &Harness) -> Option<&LoginPassword> {
    harness.app.connections.as_ref()?.login_password.as_ref()
}

fn say(harness: &mut Harness, message: LoginPasswordMsg) -> Vec<Effect> {
    harness
        .app
        .apply(Message::Connections(ConnMsg::LoginPassword(message)))
}

#[tokio::test]
async fn the_missing_password_is_asked_for_and_the_connection_runs_again() {
    let (_root, mut harness) = Harness::temp_with_db().await;
    let id = refused(&mut harness).await;
    let question = asked(&harness).expect("the question");
    assert_eq!((question.connection, question.name.as_str()), (id, "web"));
    assert!(!question.store);

    assert!(say(&mut harness, LoginPasswordMsg::Submit).is_empty());
    assert!(asked(&harness).expect("it stays").error.is_some());

    say(
        &mut harness,
        LoginPasswordMsg::Input(SecretString::from("for sudo")),
    );
    say(&mut harness, LoginPasswordMsg::Store(true));
    let effects = say(&mut harness, LoginPasswordMsg::Submit);
    let [Effect::Dispatch(PanelId::Left, commands)] = effects.as_slice() else {
        panic!("one job");
    };
    assert!(matches!(
        commands.as_slice(),
        [Command::ProvidePassword(request), Command::OpenSshTerminal { .. }]
            if request.store && request.connection_id == id
    ));
    assert!(!format!("{commands:?}").contains("for sudo"));
    assert!(harness.app.connections.is_none(), "its window closed");
}

/// Storing it without a vault makes the vault first, then runs the same commands.
#[tokio::test]
async fn a_password_to_keep_makes_the_vault_first() {
    let (_root, mut harness) = Harness::temp_with_db().await;
    refused(&mut harness).await;
    say(
        &mut harness,
        LoginPasswordMsg::Input(SecretString::from("for sudo")),
    );
    say(&mut harness, LoginPasswordMsg::Store(true));
    let mut effects = say(&mut harness, LoginPasswordMsg::Submit);
    let Some(Effect::Dispatch(panel, commands)) = effects.pop() else {
        panic!("a job");
    };
    let message = run_job(harness.app.engine(), Job { panel, commands }).await;
    harness.app.apply(message);
    let manager = harness.app.connections.as_ref().expect("a prompt");
    assert!(
        manager.prompt.is_some(),
        "a new master password is asked for"
    );
}

#[tokio::test]
async fn escape_runs_nothing() {
    let (_root, mut harness) = Harness::temp_with_db().await;
    refused(&mut harness).await;
    assert!(asked(&harness).is_some());
    harness.press("Escape").await;
    assert!(harness.app.connections.is_none());
}
