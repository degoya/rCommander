//! The clock alone, and a login whose secrets come late.

use std::sync::Arc;

use russh::MethodKind;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::{
    ssh::{AuthKind, AuthUsed, SessionOptions, SshSession, SshTarget},
    testkit::{
        MemoryCredentials, MemoryGate, PASSWORD, SecondFactor, ServerOptions, TestServer,
        host_key_a,
    },
};

/// The limit on the server's part of the login below.
const LIMIT: Duration = Duration::from_millis(1_500);
/// How long each secret takes: longer than the whole login may.
const LATE: Duration = Duration::from_secs(2);
/// A test seed: 32 Base32 symbols, 20 bytes.
const SEED: &str = "CANARYTOTPSEEDA2CANARYTOTPSEEDB3";

/// Secrets that come after [`LATE`], as from a person who was asked.
struct Late(MemoryCredentials);

#[async_trait]
impl Credentials for Late {
    async fn password(&self) -> Result<Option<SecretString>, CredentialError> {
        sleep(LATE).await;
        self.0.password().await
    }

    async fn private_key(&self) -> Result<Option<KeyMaterial>, CredentialError> {
        sleep(LATE).await;
        self.0.private_key().await
    }

    async fn totp_code(&self) -> Result<Option<SecretString>, CredentialError> {
        sleep(LATE).await;
        self.0.totp_code().await
    }
}

/// The key, the password and the code of a second factor each come late: the login goes on.
#[tokio::test]
async fn secrets_that_come_late_still_log_in() {
    let server = TestServer::start(ServerOptions {
        methods: vec![MethodKind::KeyboardInteractive],
        second_factor: Some(SecondFactor::verification_code(SEED)),
        ..ServerOptions::new(host_key_a())
    })
    .await;
    let target = SshTarget {
        host: "127.0.0.1".to_owned(),
        port: server.port,
        user: "tester".to_owned(),
    };
    let options = SessionOptions {
        auth_timeout: LIMIT,
        auth_order: vec![AuthKind::Key, AuthKind::Password],
        ..SessionOptions::default()
    };
    let credentials = Late(MemoryCredentials {
        password: Some(PASSWORD.to_owned()),
        totp_seed: Some(SEED.to_owned()),
        ..MemoryCredentials::default()
    });
    let session = SshSession::connect(
        &target,
        &options,
        Arc::new(MemoryGate::trusting(&host_key_a())),
        &credentials,
        &CancellationToken::new(),
    )
    .await
    .expect("logged in");
    assert_eq!(session.auth(), &AuthUsed::KeyboardInteractive);
}

#[tokio::test]
async fn only_the_wait_for_a_secret_is_not_counted() {
    let clock = LoginClock::default();
    let limit = Duration::from_millis(200);
    // The wait is over, then the server says nothing.
    let work = async {
        clock.uncounted(sleep(limit * 2)).await;
        std::future::pending::<()>().await;
    };
    let started = Instant::now();
    let done = tokio::time::timeout(Duration::from_secs(10), clock.within(limit, work))
        .await
        .expect("the limit still holds");
    assert_eq!(done, None);
    assert!(
        started.elapsed() >= limit * 3,
        "the wait counted: {:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn several_waits_add_up() {
    let clock = LoginClock::default();
    let limit = Duration::from_secs(1);
    let work = async {
        for _ in 0..3 {
            clock.uncounted(sleep(limit)).await;
            sleep(Duration::from_millis(1)).await;
        }
        "in"
    };
    assert_eq!(clock.within(limit, work).await, Some("in"));
}

#[tokio::test]
async fn a_server_that_does_not_answer_is_given_up() {
    let clock = LoginClock::default();
    let silent = std::future::pending::<()>();
    let done = tokio::time::timeout(
        Duration::from_secs(10),
        clock.within(Duration::from_millis(100), silent),
    )
    .await;
    assert_eq!(done.expect("given up"), None);
}
