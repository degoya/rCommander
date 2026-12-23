//! What a chain of jump hosts was lent goes back however its login or session ends, and a return
//! its source refused is made up for (RC-130-11), against in-process servers.

use std::time::Duration;

use rc_plugin_host::testbed::secrets::{Export, LENT, SecretsBed, get_over_http};
use rc_remote::testkit::PASSWORD;
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::TcpListener,
};

use super::{
    claim_tests::server,
    returns::RETRY_FIRST,
    test_setup::{ACCOUNT, LENDING, Setup, TOKEN, account_bed, drain},
};
use crate::{Command, ConnectionId, ConnectionKind, EngineEvent};

/// The connection to `goal` through two jump hosts, each logged in to with a lent password.
async fn behind_two(goal: u16) -> (Setup, ConnectionId, [rc_remote::testkit::TestServer; 2]) {
    let hops = [server(ACCOUNT).await, server(ACCOUNT).await];
    let setup = Setup::lending(PASSWORD, ConnectionKind::Ssh, hops[0].port).await;
    setup.trust(hops[0].port).await;
    let second = setup.through(setup.connection, hops[1].port).await;
    let target = setup.through(second, goal).await;
    (setup, target, hops)
}

#[tokio::test]
async fn two_jump_hosts_get_their_leases_back_at_the_end_and_after_a_test() {
    let goal = server(ACCOUNT).await;
    let (setup, target, _hops) = behind_two(goal.port).await;
    setup.run(Command::ConnectSession { id: target }).await;
    assert_eq!(setup.moves(), (3, 0));
    setup.run(Command::DisconnectSession { id: target }).await;
    assert_eq!(setup.moves(), (3, 3), "after a disconnect");
    assert_eq!(setup.held(), 0);
    setup.run(Command::TestConnection { id: target }).await;
    assert_eq!(setup.moves(), (6, 6), "after a test");
    assert_eq!(setup.held(), 0);
}

#[tokio::test]
async fn two_jump_hosts_get_their_leases_back_after_a_failed_login() {
    let goal = server("somebody-else").await;
    let (setup, target, _hops) = behind_two(goal.port).await;
    let connect = Command::ConnectSession { id: target };
    let refused = setup.engine.dispatch(connect).await;
    refused.expect_err("no such account");
    assert_eq!(setup.moves(), (3, 3));
    assert_eq!(setup.held(), 0);
}

/// The login hangs at the target, both jump hosts logged in to, when its caller gives up.
#[tokio::test]
async fn two_jump_hosts_get_their_leases_back_after_a_cancelled_login() {
    let silent = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = silent.local_addr().expect("address").port();
    let (setup, target, _hops) = behind_two(port).await;
    let connect = Command::ConnectSession { id: target };
    let reached = tokio::select! {
        _ = setup.engine.dispatch(connect) => false,
        accepted = silent.accept() => accepted.is_ok(),
    };
    assert!(reached, "the login waits for the target");
    let (lent, _) = setup.moves();
    assert!(lent >= 2, "both jump hosts at least: {lent}");
    setup.returned(lent).await;
    assert_eq!(setup.held(), 0);
}

/// Two sessions through one jump host: the first one's end leaves its lease with the second.
#[tokio::test]
async fn a_jump_hosts_lease_stays_while_another_session_goes_through_it() {
    let hop = server(ACCOUNT).await;
    let goals = [server(ACCOUNT).await, server(ACCOUNT).await];
    let setup = Setup::lending(PASSWORD, ConnectionKind::Ssh, hop.port).await;
    setup.trust(hop.port).await;
    let first = setup.through(setup.connection, goals[0].port).await;
    let second = setup.through(setup.connection, goals[1].port).await;
    setup.run(Command::ConnectSession { id: first }).await;
    setup.run(Command::ConnectSession { id: second }).await;
    assert_eq!(setup.moves(), (3, 0), "the jump host's is shared");
    setup.run(Command::DisconnectSession { id: first }).await;
    assert_eq!(setup.moves(), (3, 1), "the first target's alone");
    assert_eq!(setup.held(), 1);
    setup.run(Command::DisconnectSession { id: second }).await;
    assert_eq!(setup.moves(), (3, 3));
    assert_eq!(setup.held(), 0);
}

/// A source that is asked to take a lease back over the network, at an address where nobody
/// answers yet; a lease was lent, refused on its way back, and is owed. Its port follows.
async fn owing() -> (Setup, u16) {
    let free = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = free.local_addr().expect("address").port();
    drop(free);
    let mut bed: SecretsBed = account_bed(LENT);
    let (method, url) = (bed.data(b"GET"), bed.data(b"/v1/return"));
    // `result<_, failure>` has the layout of `get`'s answer.
    let bed = bed.body(Export::Checkin, get_over_http(method, url));
    let setup = Setup::new(&bed, LENDING, ConnectionKind::Ssh, 22).await;
    let address = format!("http://127.0.0.1:{port}/");
    setup.save(&address, true, TOKEN).await.expect("approved");

    let mut events = setup.engine.subscribe();
    let login = setup.engine.lease_claim();
    let lent = setup.engine.secret_for(setup.password(), true, &login);
    lent.await.expect("lent");
    setup.engine.end_claim(&login).await;
    assert_eq!((setup.moves(), owed(&setup)), ((1, 1), 1), "refused");
    assert_eq!(setup.held(), 0);
    let told = drain(&mut events);
    assert!(
        told.iter()
            .any(|event| matches!(event, EngineEvent::LeaseNotReturned { .. })),
        "{told:?}"
    );
    (setup, port)
}

fn owed(setup: &Setup) -> usize {
    setup.engine.inner.remotes.leases.returns.owed()
}

/// The vault answers at `port` from now on.
async fn answering(port: u16) {
    let listener = TcpListener::bind(("127.0.0.1", port)).await.expect("bind");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut request = [0_u8; 4096];
            let _ = stream.read(&mut request).await;
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
        }
    });
}

/// A refused return comes again by itself after a while, and once it is taken nothing is owed.
#[tokio::test]
async fn a_refused_return_is_repeated_after_a_while() {
    let (setup, port) = owing().await;
    answering(port).await;
    assert_eq!(owed(&setup), 1);
    // The task that waits has begun to; only its wait is cut short.
    tokio::time::sleep(Duration::from_millis(20)).await;
    tokio::time::pause();
    tokio::time::advance(RETRY_FIRST).await;
    tokio::time::resume();
    setup.returned(2).await;
    for _ in 0..500 {
        if owed(&setup) == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!((setup.moves(), owed(&setup)), ((1, 2), 0));
}

/// What is still owed as rCommander ends is given back then.
#[tokio::test]
async fn a_refused_return_is_repeated_at_the_end() {
    let (setup, port) = owing().await;
    answering(port).await;
    setup.engine.return_all_leases().await;
    assert_eq!((setup.moves(), owed(&setup)), ((1, 2), 0));
}
