//! ClamAV through its daemon `clamd` (RC-130-60), for Linux and macOS. Only the bytes of a content
//! go to it: no name, no path, no file handle, and nowhere but to this computer.
//!
//! The protocol and its stand-in in the tests are adapted from rDownloader's
//! `crates/rd-extract/src/clamd.rs` and `fake_clamd.rs` (GPL-3.0-or-later, the same authors).
//! Stricter here: a socket is checked before it is used (`socket.rs`), clamd's own limits are read
//! (`config.rs`), and only a whole `stream: OK` for a whole content is "no finding".
//!
//! `OK` does not always mean "looked at": out of the box clamd says it about a content over its
//! `MaxFileSize` too. So nothing over the known limits is sent, and [`Info::silent_limits`] says
//! where parts of a container may have been left out.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use async_trait::async_trait;
use tokio::sync::Mutex;

use crate::{Info, Reason, Sample, Scanned, Scanner};

mod address;
mod config;
mod reply;
mod socket;
mod wire;

pub use address::{Address, BadAddress, DEFAULT_PORT};

use config::Config;
use reply::Version;

/// The largest content clamd takes for whole when its configuration cannot be read: the
/// `MaxFileSize` Debian's package writes.
const UNKNOWN_LIMIT: u64 = 25 * 1024 * 1024;
/// ClamAV skips contents up to this size and answers `OK`.
const SKIPPED: usize = 5;

/// Where clamd's configuration lies: Debian, Fedora, others, Homebrew on both kinds of Mac.
const CONFIGS: &[&str] = &[
    "/etc/clamav/clamd.conf",
    "/etc/clamd.d/scan.conf",
    "/etc/clamd.conf",
    #[cfg(target_os = "macos")]
    "/opt/homebrew/etc/clamav/clamd.conf",
    #[cfg(target_os = "macos")]
    "/usr/local/etc/clamav/clamd.conf",
];
/// Where its socket lies when no configuration says so. Never anything under `/tmp`.
const SOCKETS: &[&str] = &[
    "/run/clamav/clamd.ctl",
    "/run/clamav/clamd.sock",
    "/run/clamd.scan/clamd.sock",
];

/// How long each step may take.
#[derive(Clone, Copy)]
struct Times {
    connect: Duration,
    write: Duration,
    /// Above clamd's own `MaxScanTime` of 120 s.
    reply: Duration,
}

/// Where to look, and how long to wait: the tests have their own.
struct Places {
    configs: Vec<PathBuf>,
    sockets: Vec<PathBuf>,
    /// The folders from this one upwards are not checked. Always `None` in the program.
    base: Option<PathBuf>,
    times: Times,
}

impl Default for Places {
    fn default() -> Self {
        let paths = |list: &[&str]| list.iter().map(PathBuf::from).collect();
        Self {
            configs: paths(CONFIGS),
            sockets: paths(SOCKETS),
            base: None,
            times: Times {
                connect: Duration::from_secs(5),
                write: Duration::from_secs(30),
                reply: Duration::from_secs(150),
            },
        }
    }
}

/// The scanner found: where it listens and what is known of it.
#[derive(Debug)]
struct Found {
    address: Address,
    version: Version,
    limit: u64,
    silent_limits: bool,
}

/// ClamAV on this computer.
pub struct Clamd {
    address: Option<Address>,
    max_bytes: u64,
    places: Places,
    found: Mutex<Option<Arc<Found>>>,
}

impl Clamd {
    /// A scanner at `address`, or wherever clamd's configuration says when it is `None`, for
    /// contents up to `max_bytes`. Nothing is read or connected yet.
    #[must_use]
    pub fn new(address: Option<Address>, max_bytes: u64) -> Self {
        Self::with_places(address, max_bytes, Places::default())
    }

    fn with_places(address: Option<Address>, max_bytes: u64, places: Places) -> Self {
        Self {
            address,
            max_bytes,
            places,
            found: Mutex::new(None),
        }
    }

    /// The scanner as it was found, looked for when it was not yet.
    async fn found(&self) -> Result<Arc<Found>, Reason> {
        let mut found = self.found.lock().await;
        if let Some(found) = &*found {
            return Ok(found.clone());
        }
        let new = Arc::new(self.look().await?);
        *found = Some(new.clone());
        Ok(new)
    }

