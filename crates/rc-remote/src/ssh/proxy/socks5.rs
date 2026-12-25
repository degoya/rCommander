//! SOCKS5's client side (RFC 1928): the greeting, the login by user name and password (RFC 1929)
//! where the proxy picks it, and `CONNECT`. Every answer is read by its exact length.

use std::net::IpAddr;

use secrecy::{ExposeSecret as _, zeroize::Zeroizing};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite};

use super::{Host, ProxyFailure, ProxyLogin, broken, protocol, send, take};

const VERSION: u8 = 5;
/// The version of the login's own messages.
const LOGIN_VERSION: u8 = 1;

const NO_LOGIN: u8 = 0;
const USER_PASSWORD: u8 = 2;
const NONE_ACCEPTABLE: u8 = 0xff;

const CONNECT: u8 = 1;

const IPV4: u8 = 1;
const NAME: u8 = 3;
const IPV6: u8 = 4;

pub(super) struct Request {
    login: Option<Zeroizing<Vec<u8>>>,
    connect: Vec<u8>,
}

impl Request {
    pub(super) fn new(
        host: &Host<'_>,
        port: u16,
        login: Option<&ProxyLogin>,
    ) -> Result<Self, ProxyFailure> {
        let mut connect = vec![VERSION, CONNECT, 0];
        match host {
            Host::Address(IpAddr::V4(address)) => {
                connect.push(IPV4);
                connect.extend_from_slice(&address.octets());
            }
            Host::Address(IpAddr::V6(address)) => {
                connect.push(IPV6);
                connect.extend_from_slice(&address.octets());
            }
            Host::Name(name) => {
                let length = u8::try_from(name.len())
                    .map_err(|_| protocol("the server's name is longer than 255 bytes"))?;
                connect.extend_from_slice(&[NAME, length]);
                connect.extend_from_slice(name.as_bytes());
            }
        }
        connect.extend_from_slice(&port.to_be_bytes());
        Ok(Self {
            login: login.map(login_message).transpose()?,
            connect,
        })
    }

    pub(super) async fn run<S>(&self, stream: &mut S) -> Result<(), ProxyFailure>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let greeting: &[u8] = if self.login.is_some() {
            &[VERSION, 2, NO_LOGIN, USER_PASSWORD]
        } else {
            &[VERSION, 1, NO_LOGIN]
        };
        send(stream, greeting).await?;
        let [version, method] = take(stream).await?;
        check(version)?;
        match (method, &self.login) {
            (NO_LOGIN, _) => {}
            (USER_PASSWORD, Some(login)) => {
                send(stream, login).await?;
                let [version, status] = take(stream).await?;
                if version != LOGIN_VERSION {
                    return Err(protocol("its answer to the login is not SOCKS5"));
                }
                if status != 0 {
                    return Err(ProxyFailure::LoginRefused);
                }
            }
            (NONE_ACCEPTABLE, None) => return Err(ProxyFailure::LoginRequired),
            (NONE_ACCEPTABLE, Some(_)) => {
                return Err(ProxyFailure::Refused {
                    reason: "it takes no login by user name and password".to_owned(),
                });
            }
            _ => return Err(protocol("it chose a login that was not offered")),
        }
        send(stream, &self.connect).await?;
        let [version, reply, _reserved, kind] = take(stream).await?;
        check(version)?;
        if reply != 0 {
            return Err(ProxyFailure::Refused {
                reason: refusal(reply),
            });
        }
        // The address the proxy connected from: read to its end, not used.
        let address = match kind {
            IPV4 => 4,
            IPV6 => 16,
            NAME => {
                let [length] = take(stream).await?;
                usize::from(length)
            }
            _ => return Err(protocol("its answer holds an unknown kind of address")),
        };
        let mut rest = vec![0; address + 2];
        stream
            .read_exact(&mut rest)
            .await
            .map_err(|error| broken(&error))?;
        Ok(())
    }
}

/// RFC 1929's request: both lengths take one byte and neither may be zero.
fn login_message(login: &ProxyLogin) -> Result<Zeroizing<Vec<u8>>, ProxyFailure> {
    let user = login.user.as_bytes();
    let password = login.password.expose_secret().as_bytes();
    let length = |bytes: &[u8]| {
        u8::try_from(bytes.len())
            .ok()
            .filter(|length| *length > 0)
            .ok_or_else(|| {
                protocol("SOCKS5 takes a user name and a password of 1 to 255 bytes each")
            })
    };
    // Sized at once: a buffer that grows leaves its old copy behind.
    let mut message = Zeroizing::new(Vec::with_capacity(3 + user.len() + password.len()));
    message.extend_from_slice(&[LOGIN_VERSION, length(user)?]);
    message.extend_from_slice(user);
    message.push(length(password)?);
    message.extend_from_slice(password);
    Ok(message)
}

fn check(version: u8) -> Result<(), ProxyFailure> {
    if version == VERSION {
        Ok(())
    } else {
        Err(protocol("its answer is not SOCKS5"))
    }
}

/// The reply codes of RFC 1928, section 6.
fn refusal(reply: u8) -> String {
    match reply {
        1 => "general failure",
        2 => "its rules do not allow it",
        3 => "it cannot reach the server's network",
        4 => "it cannot reach the server",
        5 => "the server refused the connection",
        6 => "the way to the server is too long",
        7 => "it does not know the command",
        8 => "it does not know this kind of address",
        other => return format!("SOCKS5 answer {other}"),
    }
    .to_owned()
}
