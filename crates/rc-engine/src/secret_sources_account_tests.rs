//! An account a secret source lends (RC-130-11), against in-process servers: it logs in for one
//! session over SSH and FTP, is stored nowhere, and goes back however that session ends.

use rc_plugin_host::testbed::secrets::{Export, LEASE_ID, SecretsBed, ok_grant};
use rc_remote::{
    ftp::test_server::{Options as FtpOptions, PASSWORD as FTP_PASSWORD, TestServer as FtpServer},
    testkit::{PASSWORD, ServerOptions, TestServer, host_key_a},
};

use super::test_setup::{ACCOUNT, ADDRESS, LENDING, Setup, TOKEN, drain};
use crate::{
    Command, ConnectionKind, ConnectionPatch, EngineEvent, Outcome, ProxyDraft, ProxyFields,
    SaveProxyRequest, SecretKind,
};

/// The lent account logs in - the server takes no other - the window is told, nothing keeps the
/// name, and the lease goes back at the disconnect though the vault locked itself meanwhile.
#[tokio::test]
async fn a_lent_account_serves_its_session_and_is_kept_nowhere() {
    let server = TestServer::start(ServerOptions {
        user: Some(ACCOUNT.to_owned()),
        ..ServerOptions::new(host_key_a())
    })
    .await;
    let setup = Setup::lending(PASSWORD, ConnectionKind::Ssh, server.port).await;
    setup.trust(server.port).await;
    let mut events = setup.engine.subscribe();
    setup.connect().await.expect("logged in as the account");
    assert!(drain(&mut events).contains(&EngineEvent::LentAccount {
        connection: setup.connection,
        name: "db01".to_owned(),
        account: ACCOUNT.to_owned(),
    }));
    assert_eq!(setup.calls("checkout-for"), 1, "one lease, one account");
    assert_eq!(setup.held(), 1);
    let stored = setup.db.connection(setup.connection).await.expect("there");
    assert_eq!(stored.username.as_deref(), Some("tester"));
    assert!(!setup.stored(ACCOUNT), "the account is in the database");

    setup
        .engine
        .dispatch(Command::LockVault)
        .await
        .expect("locked");
    setup
        .engine
        .dispatch(Command::DisconnectSession {
            id: setup.connection,
        })
        .await
        .expect("disconnected");
    assert_eq!(setup.calls("checkin"), 1);
    assert_eq!(setup.held(), 0);
}

/// A login the server refuses, a test and the end of rCommander give the lease back.
#[tokio::test]
async fn a_lent_account_goes_back_however_it_ends() {
    let server = TestServer::start(ServerOptions {
        user: Some("somebody-else".to_owned()),
        ..ServerOptions::new(host_key_a())
    })
    .await;
    let refused = Setup::lending(PASSWORD, ConnectionKind::Ssh, server.port).await;
    refused.trust(server.port).await;
    let mut events = refused.engine.subscribe();
    refused.connect().await.expect_err("no such account");
    assert_eq!(refused.calls("checkin"), 1);
    assert_eq!(refused.held(), 0);
    assert!(
        !drain(&mut events)
            .iter()
            .any(|event| matches!(event, EngineEvent::LentAccount { .. })),
        "nobody is logged in"
    );

    refused.secret(true).await.expect("lent");
    assert_eq!(refused.held(), 1);
    refused.engine.return_all_leases().await;
    assert_eq!(refused.calls("checkin"), 2);
    assert_eq!(refused.held(), 0);
}

