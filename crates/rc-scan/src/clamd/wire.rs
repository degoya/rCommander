//! The three commands this client knows, `zPING`, `zVERSION` and `zINSTREAM`, each on a connection of
//! its own. The `z` asks for answers that end in a NUL: one without it was cut off and counts for
//! nothing.

use std::{future::Future, io, time::Duration};

use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};

use super::{
    Address, Places, reply,
    socket::{self, Refused},
};
use crate::{Reason, Scanned};

/// One part of a content on its way.
const PART: usize = 64 * 1024;
/// An answer longer than this is none of clamd's.
const MAX_REPLY: usize = 4 * 1024;

trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

type Connection = Box<dyn Stream>;

/// Sends a command without content and returns the answer. A daemon that is alive answers at once,
/// so this waits only as long as one written part may take.
pub(super) async fn command(
    address: &Address,
    places: &Places,
    command: &[u8],
) -> Result<String, Reason> {
    let mut connection = connect(address, places).await?;
    let wait = places.times.write;
    step(wait, connection.write_all(command)).await?;
    answer(&mut connection, wait).await
}

/// Sends a content whole and returns what clamd makes of it.
pub(super) async fn instream(
    address: &Address,
    places: &Places,
    bytes: &[u8],
) -> Result<Scanned, Reason> {
    let mut connection = connect(address, places).await?;
    let times = places.times;
    match send(&mut connection, times.write, bytes).await {
        Ok(()) => Ok(reply::scanned(&answer(&mut connection, times.reply).await?)),
        Err(Reason::ScannerTimeout) => Err(Reason::ScannerTimeout),
        // clamd closes the connection when a content is too large for it, and says so before. What
        // it says cannot be "no finding": it has not seen the whole content.
        Err(reason) => match answer(&mut connection, times.write).await {
            Ok(said) => match reply::scanned(&said) {
                Scanned::Clear => Err(reason),
                scanned => Ok(scanned),
            },
            Err(_) => Err(reason),
        },
    }
}

/// The command, the content in parts with their length before each, and the empty part at the end.
async fn send(connection: &mut Connection, wait: Duration, bytes: &[u8]) -> Result<(), Reason> {
    step(wait, connection.write_all(b"zINSTREAM\0")).await?;
    for part in bytes.chunks(PART) {
        let length = u32::try_from(part.len()).expect("a part is 64 KiB at most");
        step(wait, connection.write_all(&length.to_be_bytes())).await?;
        step(wait, connection.write_all(part)).await?;
    }
    step(wait, connection.write_all(&0_u32.to_be_bytes())).await
}

async fn connect(address: &Address, places: &Places) -> Result<Connection, Reason> {
    let connecting = async {
        Ok::<Connection, Refused>(match address {
            Address::Tcp(address) => Box::new(TcpStream::connect(address).await?),
            Address::Unix(path) => Box::new(socket::open(path, places.base.as_deref()).await?),
        })
    };
    match timeout(places.times.connect, connecting).await {
        Err(_) => Err(Reason::ScannerTimeout),
        Ok(Ok(connection)) => Ok(connection),
        Ok(Err(Refused::Untrusted(why))) => {
            tracing::warn!("the virus scanner's socket is not used: {why}");
            Err(Reason::ScannerRefused)
        }
        Ok(Err(Refused::Io(error))) => {
            tracing::debug!("no connection to clamd: {error}");
            Err(if error.kind() == io::ErrorKind::PermissionDenied {
                Reason::ScannerRefused
            } else {
                Reason::NoScanner
            })
        }
    }
}

/// One step on an open connection, within `wait`.
async fn step<T>(wait: Duration, doing: impl Future<Output = io::Result<T>>) -> Result<T, Reason> {
    match timeout(wait, doing).await {
        Err(_) => Err(Reason::ScannerTimeout),
        Ok(Ok(done)) => Ok(done),
        Ok(Err(error)) => {
            tracing::debug!("the connection to clamd broke: {error}");
            Err(Reason::ScannerAnswer)
        }
    }
}

/// One whole answer, up to its NUL.
async fn answer(connection: &mut Connection, wait: Duration) -> Result<String, Reason> {
    let reading = async {
        let mut said = Vec::new();
        let mut part = [0_u8; 512];
        loop {
            let read = connection.read(&mut part).await?;
            if read == 0 {
                return Ok::<Option<Vec<u8>>, io::Error>(None);
            }
            if let Some(end) = part[..read].iter().position(|byte| *byte == 0) {
                said.extend_from_slice(&part[..end]);
                return Ok((said.len() <= MAX_REPLY).then_some(said));
            }
            said.extend_from_slice(&part[..read]);
            if said.len() > MAX_REPLY {
                return Ok(None);
            }
        }
    };
    match step(wait, reading).await? {
        Some(said) => Ok(String::from_utf8_lossy(&said).into_owned()),
        None => {
            tracing::debug!("clamd's answer was cut off or too long");
            Err(Reason::ScannerAnswer)
        }
    }
}
