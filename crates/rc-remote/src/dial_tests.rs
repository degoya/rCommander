use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

use tokio::net::TcpListener;

use super::*;
use crate::recover::LockOrRecover as _;

fn address(last: u8) -> SocketAddr {
    SocketAddr::from(([192, 0, 2, last], 22))
}

fn refused() -> io::Error {
    io::Error::from(io::ErrorKind::ConnectionRefused)
}

/// The first address swallows packets: the second one is reached all the same, long before the
/// ten seconds an SSH connect has.
#[tokio::test]
async fn an_address_that_never_answers_leaves_the_next_one_its_turn() {
    let dial = |to: SocketAddr| async move {
        if to == address(1) {
            std::future::pending::<()>().await;
        }
        Ok::<_, io::Error>(to)
    };
    let reached = tokio::time::timeout(
        Duration::from_secs(5),
        first_of(vec![address(1), address(2)], dial),
    )
    .await
    .expect("the second address had its turn");
    assert_eq!(reached.expect("connected"), address(2));
}

/// The first address answers late, but first: it is not given up for the one beside it.
#[tokio::test]
async fn a_slow_address_is_not_given_up() {
    let dial = |to: SocketAddr| async move {
        if to == address(1) {
            tokio::time::sleep(HEAD_START * 2).await;
            return Ok(to);
        }
        std::future::pending::<io::Result<SocketAddr>>().await
    };
    let reached = tokio::time::timeout(
        Duration::from_secs(5),
        first_of(vec![address(1), address(2)], dial),
    )
    .await
    .expect("the first address kept its turn");
    assert_eq!(reached.expect("connected"), address(1));
}

/// An address that answers in time is the only one the server sees.
#[tokio::test]
async fn an_address_that_answers_is_the_only_one_tried() {
    let tried = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&tried);
    let dial = move |to: SocketAddr| {
        seen.lock_or_recover("dial.tried").push(to);
        std::future::ready(Ok(to))
    };
    let reached = first_of(vec![address(1), address(2)], dial).await;
    assert_eq!(reached.expect("connected"), address(1));
    assert_eq!(*tried.lock_or_recover("dial.tried"), [address(1)]);
}

#[tokio::test]
async fn failed_addresses_are_followed_at_once_and_the_last_failure_is_told() {
    let addresses: Vec<SocketAddr> = (1..=40).map(address).collect();
    let started = Instant::now();
    let error = first_of(addresses, |_| std::future::ready(Err::<(), _>(refused())))
        .await
        .expect_err("no address answers");
    assert_eq!(error.kind(), io::ErrorKind::ConnectionRefused);
    assert!(
        started.elapsed() < HEAD_START * 20,
        "a refusal is not waited on: {:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn no_address_is_a_failure() {
    let error = first_of(Vec::new(), |_| std::future::ready(Ok(())))
        .await
        .expect_err("nothing to connect to");
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
}

#[tokio::test]
async fn a_real_connection_comes_up() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    let stream = connect("127.0.0.1", port).await.expect("connected");
    assert_eq!(stream.peer_addr().expect("peer").port(), port);
}
