//! An in-process proxy on 127.0.0.1 (RC-130-76): SOCKS5 or HTTP CONNECT, with a login or
//! without. It notes every target and login it is told, knows names no resolver has
//! ([`ProxyOptions::names`]), and can refuse, stall or answer nonsense ([`ProxyConduct`]).
//!
//! It connects to 127.0.0.1 only: the tests never reach past this machine.

use std::{
    io,
    net::{Ipv4Addr, Ipv6Addr},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use secrecy::SecretString;
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _, copy_bidirectional},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
};

use crate::ssh::{Proxy, ProxyKind, ProxyLogin};

/// The text of a refusal, which no error of the client may repeat.
pub const PROXY_CHATTER: &str = "chatter of the proxy";

/// How the proxy behaves.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ProxyConduct {
    #[default]
    Serve,
    /// Takes the login and refuses every target.
    Refuse,
    /// Reads the first message and never answers.
    Stall,
    /// Answers the first message with these bytes and closes.
    Answer(Vec<u8>),
}

/// What the proxy asks for and knows.
#[derive(Clone, Default)]
pub struct ProxyOptions {
    /// The user name and password it wants; none when `None`.
    pub login: Option<(String, String)>,
    /// Names only this proxy knows, each with the port of 127.0.0.1 it stands for.
    pub names: Vec<(String, u16)>,
    pub conduct: ProxyConduct,
    /// Waits for the server's first bytes and sends them in one write with its own answer.
    pub banner_with_answer: bool,
}

/// A running proxy; it takes no new connection once dropped.
pub struct TestProxy {
    pub port: u16,
    kind: ProxyKind,
    seen: Arc<Seen>,
    task: JoinHandle<()>,
}

#[derive(Default)]
struct Seen {
    accepts: AtomicUsize,
    targets: Mutex<Vec<(String, u16)>>,
    logins: Mutex<Vec<(String, String)>>,
}

impl TestProxy {
    /// Starts a proxy of `kind` on a free port of 127.0.0.1.
    ///
    /// # Panics
    ///
    /// No port can be bound.
    pub async fn start(kind: ProxyKind, options: ProxyOptions) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
        let port = listener.local_addr().expect("address").port();
        let seen: Arc<Seen> = Arc::default();
        let options = Arc::new(options);
        let task = {
            let seen = Arc::clone(&seen);
            tokio::spawn(async move {
                while let Ok((client, _)) = listener.accept().await {
                    seen.accepts.fetch_add(1, Ordering::SeqCst);
                    let link = Link {
                        kind,
                        options: Arc::clone(&options),
                        seen: Arc::clone(&seen),
                        client,
                    };
                    // A client that breaks off ends it; the test sees that on its own side.
                    tokio::spawn(link.serve());
                }
            })
        };
        Self {
            port,
            kind,
            seen,
            task,
        }
    }

    /// The way to it, with `login` as user name and password.
    #[must_use]
    pub fn route(&self, login: Option<(&str, &str)>) -> Proxy {
        Proxy {
            kind: self.kind,
            host: "127.0.0.1".to_owned(),
            port: self.port,
            login: login.map(|(user, password)| ProxyLogin {
                user: user.to_owned(),
                password: SecretString::from(password),
            }),
        }
    }

    /// The TCP connections accepted so far.
    #[must_use]
    pub fn accepts(&self) -> usize {
        self.seen.accepts.load(Ordering::SeqCst)
    }

    /// Every target asked for, the host as it was sent: a name stays a name.
    #[must_use]
    pub fn targets(&self) -> Vec<(String, u16)> {
        lock(&self.seen.targets).clone()
    }

    /// Every user name and password received, right or wrong.
    #[must_use]
    pub fn logins(&self) -> Vec<(String, String)> {
        lock(&self.seen.logins).clone()
    }
}

impl Drop for TestProxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One client's connection.
struct Link {
    kind: ProxyKind,
    options: Arc<ProxyOptions>,
    seen: Arc<Seen>,
    client: TcpStream,
}

impl Link {
    async fn serve(mut self) -> io::Result<()> {
        let opened = match self.kind {
            ProxyKind::Socks5 => self.socks5().await?,
            ProxyKind::HttpConnect => self.http().await?,
        };
        let Some((mut server, mut answer)) = opened else {
            return self.client.shutdown().await;
        };
        if self.options.banner_with_answer {
            let mut first = [0; 512];
            let read = server.read(&mut first).await?;
            answer.extend_from_slice(&first[..read]);
        }
        self.client.write_all(&answer).await?;
        copy_bidirectional(&mut self.client, &mut server).await?;
        Ok(())
    }

    /// What replaces the protocol after the first message; whether it did.
    async fn misbehaves(&mut self) -> io::Result<bool> {
        match &self.options.conduct {
            ProxyConduct::Serve | ProxyConduct::Refuse => Ok(false),
            ProxyConduct::Stall => std::future::pending().await,
            ProxyConduct::Answer(bytes) => {
                self.client.write_all(bytes).await?;
                Ok(true)
            }
        }
    }

