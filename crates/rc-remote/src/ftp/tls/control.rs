//! The TLS handshake of a control connection, noting its key exchange group (RC-120-57).
//!
//! suppaftp keeps the TLS stream of the control connection to itself, so its own rustls connector
//! would leave no way to ask what was negotiated. This one does the same handshake and reads the
//! group before it hands the stream over.

use std::{
    fmt,
    sync::{Arc, OnceLock},
};

use async_trait::async_trait;
use rustls::pki_types::ServerName;
use suppaftp::{
    FtpError, FtpResult,
    tokio::{AsyncRustlsStream, AsyncTlsConnector},
};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

/// The connector of one control connection.
pub(crate) struct ControlConnector {
    connector: TlsConnector,
    key_exchange: Arc<OnceLock<String>>,
}

impl ControlConnector {
    pub(super) fn new(connector: TlsConnector, key_exchange: Arc<OnceLock<String>>) -> Self {
        Self {
            connector,
            key_exchange,
        }
    }
}

impl fmt::Debug for ControlConnector {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ControlConnector")
            .field("key_exchange", &self.key_exchange.get())
            .finish_non_exhaustive()
    }
}

#[async_trait]
impl AsyncTlsConnector for ControlConnector {
    type Stream = AsyncRustlsStream;

    async fn connect(&self, domain: &str, stream: TcpStream) -> FtpResult<Self::Stream> {
        let name = ServerName::try_from(domain.to_owned())
            .map_err(|error| FtpError::SecureError(error.to_string()))?;
        let stream = self
            .connector
            .connect(name, stream)
            .await
            .map_err(|error| FtpError::SecureError(error.to_string()))?;
        if let Some(group) = stream.get_ref().1.negotiated_key_exchange_group() {
            let group = format!("{:?}", group.name());
            tracing::debug!(host = domain, key_exchange = %group, "FTPS key exchange");
            // One control connection, one handshake: nothing is there yet.
            let _ = self.key_exchange.set(group);
        }
        Ok(AsyncRustlsStream::from(stream))
    }
}
