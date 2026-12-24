//! The TCP connection to a server whose name may have several addresses, for SSH and FTP alike
//! (RC-130-34).
//!
//! The addresses are tried in the resolver's order. One that has not answered after [`HEAD_START`]
//! gets the next one beside it, one that failed is followed by the next at once; the first
//! connection to come up is used and the others are dropped. So an address that swallows packets
//! (IPv6 without a way out, say) does not use up the time the caller
//! allows for the whole connect.

use std::{io, net::SocketAddr, time::Duration};

use futures_util::{StreamExt as _, stream::FuturesUnordered};
use tokio::net::{TcpStream, lookup_host};

/// How long an address is tried alone before the next one starts beside it: the connection
/// attempt delay RFC 8305 recommends.
const HEAD_START: Duration = Duration::from_millis(250);

/// A connection to `host` on `port`, over the first of its addresses that answers. Without a
/// limit of its own: the caller has one.
///
/// # Errors
///
/// The name does not resolve, or no address takes the connection (the last failure).
pub(crate) async fn connect(host: &str, port: u16) -> io::Result<TcpStream> {
    let addresses: Vec<SocketAddr> = lookup_host((host, port)).await?.collect();
    first_of(addresses, TcpStream::connect::<SocketAddr>).await
}

/// The first of `addresses` that `dial` reaches.
async fn first_of<T, F>(addresses: Vec<SocketAddr>, dial: impl Fn(SocketAddr) -> F) -> io::Result<T>
where
    F: Future<Output = io::Result<T>>,
{
    let mut waiting = addresses.into_iter();
    let mut running = FuturesUnordered::new();
    let mut failure = io::Error::new(
        io::ErrorKind::InvalidInput,
        "the host name has no address to connect to",
    );
    loop {
        if let Some(address) = waiting.next() {
            running.push(dial(address));
        }
        tokio::select! {
            answer = running.next() => match answer {
                Some(Ok(connected)) => return Ok(connected),
                Some(Err(error)) => failure = error,
                // Every address failed.
                None => return Err(failure),
            },
            () = tokio::time::sleep(HEAD_START), if waiting.len() > 0 => {}
        }
    }
}

#[cfg(test)]
#[path = "dial_tests.rs"]
mod tests;