    /// Finds clamd and makes sure that it is one: `PING` first, before any content.
    async fn look(&self) -> Result<Found, Reason> {
        let (address, config) = self.locate().await?;
        let pong = wire::command(&address, &self.places, b"zPING\0").await?;
        if pong != "PONG" {
            tracing::warn!("what listens at the virus scanner's address is no clamd");
            return Err(Reason::ScannerAnswer);
        }
        let version = wire::command(&address, &self.places, b"zVERSION\0").await?;
        let version = reply::version(&version)?;
        let limit = config.as_ref().map_or(UNKNOWN_LIMIT, |config| {
            config.limit(version.has_small_defaults())
        });
        Ok(Found {
            address,
            version,
            limit: limit.min(self.max_bytes),
            silent_limits: !config.is_some_and(|config| config.reports_limits),
        })
    }

    /// Where clamd listens, with its configuration when it is the one of that address.
    async fn locate(&self) -> Result<(Address, Option<Config>), Reason> {
        let mut configs = Vec::new();
        for path in &self.places.configs {
            if let Some(config) = config::read(path).await {
                configs.push(config);
            }
        }
        if let Some(address) = &self.address {
            for config in configs {
                if same_place(&config, address).await {
                    return Ok((address.clone(), Some(config)));
                }
            }
            return Ok((address.clone(), None));
        }
        for config in configs {
            if let Some(socket) = config.socket.clone()
                && exists(&socket).await
            {
                return Ok((Address::Unix(socket), Some(config)));
            }
        }
        for socket in &self.places.sockets {
            if exists(socket).await {
                return Ok((Address::Unix(socket.clone()), None));
            }
        }
        Err(Reason::NoScanner)
    }
}

/// Whether something lies at `path`. A folder this user may not enter counts: the connection then
/// says why it fails.
async fn exists(path: &Path) -> bool {
    match tokio::fs::symlink_metadata(path).await {
        Ok(_) => true,
        Err(error) => error.kind() == std::io::ErrorKind::PermissionDenied,
    }
}

/// Whether `config` belongs to the clamd at `address`.
async fn same_place(config: &Config, address: &Address) -> bool {
    match address {
        Address::Tcp(address) => config.port == Some(address.port()),
        Address::Unix(path) => {
            let Some(socket) = &config.socket else {
                return false;
            };
            // `/var/run` is a link to `/run`.
            let (Ok(socket), Ok(path)) = (
                tokio::fs::canonicalize(socket).await,
                tokio::fs::canonicalize(path).await,
            ) else {
                return false;
            };
            socket == path
        }
    }
}

#[async_trait]
impl Scanner for Clamd {
    async fn info(&self) -> Result<Info, Reason> {
        self.close().await;
        let found = self.found().await?;
        Ok(Info {
            name: "ClamAV".to_owned(),
            version: found.version.engine.clone(),
            signatures: found.version.signatures.clone(),
            limit: found.limit,
            silent_limits: found.silent_limits,
        })
    }

    async fn scan(&self, sample: Sample) -> Scanned {
        if sample.bytes.len() <= SKIPPED {
            return Scanned::Unchecked(Reason::TooSmall);
        }
        let found = match self.found().await {
            Ok(found) => found,
            Err(reason) => return Scanned::Unchecked(reason),
        };
        if sample.bytes.len() as u64 > found.limit {
            return Scanned::Unchecked(Reason::TooLarge);
        }
        match wire::instream(&found.address, &self.places, &sample.bytes).await {
            Ok(scanned) => scanned,
            Err(reason) => {
                // It may have been restarted elsewhere or with other limits.
                self.close().await;
                Scanned::Unchecked(reason)
            }
        }
    }

    async fn close(&self) {
        *self.found.lock().await = None;
    }
}

#[cfg(test)]
#[path = "clamd/fake_clamd_tests.rs"]
mod fake;
#[cfg(test)]
#[path = "clamd/live_tests.rs"]
mod live;
#[cfg(test)]
#[path = "clamd_tests.rs"]
mod tests;
