//! The editor's commands and the messages their answers come back as.

use rc_engine::{Command, LoginScriptDraft, Outcome, SecretParam, Step};

use super::{EditorMsg, dispatch};
use crate::app::harness::Harness;

/// RC-130-38: the answer to a stored or removed secret is no save, so the form keeps its edits.
#[tokio::test]
async fn a_change_of_a_secret_answers_as_one() {
    let (_root, harness) = Harness::temp_with_db().await;
    let engine = harness.app.engine().clone();
    let script = LoginScriptDraft {
        name: "su".into(),
        steps: vec![Step::SendLine],
        step_timeout_ms: None,
        total_timeout_ms: None,
    };
    let Ok(Outcome::LoginScript { script }) =
        engine.dispatch(Command::CreateLoginScript { script }).await
    else {
        panic!("a script");
    };
    let stored = dispatch(
        engine.clone(),
        Command::SetLoginScriptSecret {
            script_id: script.id,
            label: "root".into(),
            value: SecretParam::from("typed"),
        },
    )
    .await;
    assert!(matches!(
        stored,
        Some(EditorMsg::SecretStored(Err("vault_absent")))
    ));
    let removed = dispatch(
        engine,
        Command::ClearLoginScriptSecret {
            script_id: script.id,
            secret_id: 99,
        },
    )
    .await;
    assert!(matches!(removed, Some(EditorMsg::SecretRemoved(_))));
}
