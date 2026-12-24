//! Who uses what a secret source lends (RC-130-11), against in-process servers: a session keeps
//! its own leases and its jump hosts' until it ends, a login given up leaves none behind, and
//! what a source does not take back stays owed.

use std::time::Duration;

use rc_plugin_host::testbed::secrets::{Export, LEASE_ID, LENT, SecretsBed, ok_grant};
use rc_remote::{
    ftp::test_server::{Options as FtpOptions, PASSWORD as FTP_PASSWORD, TestServer as FtpServer},
    testkit::{PASSWORD, ServerOptions, TestServer, host_key_a},
};
use tokio::net::TcpListener;

use super::test_setup::{ACCOUNT, ADDRESS, ID, LENDING, SOURCE, Setup, TOKEN, drain};
use crate::{
    Command, ConnectionDraft, ConnectionId, ConnectionKind, EngineEvent, SecretKind, SecretRef,
    SecretSourceRef, settings::PLUGINS_ENABLED_KEY,
};

/// A server that takes `user` alone and carries jumps.
pub(super) async fn server(user: &str) -> TestServer {
    TestServer::start(ServerOptions {
        user: Some(user.to_owned()),
        direct_tcpip: true,
        ..ServerOptions::new(host_key_a())
    })
    .await
}

impl Setup {
    /// A connection to `port` through the setup's own one, its password lent as well.
    async fn behind(&self, port: u16) -> ConnectionId {
        self.through(self.connection, port).await
    }

    /// A connection to `port` through `jump`, its password lent as well.
    pub(super) async fn through(&self, jump: ConnectionId, port: u16) -> ConnectionId {
        let draft = ConnectionDraft {
            port: Some(i64::from(port)),
            username: Some("tester".to_owned()),
            jump_id: Some(jump),
            ..ConnectionDraft::new(format!("behind {port}"), "127.0.0.1")
        };
        let created = self.db.create_connection(None, &draft).await;
        let id = created.expect("created").id;
        self.run(Command::MapSecretSource(SecretSourceRef {
            connection_id: id,
            kind: SecretKind::Password,
            source: SOURCE.to_owned(),
            entry_id: "acct-18".to_owned(),
            entry_label: "behind".to_owned(),
        }))
        .await;
        self.trust(port).await;
        id
    }

    pub(super) async fn run(&self, command: Command) {
        self.engine.dispatch(command).await.expect("done");
    }

    /// The checkouts and the checkins so far.
    pub(super) fn moves(&self) -> (usize, usize) {
        (self.calls("checkout-for"), self.calls("checkin"))
    }

    pub(super) fn password(&self) -> SecretRef {
        SecretRef {
            connection: self.connection,
            kind: SecretKind::Password,
        }
    }

