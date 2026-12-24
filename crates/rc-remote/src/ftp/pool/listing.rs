//! A listing read as it arrives (RC-080-46), chunk by chunk, so a panel shows the first entries
//! of a long directory while the rest still comes; [`Lease::listing`] collects it whole. Three
//! bounds hold: the configured timeout for each wait without data, [`LISTING_LIMIT`] for the
//! whole listing (RC-130-34) and [`LISTING_MAX`] bytes. A failure, or a listing given up half-way,
//! discards the connection, which still owes the transfer's reply.

use std::{io, time::Duration};

use tokio::{io::AsyncReadExt, time::Instant};

use super::Lease;
use crate::ftp::{
    connection::Transfer,
    error::{Failure, FtpError},
};

/// Bytes read from the data connection at once.
const CHUNK: usize = 64 * 1024;
/// The longest one listing may take, as over SFTP: a long directory on a slow line comes to its
/// end, a server that hands it out a few bytes at a time does not hold the connection forever.
const LISTING_LIMIT: Duration = Duration::from_secs(300);
/// The most bytes a directory listing may have, some 300 000 lines: a server that sends more
/// is broken or hostile, and the listing is not held in memory.
const LISTING_MAX: u64 = 64 * 1024 * 1024;

/// A listing command's transfer, open.
pub(crate) struct Listing {
    transfer: Transfer,
    name: &'static str,
    deadline: Instant,
    read: u64,
}

impl Lease {
    /// Runs a listing command (`MLSD`, `LIST`, `LIST -a`) and returns its raw bytes.
    pub async fn listing(&mut self, command: &'static str) -> Result<Vec<u8>, Failure> {
        let mut listing = self.listing_open(command).await?;
        let mut bytes = Vec::new();
        while let Some(chunk) = self.listing_chunk(&mut listing).await? {
            bytes.extend_from_slice(&chunk);
        }
        self.listing_end(listing).await?;
        Ok(bytes)
    }

    /// Starts a listing command; its bytes come from [`Lease::listing_chunk`], its end is
    /// [`Lease::listing_end`].
    pub async fn listing_open(&mut self, command: &'static str) -> Result<Listing, Failure> {
        let name = command.split(' ').next().unwrap_or(command);
        let transfer = self.open_data(name, command).await?;
        Ok(Listing {
            transfer,
            name,
            deadline: Instant::now() + LISTING_LIMIT,
            read: 0,
        })
    }

    /// The next bytes of `listing`, `None` at its end.
    pub async fn listing_chunk(
        &mut self,
        listing: &mut Listing,
    ) -> Result<Option<Vec<u8>>, Failure> {
        let mut chunk = vec![0; CHUNK];
        let due = listing.deadline.min(Instant::now() + self.timeout());
        let read = tokio::time::timeout_at(due, listing.transfer.read(&mut chunk)).await;
        let read = read.map(|result| {
            let count = result?;
            listing.read = listing.read.saturating_add(count as u64);
            if listing.read > LISTING_MAX {
                return Err(too_large());
            }
            Ok(count)
        });
        let read = read.map(|result| result.map_err(suppaftp::FtpError::ConnectionError));
        // The data is not the reply: `226` is still owed.
        match self.outcome(listing.name, read) {
            Ok(0) => Ok(None),
            Ok(count) => {
                chunk.truncate(count);
                Ok(Some(chunk))
            }
            Err(failure) => {
                // The transfer is dropped unfinished; the connection is not reused.
                self.discard();
                Err(failure)
            }
        }
    }

    /// Reads the completion reply of a listing read to its end.
    pub async fn listing_end(&mut self, listing: Listing) -> Result<(), Failure> {
        self.finish(listing.transfer).await
    }
}

/// The failure of a listing past [`LISTING_MAX`] bytes: an `ftp_protocol` one.
fn too_large() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        FtpError::Protocol(format!(
            "the directory listing is larger than {LISTING_MAX} bytes"
        )),
    )
}

#[cfg(test)]
#[path = "listing_tests.rs"]
mod tests;
