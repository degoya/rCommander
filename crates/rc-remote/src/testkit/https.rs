//! An in-process HTTPS server that allows one key exchange group and says which was negotiated
//! (RC-120-57): what proves the group for a client that cannot tell it, as `reqwest` cannot.

use std::sync::{Arc, Mutex, PoisonError};

use rustls::crypto::{SupportedKxGroup, aws_lc_rs::kx_group};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
};
use tokio_rustls::TlsAcceptor;

use crate::ftp::test_server::tls_acceptor;

/// The body every request is answered with.
pub const HTTPS_BODY: &str = "hello";

/// A key exchange group a test server is held to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TlsGroup {
    /// The post-quantum hybrid; TLS 1.3 only.
    X25519MlKem768,
    /// The classical one, all a server without post-quantum support has.
    X25519,
}

impl TlsGroup {
    /// Its TLS name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::X25519MlKem768 => "X25519MLKEM768",
            Self::X25519 => "X25519",
        }
    }

    pub(crate) fn kx_group(self) -> &'static dyn SupportedKxGroup {
        match self {
            Self::X25519MlKem768 => kx_group::X25519MLKEM768,
            Self::X25519 => kx_group::X25519,
        }
    }
}

/// A running server on 127.0.0.1; stopped when dropped.
pub struct HttpsServer {
    pub port: u16,
    /// Its self-signed certificate, DER: what a test trusts.
    pub certificate: Vec<u8>,
    groups: Arc<Mutex<Vec<String>>>,
    task: JoinHandle<()>,
}

impl HttpsServer {
    /// Starts a server on a free port that allows only `group`.
    ///
    /// # Panics
    ///
    /// No port can be bound.
    pub async fn start(group: TlsGroup) -> Self {
        let (certificate, acceptor) = tls_acceptor(Some(group));
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
        let port = listener.local_addr().expect("address").port();
        let groups: Arc<Mutex<Vec<String>>> = Arc::default();
        let seen = Arc::clone(&groups);
        let task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(answer(acceptor.clone(), stream, Arc::clone(&seen)));
            }
        });
        Self {
            port,
            certificate,
            groups,
            task,
        }
    }

    /// The group of every handshake so far, by its TLS name.
    #[must_use]
    pub fn groups(&self) -> Vec<String> {
        self.groups
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Drop for HttpsServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// One connection: the handshake, its group noted, one request answered. A client that breaks
/// off ends it; the test sees that on its own side.
async fn answer(acceptor: TlsAcceptor, stream: TcpStream, groups: Arc<Mutex<Vec<String>>>) {
    let Ok(mut stream) = acceptor.accept(stream).await else {
        return;
    };
    if let Some(group) = stream.get_ref().1.negotiated_key_exchange_group() {
        groups
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(format!("{:?}", group.name()));
    }
    let mut request = Vec::new();
    let mut buffer = [0_u8; 1024];
    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
        match stream.read(&mut buffer).await {
            Ok(read) if read > 0 => request.extend_from_slice(&buffer[..read]),
            _ => return,
        }
    }
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{HTTPS_BODY}",
        HTTPS_BODY.len()
    );
    if stream.write_all(reply.as_bytes()).await.is_ok() {
        let _ = stream.shutdown().await;
    }
}
