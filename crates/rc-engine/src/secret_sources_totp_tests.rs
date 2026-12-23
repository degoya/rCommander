//! A connection's one-time code from a password manager (RC-060-08, the licensed path), over an
//! installed test source: the manager's code is the answer and comes before a seed; a source
//! that is locked, unlicensed or answers no code says why; only a plugin holds the reference, and
//! only the window sets it.

use rc_plugin_host::testbed::{
    TRAP, ok_pair,
    secrets::{CANARY, Export, LOCKED, SecretsBed},
};
use rc_remote::login_script::SecretSource as _;

use super::{tests::Setup, *};
use crate::{Command, LoginScriptId, SecretKind};

const SOURCE: &str = "plugin:019d0000-0000-7000-8000-0000000000b1";
/// The code the test manager makes.
const CODE: &str = "492039";
/// The WIT enum index of `secret-field`'s `totp` and of `source-state`'s `unlicensed`.
const TOTP_FIELD: u8 = 3;
const UNLICENSED: u8 = 3;

/// A manager whose `get` answers [`CODE`] for the field `totp` and [`CANARY`] for any other.
fn manager() -> SecretsBed {
    let mut bed = SecretsBed::new();
    let code = bed.data(CODE.as_bytes());
    let canary = bed.data(CANARY.as_bytes());
    let body = format!(
        "(if (result i32) (i32.eq (local.get 2) (i32.const {TOTP_FIELD}))\n\
         (then {})\n(else {}))",
        ok_pair(code),
        ok_pair(canary)
    );
    bed.body(Export::Get, body)
}

fn reference(setup: &Setup, source: &str) -> SecretSourceRef {
    SecretSourceRef {
        connection_id: setup.connection,
        kind: SecretKind::TotpSeed,
        source: source.to_owned(),
        entry_id: "7c17".to_owned(),
        entry_label: "web (root)".to_owned(),
    }
}

async fn map_code(setup: &Setup) {
    setup
        .engine
        .dispatch(Command::MapSecretSource(reference(setup, SOURCE)))
        .await
        .expect("mapped");
}

/// The manager makes the code: it is the answer of a login and of a `send_totp` step, and the
/// MCP mask knows it. No vault exists - a seed is never looked for while a reference is set.
#[tokio::test]
async fn the_manager_s_code_is_the_answer() {
    let setup = Setup::new(&manager()).await;
    assert!(
        setup
            .engine
            .totp_code(setup.connection, false)
            .await
            .expect("nothing mapped, nothing stored")
            .is_none()
    );
    map_code(&setup).await;
    let code = setup
        .engine
        .totp_code(setup.connection, false)
        .await
        .expect("asked")
        .expect("a code");
    assert_eq!(code.expose_secret(), CODE);
    let script = setup
        .engine
        .login_script_secrets(LoginScriptId(1), Some(setup.connection));
    assert_eq!(
        script.totp_code().await.expect("a code").expose_secret(),
        CODE
    );
    let scrubbed = setup
        .engine
        .scrub_secrets(&format!("Verification code: {CODE}"))
        .expect("the code is known");
    assert!(!scrubbed.contains(CODE), "{scrubbed}");
}

/// A manager that cannot hand out the code says why, as for every secret it holds: locked,
/// without a licence (RC-100-36), or an answer that is no code - whose value is never quoted.
#[tokio::test]
async fn a_manager_that_makes_no_code_says_why() {
    let cases = [
        (
            SecretsBed::new()
                .body(Export::Status, format!("(i32.const {LOCKED})"))
                .body(Export::Get, TRAP),
            "secret_source_locked",
        ),
        (
            SecretsBed::new()
                .body(Export::Status, format!("(i32.const {UNLICENSED})"))
                .body(Export::Get, TRAP),
            "secret_source_unlicensed",
        ),
        // `get` answers the canary password: no code.
        (SecretsBed::new(), "secret_source_failed"),
    ];
    for (bed, expected) in cases {
        let setup = Setup::new(&bed).await;
        map_code(&setup).await;
        let error = setup
            .engine
            .totp_code(setup.connection, false)
            .await
            .expect_err("no code");
        let message = error.to_string();
        assert_eq!(error.code(), expected, "{message}");
        assert!(message.contains("Test source"), "{message}");
        assert!(!message.contains(CANARY), "{message}");
    }
}

/// Only a plugin makes codes: the credential manager is refused for the kind before it is
/// looked for. MCP sets no reference; removing it leaves the connection's own seed in charge.
#[tokio::test]
async fn only_the_window_maps_a_code_and_only_to_a_plugin() {
    let setup = Setup::new(&manager()).await;
    let refused = setup
        .engine
        .dispatch(Command::MapSecretSource(reference(&setup, WINCRED_SOURCE)))
        .await
        .expect_err("no code in the credential manager");
    assert_eq!(refused.code(), "secret_source_invalid");
    let refused = setup
        .engine
        .dispatch_mcp(Command::MapSecretSource(reference(&setup, SOURCE)))
        .await
        .expect_err("GUI only");
    assert_eq!(refused.code(), "gui_only");
    assert_eq!(
        setup
            .db
            .secret_sources(setup.connection)
            .await
            .expect("read"),
        Vec::new()
    );

    map_code(&setup).await;
    setup
        .engine
        .dispatch(Command::UnmapSecretSource {
            connection_id: setup.connection,
            kind: SecretKind::TotpSeed,
        })
        .await
        .expect("unmapped");
    assert!(
        setup
            .engine
            .totp_code(setup.connection, false)
            .await
            .expect("no seed stored")
            .is_none()
    );
}
