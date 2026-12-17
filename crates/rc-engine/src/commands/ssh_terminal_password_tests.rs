//! The password a login script sends on a connection that logs in with a key or the agent
//! (RC-120-76): never the login's own, asked for by the window when it is not stored.

use rc_remote::testkit::PASSWORD;

use super::{
    login_tests::{assign, finished, sudo_i},
    tests::{Harness, harness, open_ssh, opened, shows},
};
use crate::{
    AuthMethod, Command, ConnectionPatch, LoginRunState, ProvidePasswordRequest, SecretKind,
    SecretParam, read_guard, test_support,
};

/// The harness's connection with the sudo script and no stored password.
async fn without_password() -> Harness {
    let harness = harness().await;
    assign(&harness.engine, harness.id, sudo_i()).await;
    harness
        .engine
        .dispatch(test_support::clear_secret(harness.id, SecretKind::Password))
        .await
        .expect("cleared");
    harness
}

#[tokio::test]
async fn a_key_login_never_sends_the_scripts_password() {
    let harness = harness().await;
    harness
        .engine
        .dispatch(Command::UpdateConnection {
            id: harness.id,
            patch: ConnectionPatch {
                auth_method: Some(AuthMethod::Key),
                ..ConnectionPatch::default()
            },
        })
        .await
        .expect("a key login");
    // The server takes this password: were it offered, the login would succeed.
    let refused = harness.engine.dispatch(open_ssh(harness.id, None)).await;
    assert_eq!(
        refused.err().map(|error| error.code()),
        Some("ssh_auth_failed")
    );
}

#[tokio::test]
async fn a_missing_password_is_asked_for_before_the_server() {
    let harness = without_password().await;
    let refused = harness.engine.dispatch(open_ssh(harness.id, None)).await;
    assert_eq!(
        refused.err().map(|error| error.code()),
        Some("login_password_needed")
    );
    assert_eq!(harness.server.accepts(), 0, "nothing reached the server");
}

#[tokio::test]
async fn an_agents_call_asks_nobody_and_the_run_names_the_password() {
    let harness = harness().await;
    // Logged in while the password is stored; then only the script misses it.
    opened(harness.engine.dispatch(open_ssh(harness.id, None)).await);
    assign(&harness.engine, harness.id, sudo_i()).await;
    harness
        .db
        .set_connection_secret(harness.id, SecretKind::Password, None)
        .await
        .expect("cleared under the open session");
    let info =
        opened(read_guard::as_mcp(harness.engine.dispatch(open_ssh(harness.id, None))).await);
    let run = finished(&harness.engine, info.terminal).await;
    assert_eq!(
        run.state,
        LoginRunState::Failed {
            code: "login_script_password_missing".into()
        }
    );
}

fn provide(harness: &Harness, store: bool) -> Command {
    Command::ProvidePassword(ProvidePasswordRequest {
        connection_id: harness.id,
        password: SecretParam::from(PASSWORD),
        store,
    })
}

/// Typed for this shell: it makes root once, and the next shell asks again.
#[tokio::test]
async fn a_typed_password_serves_one_shell() {
    let harness = without_password().await;
    let engine = &harness.engine;
    engine
        .dispatch(provide(&harness, false))
        .await
        .expect("held");
    let info = opened(engine.dispatch(open_ssh(harness.id, None)).await);
    let run = finished(engine, info.terminal).await;
    assert_eq!(run.state, LoginRunState::Completed);
    shows(engine, info.terminal, "root@test:~#").await;
    let stored = harness.db.connection(harness.id).await.expect("stored");
    assert!(!stored.secrets.has_password, "nothing went into the vault");
    let again = engine.dispatch(open_ssh(harness.id, None)).await;
    assert_eq!(
        again.err().map(|error| error.code()),
        Some("login_password_needed")
    );
}

#[tokio::test]
async fn a_password_to_keep_goes_into_the_vault() {
    let harness = without_password().await;
    let engine = &harness.engine;
    engine
        .dispatch(provide(&harness, true))
        .await
        .expect("stored");
    for _ in 0..2 {
        let info = opened(engine.dispatch(open_ssh(harness.id, None)).await);
        let run = finished(engine, info.terminal).await;
        assert_eq!(run.state, LoginRunState::Completed);
    }
    let stored = harness.db.connection(harness.id).await.expect("stored");
    assert!(stored.secrets.has_password);
}

#[tokio::test]
async fn only_the_window_provides_a_password_and_never_a_blank_one() {
    let harness = without_password().await;
    let refused = harness.engine.dispatch_mcp(provide(&harness, false)).await;
    assert_eq!(refused.err().map(|error| error.code()), Some("gui_only"));
    let blank = Command::ProvidePassword(ProvidePasswordRequest {
        connection_id: harness.id,
        password: SecretParam::from("  "),
        store: false,
    });
    let refused = harness.engine.dispatch(blank).await;
    assert_eq!(
        refused.err().map(|error| error.code()),
        Some("secret_empty")
    );
}
