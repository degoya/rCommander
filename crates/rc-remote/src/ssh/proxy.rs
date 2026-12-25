//! SSH through a proxy (RC-130-76): SOCKS5 (`socks5.rs`) or HTTP CONNECT (`http.rs`).
//!
//! The proxy opens the TCP connection and carries bytes; the handshake, the host-key check under
//! the server's own name and the login are the session's, end to end. The server's name goes to
//! the proxy as it is: nothing here looks it up. A proxy that fails in any way ends the setup -
//! there is no direct attempt.
//!
//! What a proxy answers is foreign input: its length is bounded, not a byte behind the answer is
//! read (a server's banner may follow at once), and none of its text gets into an error. The
//! login goes out only when one is set, in clear up to the proxy as both protocols have it; the
//! buffers that held it are wiped.

mod http;
mod socks5;

use std::{fmt, io, net::IpAddr, sync::Arc, time::Duration};

use secrecy::SecretString;
use tokio::{
    io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _},
    net::TcpStream,
    time::timeout,
};
use tokio_util::sync::CancellationToken;

use crate::{
    dial,
    ssh::{Credentials, HostKeyGate, SessionOptions, SshError, SshSession, SshTarget},
};

/// The protocol a proxy speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProxyKind {
    /// SOCKS5 (RFC 1928), with a user name and password (RFC 1929) or without.
    Socks5,
    /// HTTP's `CONNECT`, with the Basic login or without.
    HttpConnect,
}

/// A proxy on the way to a server.
#[derive(Debug, Clone)]
pub struct Proxy {
    pub kind: ProxyKind,
    pub host: String,
    pub port: u16,
    /// Sent only when set.
    pub login: Option<ProxyLogin>,
}

impl Proxy {
    /// `host:port`, as the errors name it; an IPv6 address in brackets.
    #[must_use]
    pub fn address(&self) -> String {
        let host = self.host.trim();
        if host.contains(':') {
            format!("[{host}]:{}", self.port)
        } else {
            format!("{host}:{}", self.port)
        }
    }

    fn failed(&self, failure: ProxyFailure) -> SshError {
        SshError::Proxy {
            proxy: self.address(),
            failure,
        }
    }
}

/// The user name and password of a proxy. `Debug` shows neither.
#[derive(Clone)]
pub struct ProxyLogin {
    pub user: String,
    pub password: SecretString,
}

impl fmt::Debug for ProxyLogin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProxyLogin").finish_non_exhaustive()
    }
}

/// Why a proxy did not open the way. Every `reason` is this program's own words.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProxyFailure {
    /// No connection to the proxy, a broken one, or no answer in time.
    #[error("cannot be reached: {reason}")]
    Unreachable { reason: String },
    /// It wants a user name and a password, and none is set.
    #[error("wants a user name and a password")]
    LoginRequired,
    #[error("did not accept the user name or the password")]
    LoginRefused,
    /// It answered, and does not connect to the server.
    #[error("did not open the connection: {reason}")]
    Refused { reason: String },
    /// Its answer is not one of its protocol, or the protocol cannot carry what is asked for.
    #[error("cannot be used: {reason}")]
    Protocol { reason: String },
}

impl SshSession {
    /// [`SshSession::connect`] through `proxy`, which opens the TCP connection to `target`'s host
    /// and port. The proxy resolves the host's name; the gate checks the key under it. Reaching
    /// the proxy and its answer count together towards [`SessionOptions::connect_timeout`].
    ///
    /// # Errors
    ///
    /// As [`SshSession::connect`]; whatever goes wrong up to the open connection is
    /// [`SshError::Proxy`], and nothing is tried without the proxy.
    pub async fn connect_through(
        proxy: &Proxy,
        target: &SshTarget,
        options: &SessionOptions,
        gate: Arc<dyn HostKeyGate>,
        credentials: &dyn Credentials,
        cancel: &CancellationToken,
    ) -> Result<Self, SshError> {
        let work = async {
            if target.user.trim().is_empty() {
                return Err(SshError::NoUsername);
            }
            let stream = open(proxy, target, options.connect_timeout)
                .await
                .map_err(|failure| proxy.failed(failure))?;
            tracing::debug!(proxy = %proxy.address(), "connected through a proxy");
            Self::over(stream, target, options, gate, credentials, None).await
        };
        // Boxed as in `connect`.
        tokio::select! {
            biased;
            () = cancel.cancelled() => Err(SshError::Cancelled),
            session = Box::pin(work) => session,
        }
    }
}