    /// Whether this is the login it wants; noted.
    fn takes(&self, user: String, password: String) -> bool {
        let given = (user, password);
        let right = self.options.login.as_ref() == Some(&given);
        lock(&self.seen.logins).push(given);
        right
    }

    /// The connection to `host`, a name it knows or this machine; the target is noted.
    async fn reach(&self, host: &str, port: u16) -> Option<TcpStream> {
        lock(&self.seen.targets).push((host.to_owned(), port));
        if self.options.conduct == ProxyConduct::Refuse {
            return None;
        }
        let known = self.options.names.iter().find(|(name, _)| name == host);
        let port = match known {
            Some((_, port)) => *port,
            None if matches!(host, "127.0.0.1" | "::1") => port,
            None => return None,
        };
        TcpStream::connect(("127.0.0.1", port)).await.ok()
    }

    /// The server's connection and the answer that says so; `None` after a refusal was sent.
    async fn socks5(&mut self) -> io::Result<Option<(TcpStream, Vec<u8>)>> {
        let [_version, count] = self.next().await?;
        let mut offered = vec![0; usize::from(count)];
        self.client.read_exact(&mut offered).await?;
        if self.misbehaves().await? {
            return Ok(None);
        }
        let wanted = if self.options.login.is_some() { 2 } else { 0 };
        if !offered.contains(&wanted) {
            self.client.write_all(&[5, 0xff]).await?;
            return Ok(None);
        }
        self.client.write_all(&[5, wanted]).await?;
        if wanted == 2 {
            let [_version] = self.next().await?;
            let user = self.counted().await?;
            let password = self.counted().await?;
            let right = self.takes(user, password);
            self.client.write_all(&[1, u8::from(!right)]).await?;
            if !right {
                return Ok(None);
            }
        }
        let [_version, _connect, _reserved, kind] = self.next().await?;
        let host = match kind {
            1 => Ipv4Addr::from(self.next::<4>().await?).to_string(),
            4 => Ipv6Addr::from(self.next::<16>().await?).to_string(),
            _ => self.counted().await?,
        };
        let port = u16::from_be_bytes(self.next().await?);
        let Some(server) = self.reach(&host, port).await else {
            self.client
                .write_all(&[5, 2, 0, 1, 0, 0, 0, 0, 0, 0])
                .await?;
            return Ok(None);
        };
        // The bound address as a name, the one form whose length the client has to read.
        let mut answer = vec![5, 0, 0, 3, 4];
        answer.extend_from_slice(b"gate\x04\x38");
        Ok(Some((server, answer)))
    }

    /// As [`Link::socks5`].
    async fn http(&mut self) -> io::Result<Option<(TcpStream, Vec<u8>)>> {
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.push(self.client.read_u8().await?);
        }
        if self.misbehaves().await? {
            return Ok(None);
        }
        let head = String::from_utf8_lossy(&head).into_owned();
        if self.options.login.is_some() {
            let sent = head
                .lines()
                .find_map(|line| line.strip_prefix("Proxy-Authorization: Basic "))
                .and_then(|code| STANDARD.decode(code).ok())
                .and_then(|plain| String::from_utf8(plain).ok());
            let right = sent
                .as_deref()
                .and_then(|plain| plain.split_once(':'))
                .is_some_and(|(user, password)| self.takes(user.to_owned(), password.to_owned()));
            if !right {
                self.refuse("407 Proxy Authentication Required").await?;
                return Ok(None);
            }
        }
        let target = head
            .strip_prefix("CONNECT ")
            .and_then(|rest| rest.split_once(' '))
            .and_then(|(authority, _)| authority.rsplit_once(':'))
            .and_then(|(host, port)| Some((host, port.parse::<u16>().ok()?)));
        let Some((host, port)) = target else {
            self.refuse("400 Bad Request").await?;
            return Ok(None);
        };
        let host = host.trim_start_matches('[').trim_end_matches(']');
        let Some(server) = self.reach(host, port).await else {
            self.refuse("403 Forbidden").await?;
            return Ok(None);
        };
        let answer = b"HTTP/1.1 200 Connection established\r\nVia: test\r\n\r\n".to_vec();
        Ok(Some((server, answer)))
    }

    async fn refuse(&mut self, status: &str) -> io::Result<()> {
        let answer = format!(
            "HTTP/1.1 {status}\r\nX-Why: {PROXY_CHATTER}\r\nContent-Length: {}\r\n\r\n{PROXY_CHATTER}",
            PROXY_CHATTER.len()
        );
        self.client.write_all(answer.as_bytes()).await
    }

    async fn next<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut bytes = [0; N];
        self.client.read_exact(&mut bytes).await?;
        Ok(bytes)
    }

    /// A text with its length in the byte before it.
    async fn counted(&mut self) -> io::Result<String> {
        let [length] = self.next().await?;
        let mut text = vec![0; usize::from(length)];
        self.client.read_exact(&mut text).await?;
        Ok(String::from_utf8_lossy(&text).into_owned())
    }
}
