//! A stand-in for clamd on a socket of its own: it answers `zPING` and `zVERSION`, takes contents by
//! `zINSTREAM`, reports the test pattern, counts who turned to it, and can misbehave.

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use tempfile::TempDir;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, UnixListener},
    task::JoinHandle,
};

use super::{Address, Places, Times};
use crate::test_pattern;

/// What it does with a content.
#[derive(Clone, Copy)]
pub(super) enum Mood {
    /// `FOUND` for the test pattern, else `OK`.
    Honest,
    /// These bytes, whatever the content was.
    Says(&'static [u8]),
    /// Nothing, for ever.
    Silent,
    /// Refuses a content longer than this, as clamd does over its `StreamMaxLength`.
    Limit(usize),
    /// `OK` after the first part, and the connection closed.
    Hasty,
}

#[derive(Clone, Copy)]
pub(super) struct Script {
    pub(super) pong: &'static [u8],
    pub(super) version: &'static [u8],
    pub(super) mood: Mood,
}

impl Default for Script {
    fn default() -> Self {
        Self {
            pong: b"PONG\0",
            version: b"ClamAV 1.5.5/27780/Thu Oct  1 08:25:02 2026\0",
            mood: Mood::Honest,
        }
    }
}

#[derive(Default)]
struct Seen {
    connections: AtomicUsize,
    contents: Mutex<Vec<Vec<u8>>>,
}

pub(super) struct FakeClamd {
    _dir: TempDir,
    /// The folder of its socket and its configuration, without links on the way.
    pub(super) root: PathBuf,
    pub(super) address: Address,
    seen: Arc<Seen>,
    task: JoinHandle<()>,
}

impl Drop for FakeClamd {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl FakeClamd {
    /// Starts one on a socket.
    pub(super) fn start(script: Script) -> Self {
        let (dir, root) = folder();
        let path = root.join("clamd.sock");
        let listener = UnixListener::bind(&path).expect("binds");
        let seen = Arc::new(Seen::default());
        let shared = seen.clone();
        let task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                shared.connections.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(serve(stream, script, shared.clone()));
            }
        });
        Self {
            _dir: dir,
            root,
            address: Address::Unix(path),
            seen,
            task,
        }
    }

    /// Starts one on a port of this computer.
    pub(super) async fn start_tcp(script: Script) -> Self {
        let (dir, root) = folder();
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("binds");
        let address = Address::Tcp(listener.local_addr().expect("an address"));
        let seen = Arc::new(Seen::default());
        let shared = seen.clone();
        let task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                shared.connections.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(serve(stream, script, shared.clone()));
            }
        });
        Self {
            _dir: dir,
            root,
            address,
            seen,
            task,
        }
    }

    /// The places a client looks at: this one's socket, and with `config` a `clamd.conf` that names
    /// the socket and holds these lines.
    pub(super) fn places(&self, config: Option<&str>) -> Places {
        let path = self.root.join("clamd.conf");
        let sockets = match &self.address {
            Address::Unix(socket) => vec![socket.clone()],
            Address::Tcp(_) => Vec::new(),
        };
        if let Some(lines) = config {
            let place = match &self.address {
                Address::Unix(socket) => format!("LocalSocket {}", socket.display()),
                Address::Tcp(address) => format!("TCPSocket {}", address.port()),
            };
            std::fs::write(&path, format!("{place}\n{lines}\n")).expect("writes");
        }
        Places {
            configs: vec![path],
            sockets,
            base: Some(self.root.clone()),
            times: Times {
                connect: Duration::from_secs(10),
                write: Duration::from_secs(10),
                reply: Duration::from_secs(10),
            },
        }
    }

    pub(super) fn connections(&self) -> usize {
        self.seen.connections.load(Ordering::SeqCst)
    }

    /// Every content it was sent, as far as it read it.
    pub(super) fn contents(&self) -> Vec<Vec<u8>> {
        self.seen.contents.lock().expect("no test panicked").clone()
    }
}

/// A folder of this test's own, and its path without links.
fn folder() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().canonicalize().expect("a path");
    (dir, root)
}

/// One connection; an error is the client going away.
async fn serve<S: AsyncRead + AsyncWrite + Unpin + Send>(
    mut stream: S,
    script: Script,
    seen: Arc<Seen>,
) -> std::io::Result<()> {
    let mut command = Vec::new();
    loop {
        match stream.read_u8().await? {
            0 => break,
            byte => command.push(byte),
        }
    }
    match command.as_slice() {
        b"zPING" => stream.write_all(script.pong).await,
        b"zVERSION" => stream.write_all(script.version).await,
        b"zINSTREAM" => take(stream, script.mood, &seen).await,
        _ => stream.write_all(b"UNKNOWN COMMAND\0").await,
    }
}

async fn take<S: AsyncRead + AsyncWrite + Unpin + Send>(
    mut stream: S,
    mood: Mood,
    seen: &Seen,
) -> std::io::Result<()> {
    let mut content = Vec::new();
    let number = {
        let mut contents = seen.contents.lock().expect("no test panicked");
        contents.push(Vec::new());
        contents.len() - 1
    };
    loop {
        let length = stream.read_u32().await? as usize;
        if length == 0 {
            break;
        }
        let start = content.len();
        content.resize(start + length, 0);
        stream.read_exact(&mut content[start..]).await?;
        match mood {
            Mood::Hasty => return stream.write_all(b"stream: OK\0").await,
            Mood::Limit(limit) if content.len() > limit => {
                stream
                    .write_all(b"INSTREAM size limit exceeded. ERROR\0")
                    .await?;
                // Closing on unread data could overtake the answer.
                let mut rest = [0_u8; 4096];
                while stream.read(&mut rest).await? > 0 {}
                return Ok(());
            }
            _ => {}
        }
    }
    seen.contents.lock().expect("no test panicked")[number].clone_from(&content);
    match mood {
        Mood::Says(bytes) => stream.write_all(bytes).await,
        Mood::Silent => std::future::pending().await,
        Mood::Honest | Mood::Limit(_) | Mood::Hasty => {
            let pattern = test_pattern();
            let found = content
                .windows(pattern.len())
                .any(|window| window == pattern);
            let said: &[u8] = if found {
                b"stream: Win.Test.EICAR_HDB-1 FOUND\0"
            } else {
                b"stream: OK\0"
            };
            stream.write_all(said).await
        }
    }
}