    /// Waits until `count` leases went back.
    pub(super) async fn returned(&self, count: usize) {
        for _ in 0..500 {
            if self.calls("checkin") == count {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("{} leases went back, not {count}", self.calls("checkin"));
    }
}

/// A session through a jump host holds that one's lease too, beside a session to the jump host
/// itself; each end gives back what nobody else uses.
#[tokio::test]
async fn a_session_keeps_the_leases_of_its_jump_hosts() {
    let (bastion, goal) = (server(ACCOUNT).await, server(ACCOUNT).await);
    let setup = Setup::lending(PASSWORD, ConnectionKind::Ssh, bastion.port).await;
    setup.trust(bastion.port).await;
    let target = setup.behind(goal.port).await;
    setup.run(Command::ConnectSession { id: target }).await;
    assert_eq!(setup.moves(), (2, 0));
    setup.connect().await.expect("the jump host itself");
    assert_eq!(setup.moves(), (2, 0), "the same lease");

    let bastion_session = Command::DisconnectSession {
        id: setup.connection,
    };
    setup.run(bastion_session).await;
    assert_eq!(setup.moves(), (2, 0), "the chain still runs through it");
    setup.run(Command::DisconnectSession { id: target }).await;
    assert_eq!(setup.moves(), (2, 2));
    assert_eq!(setup.held(), 0);

    setup.run(Command::TestConnection { id: target }).await;
    assert_eq!(setup.moves(), (4, 4), "a test gives back both");
}

/// A login that fails at the target gives back the jump host's lease as well.
#[tokio::test]
async fn a_failed_login_gives_back_the_whole_chains_leases() {
    let (bastion, goal) = (server(ACCOUNT).await, server("somebody-else").await);
    let setup = Setup::lending(PASSWORD, ConnectionKind::Ssh, bastion.port).await;
    setup.trust(bastion.port).await;
    let target = setup.behind(goal.port).await;
    let connect = Command::ConnectSession { id: target };
    setup
        .engine
        .dispatch(connect)
        .await
        .expect_err("no such account");
    assert_eq!(setup.moves(), (2, 2));
    assert_eq!(setup.held(), 0);
}

/// A login whose caller gives up - a dialog closed, an agent's script aborted - leaves no lease
/// behind.
#[tokio::test]
async fn a_login_given_up_gives_its_lease_back() {
    let silent = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = silent.local_addr().expect("address").port();
    let setup = Setup::lending(PASSWORD, ConnectionKind::Ssh, port).await;
    let connected = tokio::select! {
        _ = setup.connect() => false,
        accepted = silent.accept() => accepted.is_ok(),
    };
    assert!(connected, "the login waits for the server");
    setup.returned(1).await;
    assert_eq!(setup.moves(), (1, 1));
    assert_eq!(setup.held(), 0);
}

/// The account a source lent is no other user of the connection: the session stays (RC-130-23).
#[tokio::test]
async fn a_lent_account_keeps_its_session() {
    let goal = server(ACCOUNT).await;
    let setup = Setup::lending(PASSWORD, ConnectionKind::Ssh, goal.port).await;
    setup.trust(goal.port).await;
    setup.connect().await.expect("logged in");
    setup.connect().await.expect("the same session");
    assert_eq!(goal.accepts(), 1);
    assert_eq!(setup.moves(), (1, 0));
}

/// Two logins at once are lent one account; a test beside a session borrows its own.
#[tokio::test]
async fn logins_at_once_share_a_lease_and_a_test_does_not() {
    let goal = server(ACCOUNT).await;
    let setup = Setup::lending(PASSWORD, ConnectionKind::Ssh, goal.port).await;
    setup.trust(goal.port).await;
    let (first, second) = (setup.engine.lease_claim(), setup.engine.lease_claim());
    let read = |login| setup.engine.secret_for(setup.password(), true, login);
    let (one, other) = tokio::join!(read(&first), read(&second));
    assert!(one.expect("lent").is_some() && other.expect("shared").is_some());
    assert_eq!(setup.moves(), (1, 0));
    setup.engine.end_claim(&first).await;
    assert_eq!(setup.moves(), (1, 0));
    setup.engine.end_claim(&second).await;
    assert_eq!(setup.moves(), (1, 1));

    setup.connect().await.expect("connected");
    let test = Command::TestConnection {
        id: setup.connection,
    };
    setup.run(test).await;
    assert_eq!(setup.moves(), (3, 2));
    assert_eq!(setup.held(), 1, "the session's");
}

/// `sudo` and a login script get what the session logged in with, and once that has ended
/// nothing: no other account is lent for a session that is not its own.
#[tokio::test]
async fn a_running_session_is_lent_no_other_account() {
    let goal = server(ACCOUNT).await;
    for ended in [false, true] {
        let mut bed = SecretsBed::new();
        let [id, value, one, other] =
            [LEASE_ID, PASSWORD, ACCOUNT, "lent-other"].map(|text| bed.data(text.as_bytes()));
        // The field is local 2: 0 is the password.
        let body = format!(
            "(if (result i32) (i32.eqz (local.get 2)) (then {}) (else {}))",
            ok_grant(id, value, Some(one), ended.then_some(1)),
            ok_grant(id, value, Some(other), None)
        );
        let bed = bed.body(Export::CheckoutFor, body);
        let setup = Setup::new(&bed, LENDING, ConnectionKind::Ssh, goal.port).await;
        setup.save(ADDRESS, true, TOKEN).await.expect("approved");
        setup.map(SecretKind::Passphrase).await;
        setup.trust(goal.port).await;
        setup.connect().await.expect("connected");
        let read = setup.engine.resolve_secret(setup.password()).await;
        if ended {
            let refused = read.expect_err("it has ended");
            assert_eq!(refused.code(), "secret_source_lease_ended");
        } else {
            assert!(read.expect("the session's").is_some());
        }
        assert_eq!(setup.moves(), (1, 0), "nothing was lent again");

        let passphrase = SecretRef {
            kind: SecretKind::Passphrase,
            ..setup.password()
        };
        let refused = setup.engine.resolve_secret(passphrase).await;
        let refused = refused.expect_err("another account");
        assert_eq!(refused.code(), "secret_source_lease_ended");
        assert_eq!(setup.moves(), (2, 1), "that one went back");
    }
}

/// A changed connection closes its FTP session, whose lease goes back with it.
#[tokio::test]
async fn a_dropped_ftp_session_gives_its_lease_back() {
    let server = FtpServer::start(FtpOptions::default()).await;
    let setup = Setup::lending(FTP_PASSWORD, ConnectionKind::Ftp, server.port).await;
    let opened = setup.engine.open_ftp(setup.connection, true).await;
    opened.expect("opened");
    assert_eq!(setup.held(), 1);
    let unmap = Command::UnmapSecretSource {
        connection_id: setup.connection,
        kind: SecretKind::Password,
    };
    setup.run(unmap).await;
    assert_eq!(setup.moves(), (1, 1));
    assert_eq!(setup.held(), 0);

    setup.map(SecretKind::Password).await;
    let opened = setup.engine.open_ftp(setup.connection, true).await;
    opened.expect("opened again");
    setup.engine.forget_remotes().await;
    assert_eq!(setup.moves(), (2, 2));
}

/// A source that is switched off takes back what it lent before it stops.
#[tokio::test]
async fn a_source_switched_off_takes_its_leases_back_first() {
    let setup = Setup::lending(LENT, ConnectionKind::Ssh, 22).await;
    setup.secret(true).await.expect("lent");
    setup
        .run(Command::DisablePlugin { id: ID.to_owned() })
        .await;
    assert_eq!(setup.moves(), (1, 1));
    assert_eq!(setup.held(), 0);
    assert_eq!(setup.engine.inner.remotes.leases.returns.owed(), 0);
}

/// The switch for all plugins does the same as the one of a single source (RC-130-30).
#[tokio::test]
async fn all_plugins_switched_off_take_their_leases_back_first() {
    let setup = Setup::lending(LENT, ConnectionKind::Ssh, 22).await;
    setup.secret(true).await.expect("lent");
    let mut events = setup.engine.subscribe();
    let off = serde_json::Value::Bool(false);
    let stored = setup
        .engine
        .set_protected_setting(PLUGINS_ENABLED_KEY, &off)
        .await;
    stored.expect("off");
    assert_eq!(setup.moves(), (1, 1));
    assert_eq!(setup.held(), 0);
    assert_eq!(setup.engine.inner.remotes.leases.returns.owed(), 0);
    let told = drain(&mut events);
    let failed = |event: &EngineEvent| matches!(event, EngineEvent::LeaseNotReturned { .. });
    assert!(!told.iter().any(failed), "{told:?}");
}

/// A lease no source takes back is kept, the window told once without the secret, and given back
/// at the next checkout from that source.
#[tokio::test]
async fn what_is_not_taken_back_stays_owed() {
    let setup = Setup::lending(LENT, ConnectionKind::Ssh, 22).await;
    let owed = || setup.engine.inner.remotes.leases.returns.owed();
    let mut events = setup.engine.subscribe();
    let login = setup.engine.lease_claim();
    let lent = setup
        .engine
        .secret_for(setup.password(), true, &login)
        .await;
    lent.expect("lent");
    // Another window's switch: this one learns of it as it gives the lease back.
    let plugins = async |on: bool| setup.db.set(PLUGINS_ENABLED_KEY, &on).await;
    plugins(false).await.expect("off");
    setup.engine.end_claim(&login).await;
    setup.engine.settle_owed(None).await;
    assert_eq!((owed(), setup.moves()), (1, (1, 0)));
    let told: Vec<_> = drain(&mut events)
        .into_iter()
        .filter(|event| matches!(event, EngineEvent::LeaseNotReturned { .. }))
        .collect();
    let name = "Test source".to_owned();
    assert_eq!(told, [EngineEvent::LeaseNotReturned { name }], "once");

    plugins(true).await.expect("on");
    setup.secret(true).await.expect("lent again");
    assert_eq!((owed(), setup.moves()), (0, (2, 1)));
    setup.engine.return_all_leases().await;
    assert_eq!((owed(), setup.moves()), (0, (2, 2)));
}
