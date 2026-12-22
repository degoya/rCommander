//! The key exchange (RC-120-57): the post-quantum one is offered first, a server without it is
//! still reached, and the session names what was negotiated.

use tokio_util::sync::CancellationToken;

use super::*;
use crate::testkit::{
    MemoryCredentials, MemoryGate, PASSWORD, ServerOptions, TestServer, host_key_a,
};

const POST_QUANTUM: &str = "mlkem768x25519-sha256";
const CLASSICAL: &str = "curve25519-sha256";

/// A session to a fresh server with `options`, logged in with the password.
async fn session_with(options: ServerOptions) -> SshSession {
    let server = TestServer::start(options).await;
    let target = SshTarget {
        host: "127.0.0.1".to_owned(),
        port: server.port,
        user: "tester".to_owned(),
    };
    let credentials = MemoryCredentials {
        password: Some(PASSWORD.to_owned()),
        ..MemoryCredentials::default()
    };
    SshSession::connect(
        &target,
        &SessionOptions::default(),
        Arc::new(MemoryGate::trusting(&host_key_a())),
        &credentials,
        &CancellationToken::new(),
    )
    .await
    .expect("connected")
}

#[test]
fn the_post_quantum_key_exchange_is_offered_first_and_the_classical_one_after_it() {
    // Stored host-key types reorder the host keys, never the key exchange.
    for known in [Vec::new(), vec!["ssh-rsa".to_owned()]] {
        let config = client_config(&SessionOptions::default(), &known);
        let offered: Vec<&str> = config
            .preferred
            .kex
            .iter()
            .map(|name| name.as_ref())
            .collect();
        assert_eq!(offered.first(), Some(&POST_QUANTUM), "{offered:?}");
        assert!(offered.contains(&CLASSICAL), "not forced: {offered:?}");
        // Owner, 2026-12-22: `kex-sntrup` stays off.
        assert!(
            !offered.iter().any(|name| name.starts_with("sntrup")),
            "{offered:?}"
        );
    }
}

#[tokio::test]
async fn a_server_with_mlkem_gets_the_post_quantum_key_exchange() {
    let session = session_with(ServerOptions::new(host_key_a())).await;
    assert_eq!(session.key_exchange(), Some(POST_QUANTUM));
}

#[tokio::test]
async fn a_server_without_mlkem_is_still_reached() {
    let session = session_with(ServerOptions {
        without_mlkem: true,
        ..ServerOptions::new(host_key_a())
    })
    .await;
    assert_eq!(session.key_exchange(), Some(CLASSICAL));
}