/// FTP as SSH: a test gives the lease back, a kept session keeps it until its disconnect.
#[tokio::test]
async fn an_ftp_login_takes_the_account_and_gives_it_back() {
    let server = FtpServer::start(FtpOptions::default()).await;
    let setup = Setup::lending(FTP_PASSWORD, ConnectionKind::Ftp, server.port).await;
    let mut events = setup.engine.subscribe();
    let test = Command::TestConnection {
        id: setup.connection,
    };
    setup.engine.dispatch(test.clone()).await.expect("tested");
    assert!(drain(&mut events).iter().any(
        |event| matches!(event, EngineEvent::LentAccount { account, .. } if account == ACCOUNT)
    ));
    assert_eq!(setup.calls("checkin"), 1);
    assert_eq!(setup.held(), 0);

    let kept = setup.engine.open_ftp(setup.connection, true).await;
    kept.expect("opened");
    setup.engine.dispatch(test).await.expect("tested beside it");
    assert_eq!(
        setup.calls("checkout-for"),
        3,
        "the test borrows for itself"
    );
    assert_eq!(setup.calls("checkin"), 2, "and gives that back alone");
    assert_eq!(setup.held(), 1, "the kept session's");
    setup
        .engine
        .dispatch(Command::DisconnectSession {
            id: setup.connection,
        })
        .await
        .expect("disconnected");
    assert_eq!(setup.held(), 0);
    assert_eq!(setup.calls("checkin"), 3);

    let refused = Setup::lending("not-the-password", ConnectionKind::Ftp, server.port).await;
    let opened = refused.engine.open_ftp(refused.connection, true).await;
    assert!(opened.is_err(), "the server refuses it");
    assert_eq!(refused.calls("checkin"), 1);
    assert_eq!(refused.held(), 0);
}

/// A password for one account and a key for another make no login; both leases go back.
#[tokio::test]
async fn two_lent_accounts_are_no_login() {
    let server = TestServer::start(ServerOptions::new(host_key_a())).await;
    let mut bed = SecretsBed::new();
    let [id, value, one, other] =
        [LEASE_ID, PASSWORD, ACCOUNT, "lent-other"].map(|text| bed.data(text.as_bytes()));
    // The field is local 2: 0 is the password.
    let body = format!(
        "(if (result i32) (i32.eqz (local.get 2)) (then {}) (else {}))",
        ok_grant(id, value, Some(one), None),
        ok_grant(id, value, Some(other), None)
    );
    let bed = bed.body(Export::CheckoutFor, body);
    let setup = Setup::new(&bed, LENDING, ConnectionKind::Ssh, server.port).await;
    setup.save(ADDRESS, true, TOKEN).await.expect("approved");
    setup.map(SecretKind::Key).await;
    setup.trust(server.port).await;
    let refused = setup.connect().await.expect_err("two accounts");
    assert_eq!(refused.code(), "secret_source_failed");
    assert_eq!(server.auth_attempts(), 0, "nothing reached the login");
    assert_eq!(setup.calls("checkout-for"), 2);
    assert_eq!(setup.calls("checkin"), 2);
    assert_eq!(setup.held(), 0);
}

/// A name behind a proxy is the proxy's to resolve: no question for it leaves this computer.
#[tokio::test]
async fn a_name_behind_a_proxy_is_not_looked_up_here() {
    let setup = Setup::lending(PASSWORD, ConnectionKind::Ssh, 22).await;
    let id = setup.connection;
    let patch = ConnectionPatch {
        host: Some("localhost".to_owned()),
        ..ConnectionPatch::default()
    };
    let update = Command::UpdateConnection { id, patch };
    setup.engine.dispatch(update).await.expect("changed");
    let target = setup.engine.lease_target(id).await.expect("a target");
    let direct = setup.engine.target_address(id, &target).await;
    assert!(direct.is_some(), "a direct one is looked up");
    let save = SaveProxyRequest {
        fields: ProxyFields::Create {
            proxy: ProxyDraft {
                name: "office".to_owned(),
                host: "proxy.example.org".to_owned(),
                ..ProxyDraft::default()
            },
        },
        password: None,
    };
    let Ok(Outcome::Proxy { proxy }) = setup.engine.dispatch(Command::SaveProxy(save)).await else {
        panic!("a proxy");
    };
    let patch = ConnectionPatch {
        proxy_id: Some(proxy.id.0),
        ..ConnectionPatch::default()
    };
    let update = Command::UpdateConnection { id, patch };
    setup.engine.dispatch(update).await.expect("changed");
    assert_eq!(setup.engine.target_address(id, &target).await, None);
}
