//! The TLS key exchange (RC-120-57) against servers that allow one group only: the post-quantum
//! one works and is what a server that has both gets, a server without it is still reached.

use std::{path::Path, sync::Arc, time::Duration};

use rc_vfs::Vfs;
use secrecy::SecretString;
use tokio::net::TcpStream;

use super::{HttpsTls, TlsSetup, connect_data, fingerprint};
use crate::{
    ftp::{
        Credentials, Encryption, FtpConfig, FtpVfs, PinnedCertificates,
        test_server::{Options, PASSWORD, ServerTls, TestServer},
    },
    testkit::https::{HttpsServer, TlsGroup},
};

/// The trust of a person who accepted `certificate`.
fn accepting(certificate: &[u8]) -> Arc<PinnedCertificates> {
    Arc::new(PinnedCertificates::new(
        None,
        Some(fingerprint(certificate)),
    ))
}

/// The group the FTPS login negotiates with a server that allows `only_group`, after a listing
/// went over a data connection as well.
async fn negotiated(
    tls: ServerTls,
    encryption: Encryption,
    only_group: Option<TlsGroup>,
) -> Option<String> {
    let server = TestServer::start(Options {
        tls,
        only_group,
        ..Options::default()
    })
    .await;
    std::fs::write(server.local("hello.txt"), b"hello").expect("file");
    let mut config = FtpConfig::new(
        "127.0.0.1",
        encryption,
        Credentials::User {
            name: "tester".to_owned(),
            password: SecretString::from(PASSWORD),
        },
    );
    config.port = server.port;
    config.timeout = Duration::from_secs(10);
    config.trust = accepting(&server.certificate);
    let vfs = FtpVfs::connect(config).await.expect("connected");
    let entries = vfs.list(Path::new("/")).await.expect("listed");
    assert!(
        entries.iter().any(|entry| entry.name == "hello.txt"),
        "over a data connection"
    );
    vfs.key_exchange().map(str::to_owned)
}

const BOTH_KINDS: [(ServerTls, Encryption); 2] = [
    (ServerTls::Explicit, Encryption::Explicit),
    (ServerTls::Implicit, Encryption::Implicit),
];

#[tokio::test]
async fn ftps_reaches_a_server_that_allows_only_the_post_quantum_group() {
    for (tls, encryption) in BOTH_KINDS {
        let group = negotiated(tls, encryption, Some(TlsGroup::X25519MlKem768)).await;
        assert_eq!(group.as_deref(), Some("X25519MLKEM768"), "{encryption:?}");
    }
}

#[tokio::test]
async fn ftps_still_reaches_a_server_without_the_post_quantum_group() {
    for (tls, encryption) in BOTH_KINDS {
        let group = negotiated(tls, encryption, Some(TlsGroup::X25519)).await;
        assert_eq!(group.as_deref(), Some("X25519"), "{encryption:?}");
    }
}

#[tokio::test]
async fn ftps_prefers_the_post_quantum_group_and_plain_ftp_names_none() {
    let group = negotiated(ServerTls::Explicit, Encryption::Explicit, None).await;
    assert_eq!(group.as_deref(), Some("X25519MLKEM768"));
    let plain = negotiated(ServerTls::None, Encryption::None, None).await;
    assert_eq!(plain, None);
}

/// The order itself, for a server that chooses by the client's: a dependency that changes it
/// fails here. The HTTPS client of an inventory has the same one.
#[test]
fn the_post_quantum_group_leads_the_offer_and_the_classical_ones_follow() {
    let trust = accepting(b"no certificate");
    let setup = TlsSetup::new("nas.example", 21, trust.clone()).expect("TLS setup");
    let https = HttpsTls::new("nas.example", 443, trust)
        .expect("TLS setup")
        .client_config();
    let ftps = setup.session();
    for config in [&**ftps.connector.config(), &https] {
        let offered: Vec<String> = config
            .crypto_provider()
            .kx_groups
            .iter()
            .map(|group| format!("{:?}", group.name()))
            .collect();
        assert_eq!(offered[0], "X25519MLKEM768", "{offered:?}");
        assert!(offered.contains(&"X25519".to_owned()), "{offered:?}");
    }
}

/// The group rustls itself reports on the client's side, without the FTP around it.
#[tokio::test]
async fn the_client_side_reports_the_group_the_server_reports() {
    for group in [TlsGroup::X25519MlKem768, TlsGroup::X25519] {
        let server = HttpsServer::start(group).await;
        let trust = accepting(&server.certificate);
        let setup = TlsSetup::new("127.0.0.1", server.port, trust).expect("TLS setup");
        let socket = TcpStream::connect(("127.0.0.1", server.port))
            .await
            .expect("connected");
        let session = setup.session();
        let stream = connect_data(&session, "127.0.0.1", socket)
            .await
            .expect("handshake");
        let negotiated = stream
            .get_ref()
            .1
            .negotiated_key_exchange_group()
            .map(|group| format!("{:?}", group.name()));
        assert_eq!(negotiated.as_deref(), Some(group.name()));
    }
}
