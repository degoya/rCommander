//! Where clamd listens: a socket on this computer, or a port of it that a person entered.

use std::{
    fmt,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
    str::FromStr,
};

/// clamd's port when an address names none.
pub const DEFAULT_PORT: u16 = 3310;

/// Where clamd listens. Never another computer: the contents of files go there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Address {
    /// A socket, checked before every use.
    Unix(PathBuf),
    /// `127.0.0.1` or `::1` with a port. Who listens there cannot be checked, so only a person
    /// enters one.
    Tcp(SocketAddr),
}

/// The text is no address of this computer's clamd.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadAddress;

impl fmt::Display for BadAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("neither a socket's absolute path nor a port of 127.0.0.1 or [::1]")
    }
}

impl std::error::Error for BadAddress {}

impl FromStr for Address {
    type Err = BadAddress;

    /// Reads `/run/clamav/clamd.ctl`, `unix:/run/clamav/clamd.ctl`, `127.0.0.1`, `127.0.0.1:3310`,
    /// `[::1]:3310`; `tcp:` or `tcp://` in front of the last ones is accepted.
    fn from_str(text: &str) -> Result<Self, BadAddress> {
        let text = text.trim();
        if text.chars().any(char::is_control) {
            return Err(BadAddress);
        }
        let path = text.strip_prefix("unix:").unwrap_or(text);
        if path.starts_with('/') {
            return Ok(Self::Unix(Path::new(path).to_owned()));
        }
        let host = text.strip_prefix("tcp:").unwrap_or(text);
        let host = host.strip_prefix("//").unwrap_or(host);
        let address = host
            .parse::<SocketAddr>()
            .or_else(|_| {
                host.trim_start_matches('[')
                    .trim_end_matches(']')
                    .parse::<IpAddr>()
                    .map(|ip| SocketAddr::new(ip, DEFAULT_PORT))
            })
            .map_err(|_| BadAddress)?;
        let own = [
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(Ipv6Addr::LOCALHOST),
        ];
        if own.contains(&address.ip()) && address.port() != 0 {
            Ok(Self::Tcp(address))
        } else {
            Err(BadAddress)
        }
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unix(path) => write!(f, "{}", path.display()),
            Self::Tcp(address) => write!(f, "{address}"),
        }
    }
}

#[cfg(test)]
#[path = "address_tests.rs"]
mod tests;
