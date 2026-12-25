//! What a key sign-in is refused for, who may ask for one, and - on Unix, whose disk has the
//! owners and rights the server's files are held to - the whole way against the in-process server
//! (`key_setup_server_tests.rs`).

use super::super::jump_test_support::Bench;
use super::*;
use crate::{
    Command, CredentialDraft, CredentialFields, SaveConnectionRequest, SaveCredentialRequest,
    SaveFields, SecretSourceRef,
};

fn code(result: Result<Outcome, EngineError>) -> &'static str {
    result.expect_err("refused").code()
}

async fn patched(bench: &Bench, id: ConnectionId, patch: ConnectionPatch) {
    bench
        .engine
        .dispatch(Command::UpdateConnection { id, patch })
        .await
        .expect("changed");
}

#[tokio::test]
async fn a_sign_in_that_is_not_the_connections_own_is_refused_before_a_connect() {
    let bench = Bench::new().await;
    let server = Bench::server(false).await;
    let agent = bench.connection("agent", server.port, None, true).await;
    let by_agent = ConnectionPatch {
        auth_method: Some(AuthMethod::Agent),
        ..ConnectionPatch::default()
    };
    patched(&bench, agent, by_agent).await;
    let file = bench.connection("file", server.port, None, true).await;
    let by_file = ConnectionPatch {
        key_path: Some("/home/me/.ssh/id_ed25519".to_owned()),
        ..ConnectionPatch::default()
    };
    patched(&bench, file, by_file).await;
    let lent = bench.connection("lent", server.port, None, true).await;
    bench
        .db
        .set_secret_source(&SecretSourceRef {
            connection_id: lent,
            kind: SecretKind::Password,
            source: "plugin:019d0000-0000-7000-8000-0000000000b4".to_owned(),
            entry_id: "7".to_owned(),
            entry_label: "a server".to_owned(),
        })
        .await
        .expect("mapped");
    let shared = bench.connection("shared", server.port, None, true).await;
    let entry = SaveCredentialRequest {
        fields: CredentialFields::Create {
            folder_id: None,
            credential: CredentialDraft {
                name: "team".into(),
                username: Some("deploy".into()),
            },
        },
        secrets: Vec::new(),
    };
    let Ok(Outcome::Credential { credential }) =
        bench.engine.dispatch(Command::SaveCredential(entry)).await
    else {
        panic!("a credential");
    };
    bench
        .engine
        .dispatch(Command::SaveConnection(SaveConnectionRequest {
            fields: SaveFields::Update {
                id: shared,
                patch: ConnectionPatch::default(),
            },
            secrets: Vec::new(),
            login_script: None,
            favourite: None,
            credential: Some(Some(credential.id)),
        }))
        .await
        .expect("pointed at it");
    for id in [agent, file, lent, shared] {
        assert_eq!(
            code(bench.engine.dispatch(Command::KeySetup { id }).await),
            "key_setup_not_possible"
        );
    }
    assert_eq!(server.accepts(), 0, "no server was asked");
}

#[tokio::test]
async fn an_agent_can_neither_start_nor_answer_it() {
    let bench = Bench::new().await;
    let server = Bench::server(false).await;
    let id = bench.connection("box", server.port, None, true).await;
    for command in [
        Command::KeySetup { id },
        Command::KeySetupAnswer {
            question: 1,
            accept: true,
        },
        Command::KeySetupAnswer {
            question: 1,
            accept: false,
        },
    ] {
        assert_eq!(code(bench.engine.dispatch_mcp(command).await), "gui_only");
    }
    assert_eq!(server.accepts(), 0);
}

#[tokio::test]
async fn an_answer_to_no_question_changes_nothing() {
    let bench = Bench::new().await;
    let yes = Command::KeySetupAnswer {
        question: 4,
        accept: true,
    };
    assert_eq!(code(bench.engine.dispatch(yes).await), "key_setup_stale");
    let no = Command::KeySetupAnswer {
        question: 4,
        accept: false,
    };
    assert!(bench.engine.dispatch(no).await.is_ok());
}

#[test]
fn the_comment_names_the_program_and_the_day_alone() {
    let comment = comment();
    let day = comment.strip_prefix("rCommander ").expect("the program");
    assert_eq!(day.len(), "2026-12-25".len(), "{day}");
    assert!(day.bytes().all(|b| b.is_ascii_digit() || b == b'-'));
}

#[tokio::test]
async fn an_open_question_shows_no_key() {
    let key = private_key::generate("rCommander 2026-12-25").expect("a key");
    let (public, _) = open_key(&key, None).await.expect("reads");
    let asked = AskedKey {
        connection: ConnectionId(1),
        route: Route::to(&[], &shown_connection().await),
        new_key: Some(key),
        line: public.public_key.clone(),
        public,
        step: KeySetupStep::Append,
    };
    let text = format!("{asked:?}");
    assert!(text.contains("SHA256:"), "{text}");
    assert!(!text.contains("PRIVATE KEY"), "{text}");
    assert!(!text.contains("AAAAC3"), "{text}");
}

async fn shown_connection() -> Connection {
    let bench = Bench::new().await;
    let id = bench.connection("box", 22, None, false).await;
    bench.db.connection(id).await.expect("there")
}

#[cfg(unix)]
#[path = "key_setup_server_tests.rs"]
mod on_a_server;
