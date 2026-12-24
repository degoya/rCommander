use super::*;
use crate::ftp::{
    pool::{Pool, Use, tests::config},
    test_server::{Options, TestServer},
};

/// A server that sends a listing line by line, each after `pause`, with five files in it, and a
/// lease of a pool whose timeout is `timeout`.
async fn dripping(pause: Duration, timeout: Duration) -> (TestServer, Lease) {
    let server = TestServer::start(Options {
        drip: Some(pause),
        ..Options::default()
    })
    .await;
    for name in ["a", "b", "c", "d", "e"] {
        std::fs::write(server.local(name), b"x").expect("file");
    }
    let mut config = config(&server);
    config.timeout = timeout;
    let pool = Pool::open(config).await.expect("open");
    let lease = pool.lease(Use::Command).await.expect("lease");
    (server, lease)
}

fn timed_out(failure: &Failure) -> bool {
    matches!(failure, Failure::Broken(error) if error.kind() == io::ErrorKind::TimedOut)
}

/// Seven lines (`.` and `..` too), half a second each: longer than the timeout as a whole, never
/// that long without data. Both ways of reading it come to the end.
#[tokio::test]
async fn a_listing_that_keeps_arriving_outlasts_the_timeout() {
    let (_server, mut lease) = dripping(Duration::from_millis(500), Duration::from_secs(2)).await;
    let whole = lease.listing("MLSD").await.expect("whole");
    assert_eq!(whole.split(|&byte| byte == b'\n').count(), 8);

    let mut listing = lease.listing_open("MLSD").await.expect("opened");
    let mut read = 0;
    while let Some(chunk) = lease.listing_chunk(&mut listing).await.expect("a chunk") {
        read += chunk.len();
    }
    lease.listing_end(listing).await.expect("ended");
    assert_eq!(read, whole.len());
}

#[tokio::test]
async fn a_listing_without_data_ends_at_the_timeout() {
    let (_server, mut lease) = dripping(Duration::from_secs(30), Duration::from_secs(1)).await;
    let failure = lease.listing("MLSD").await.expect_err("stalled");
    assert!(timed_out(&failure), "{failure:?}");
}

#[tokio::test]
async fn a_listing_past_its_limit_ends_although_data_arrives() {
    let (_server, mut lease) = dripping(Duration::from_millis(500), Duration::from_secs(10)).await;
    let mut listing = lease.listing_open("MLSD").await.expect("opened");
    listing.deadline = Instant::now() + Duration::from_millis(1_200);
    let failure = loop {
        match lease.listing_chunk(&mut listing).await {
            Ok(Some(_)) => {}
            Ok(None) => panic!("the listing ended before its limit"),
            Err(failure) => break failure,
        }
    };
    assert!(timed_out(&failure), "{failure:?}");
}

#[tokio::test]
async fn a_listing_past_the_byte_limit_is_a_protocol_failure() {
    let (_server, mut lease) = dripping(Duration::ZERO, Duration::from_secs(10)).await;
    let mut listing = lease.listing_open("MLSD").await.expect("opened");
    listing.read = LISTING_MAX;
    let failure = lease
        .listing_chunk(&mut listing)
        .await
        .expect_err("too large");
    let Failure::Broken(error) = failure else {
        panic!("a broken transfer: {failure:?}");
    };
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    let inner = error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<FtpError>())
        .expect("an FtpError inside");
    assert_eq!(inner.code(), "ftp_protocol");
}