/// The connection to `target` that `proxy` opened, ready for the server's first byte.
async fn open(
    proxy: &Proxy,
    target: &SshTarget,
    limit: Duration,
) -> Result<TcpStream, ProxyFailure> {
    // What cannot be asked for fails here, before the proxy hears of it.
    let request = Request::new(proxy, target.host.trim(), target.port)?;
    let work = async {
        let mut stream = dial::connect(proxy.host.trim(), proxy.port)
            .await
            .map_err(|error| ProxyFailure::Unreachable {
                reason: error.kind().to_string(),
            })?;
        request.run(&mut stream).await?;
        Ok::<_, ProxyFailure>(stream)
    };
    timeout(limit, work).await.unwrap_or_else(|_| {
        Err(ProxyFailure::Unreachable {
            reason: format!("no answer within {} s", limit.as_secs()),
        })
    })
}

/// What is said to a proxy, put together and checked before it is dialled.
enum Request {
    Socks5(socks5::Request),
    Http(http::Request),
}

impl Request {
    fn new(proxy: &Proxy, host: &str, port: u16) -> Result<Self, ProxyFailure> {
        let host = Host::parse(host)?;
        let login = proxy.login.as_ref();
        Ok(match proxy.kind {
            ProxyKind::Socks5 => Self::Socks5(socks5::Request::new(&host, port, login)?),
            ProxyKind::HttpConnect => Self::Http(http::Request::new(&host, port, login)?),
        })
    }

    /// Speaks to the proxy on `stream`. On success the next byte read from it is the server's.
    async fn run<S>(&self, stream: &mut S) -> Result<(), ProxyFailure>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        match self {
            Self::Socks5(request) => request.run(stream).await,
            Self::Http(request) => request.run(stream).await,
        }
    }
}

/// The server's host as a proxy is told it.
enum Host<'a> {
    Address(IpAddr),
    Name(&'a str),
}

impl<'a> Host<'a> {
    /// An IP address, or a name the proxy resolves. A character that would end or split the
    /// request, or the `host:port` in it, is refused.
    fn parse(host: &'a str) -> Result<Self, ProxyFailure> {
        if let Ok(address) = host.parse() {
            return Ok(Self::Address(address));
        }
        let splits = |c: char| c.is_control() || c.is_whitespace() || ":/?#@[]\\".contains(c);
        if host.is_empty() || host.contains(splits) {
            return Err(protocol(
                "the server's name is not one a proxy can be given",
            ));
        }
        Ok(Self::Name(host))
    }
}

fn protocol(reason: &str) -> ProxyFailure {
    ProxyFailure::Protocol {
        reason: reason.to_owned(),
    }
}

/// The next `N` bytes of the proxy's answer, and none after them.
async fn take<const N: usize>(
    stream: &mut (impl AsyncRead + Unpin),
) -> Result<[u8; N], ProxyFailure> {
    let mut bytes = [0; N];
    stream
        .read_exact(&mut bytes)
        .await
        .map_err(|error| broken(&error))?;
    Ok(bytes)
}

async fn send(stream: &mut (impl AsyncWrite + Unpin), bytes: &[u8]) -> Result<(), ProxyFailure> {
    stream
        .write_all(bytes)
        .await
        .map_err(|error| broken(&error))?;
    stream.flush().await.map_err(|error| broken(&error))
}

/// The connection to the proxy broke during the talk.
fn broken(error: &io::Error) -> ProxyFailure {
    if error.kind() == io::ErrorKind::UnexpectedEof {
        return protocol("it ended the connection in the middle of its answer");
    }
    ProxyFailure::Unreachable {
        reason: error.kind().to_string(),
    }
}

#[cfg(test)]
#[path = "proxy_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "proxy_session_tests.rs"]
mod session_tests;

#[cfg(test)]
#[path = "proxy_live_tests.rs"]
mod live;
