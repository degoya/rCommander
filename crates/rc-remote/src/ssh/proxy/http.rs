//! HTTP's `CONNECT` (RFC 9110, 9.3.6) with the Basic login (RFC 7617).
//!
//! The answer is read byte by byte: what follows its empty line is the server's already.

use std::net::SocketAddr;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use secrecy::{ExposeSecret as _, zeroize::Zeroizing};
use tokio::io::{AsyncRead, AsyncWrite};

use super::{Host, ProxyFailure, ProxyLogin, protocol, send, take};

/// The longest answer read, its status line and headers together.
pub(super) const MAX_ANSWER: usize = 8 * 1024;
/// What every answer begins with; HTTP/1.1 requests are not answered in HTTP/2.
const PREFIX: &[u8] = b"HTTP/1.";
const LOGIN_NEEDED: u16 = 407;

pub(super) struct Request {
    message: Zeroizing<Vec<u8>>,
    with_login: bool,
}

impl Request {
    pub(super) fn new(
        host: &Host<'_>,
        port: u16,
        login: Option<&ProxyLogin>,
    ) -> Result<Self, ProxyFailure> {
        let authority = match host {
            // Puts an IPv6 address in brackets.
            Host::Address(address) => SocketAddr::new(*address, port).to_string(),
            Host::Name(name) => format!("{name}:{port}"),
        };
        let start = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
        let login = login.map(basic).transpose()?;
        let mut parts: Vec<&[u8]> = vec![start.as_bytes()];
        if let Some(login) = &login {
            parts.extend([
                b"Proxy-Authorization: Basic ".as_slice(),
                login.as_bytes(),
                b"\r\n",
            ]);
        }
        parts.push(b"\r\n");
        // Sized at once: a buffer that grows leaves its old copy behind.
        let size: usize = parts.iter().map(|part| part.len()).sum();
        let mut message = Zeroizing::new(Vec::with_capacity(size));
        for part in parts {
            message.extend_from_slice(part);
        }
        Ok(Self {
            message,
            with_login: login.is_some(),
        })
    }

    pub(super) async fn run<S>(&self, stream: &mut S) -> Result<(), ProxyFailure>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        send(stream, &self.message).await?;
        match answer(stream).await? {
            200..=299 => Ok(()),
            LOGIN_NEEDED if self.with_login => Err(ProxyFailure::LoginRefused),
            LOGIN_NEEDED => Err(ProxyFailure::LoginRequired),
            status => Err(ProxyFailure::Refused {
                reason: format!("HTTP status {status}"),
            }),
        }
    }
}

/// `user:password` in Base64. A colon in the user name would move the border between the two, and
/// RFC 7617 allows no control characters.
fn basic(login: &ProxyLogin) -> Result<Zeroizing<String>, ProxyFailure> {
    let user = login.user.as_str();
    let password = login.password.expose_secret();
    if user.contains(':') {
        return Err(protocol("the user name for an HTTP proxy holds a colon"));
    }
    if user.contains(char::is_control) || password.contains(char::is_control) {
        return Err(protocol(
            "the user name or the password for an HTTP proxy holds a control character",
        ));
    }
    let mut plain = Zeroizing::new(Vec::with_capacity(user.len() + 1 + password.len()));
    plain.extend_from_slice(user.as_bytes());
    plain.push(b':');
    plain.extend_from_slice(password.as_bytes());
    Ok(Zeroizing::new(STANDARD.encode(plain.as_slice())))
}

/// Reads the answer up to its empty line; its status.
async fn answer(stream: &mut (impl AsyncRead + Unpin)) -> Result<u16, ProxyFailure> {
    let no_http = || protocol("its answer is not HTTP");
    let mut head = Vec::new();
    while head.len() < MAX_ANSWER {
        let [byte] = take(stream).await?;
        head.push(byte);
        // Another protocol is told at once, not when the time is up.
        if head.len() <= PREFIX.len() && !PREFIX.starts_with(&head) {
            return Err(no_http());
        }
        if byte == b'\n' {
            let status = status(&head).ok_or_else(no_http)?;
            if head.ends_with(b"\n\r\n") || head.ends_with(b"\n\n") {
                return Ok(status);
            }
        }
    }
    Err(protocol("its answer is longer than 8 KiB"))
}

/// The number in the status line `head` begins with.
fn status(head: &[u8]) -> Option<u16> {
    let line = head.split(|byte| *byte == b'\n').next()?;
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let [minor, b' ', digits @ ..] = line.strip_prefix(PREFIX)? else {
        return None;
    };
    let (digits, text) = digits.split_at_checked(3)?;
    let well_formed = minor.is_ascii_digit()
        && digits.iter().all(u8::is_ascii_digit)
        && text.first().is_none_or(|byte| *byte == b' ');
    if !well_formed {
        return None;
    }
    std::str::from_utf8(digits).ok()?.parse().ok()
}
