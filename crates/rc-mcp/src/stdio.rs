//! The stdio transport: `rcommander mcp`.
//!
//! When a running rCommander answers (its instance file and [`instance::probe`]), stdio is
//! forwarded to it, so the agent drives the panels the person sees. Otherwise an engine starts
//! headless in the current directory and serves stdio itself - unless the server is switched off
//! in the settings, which ends it with an error that says so. From WSL this is how Claude Code
//! reaches the Windows app: stdio crosses the interop, where WSL2's NAT would hide Windows'
//! localhost.

use std::{
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    time::Duration,
};

use rc_db::Db;
use rc_engine::{Engine, VfsPath};
use rc_update::install::{DatabaseLock, SHARE_WAIT_SECS};
use rc_vault::Vault;
use rmcp::{
    RoleServer, ServiceExt as _,
    model::{JsonRpcMessage, RequestId, ServerJsonRpcMessage},
    transport::{
        StreamableHttpClientTransport, Transport, async_rw::AsyncRwTransport,
        streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::mpsc,
    time::{self, MissedTickBehavior},
};

use crate::recover::LogPanic as _;
use crate::{
    McpContext, RcMcpServer,
    instance::{self, Instance},
};

/// `rcommander mcp`: forward to the running app, or serve headless.
///
/// # Errors
///
/// The database cannot be opened, the start directory cannot be listed, or the transport fails.
pub async fn run_stdio() -> anyhow::Result<()> {
    let (read, write) = rmcp::transport::stdio();
    if let Ok(path) = instance::default_path()
        && let Some(running) = instance::read(&path)
        && instance::probe(&running).await
    {
        return proxy_io(&running, read, write).await;
    }
    // A named binding, so the lock lives until the function returns.
    let (db, _database) =
        open_shared(&Db::default_path()?, Duration::from_secs(SHARE_WAIT_SECS)).await?;
    // Warn and error lines into the error log, the console on stderr (stdout is MCP's).
    rc_db::install_diagnostics(&db);
    if !crate::config::enabled(&db).await {
        anyhow::bail!(crate::config::DISABLED_MESSAGE);
    }
    let start = std::env::current_dir().unwrap_or_else(|_| fallback_start());
    let engine = Engine::headless(VfsPath::local(start)).await?;
    engine.attach_db(db.clone());
    // Headless, the vault can only be read and locked: nobody is there to type its password.
    engine.attach_vault(Vault::open(db.clone()).await?);
    let served = serve_io(McpContext::new(engine.clone(), db), read, write).await;
    // A lock ends the other windows' opening through the system, also as the last thing done here.
    engine.vault_locks_counted().await;
    served
}

/// Opens the database at `path` under this server's share of its lock, held while it runs: an
/// update's roll-back (RC-080-69) and a restore (RC-130-24) then leave the database alone. The
/// share comes first, waited for up to `wait` while a window's start puts a restored database in
/// place, so the server never writes into a file that is being replaced.
///
/// # Errors
///
/// The restore is not done after `wait`, or the database cannot be opened.
async fn open_shared(path: &Path, wait: Duration) -> anyhow::Result<(Db, Option<DatabaseLock>)> {
    let data = path.parent();
    let mut share = None;
    // A data folder that is not there yet is `Db::open`'s to make, for its user alone.
    if let Some(data) = data.filter(|data| data.is_dir()) {
        match DatabaseLock::share_within(data, wait) {
            Ok(Some(lock)) => share = Some(lock),
            Ok(None) => anyhow::bail!(RESTORING_MESSAGE),
            Err(error) => tracing::warn!(%error, "the database lock is not held"),
        }
    }
    if rc_db::restore_interrupted(path) {
        anyhow::bail!(RESTORING_MESSAGE);
    }
    let db = Db::open(path).await?;
    if share.is_none() {
        share = data.and_then(|data| DatabaseLock::share(data).ok().flatten());
    }
    Ok((db, share))
}

/// Why the server ends instead of opening the database during a restore.
const RESTORING_MESSAGE: &str = "the database is being restored from a backup and the restore is \
     not finished; start rCommander once, then start this server again";

/// Where a headless engine starts when the current directory is unknown.
fn fallback_start() -> PathBuf {
    if cfg!(windows) {
        PathBuf::from("C:\\")
    } else {
        PathBuf::from("/")
    }
}

/// Serves one session over a byte stream pair until the client closes it.
///
/// # Errors
///
/// The session cannot start or ends with a transport error.
pub async fn serve_io<R, W>(context: McpContext, read: R, write: W) -> anyhow::Result<()>
where
    R: AsyncRead + Send + Unpin + 'static,
    W: AsyncWrite + Send + Unpin + 'static,
{
    let service = RcMcpServer::new(context).serve((read, write)).await?;
    service.waiting().await?;
    Ok(())
}

/// How often the proxy asks whether the running instance is still there; the first miss ends it.
const ALIVE_EVERY: Duration = Duration::from_secs(3);

/// One upstream send, in the order the client sent it, with the id to answer a failure to.
type QueuedSend = (
    Option<RequestId>,
    Pin<Box<dyn Future<Output = Result<(), String>> + Send>>,
);

/// Forwards a byte stream pair to a running instance's HTTP endpoint until either side ends.
///
/// rmcp's HTTP client does not notice an instance that went away, so the proxy probes it every
/// [`ALIVE_EVERY`]: an `rcommander mcp` left running would reach nothing - a new instance has a
/// new port (and, with `mcp.token.rotate_on_start`, a new token) - and would hold the program's
/// file, which then cannot be replaced (owner 2026-10-25).
///
/// The first failure ends the proxy with an error (RC-080-66): a probe the instance misses, a
/// send it does not take, its connection closing. Sending on would hand the bearer token to
/// whatever took the port over after a crash. A request that failed is answered with an error
/// first rather than left hanging.
///
/// Messages pass as JSON-RPC, unchanged; rmcp's HTTP client keeps the MCP session. Sends go
/// upstream one at a time in the client's order on their own task, so answers keep flowing
/// back while a request is still being posted.
///
/// # Errors
///
/// Writing to the client fails, or the running instance fails as above.
pub async fn proxy_io<R, W>(running: &Instance, read: R, write: W) -> anyhow::Result<()>
where
    R: AsyncRead + Send + Unpin + 'static,
    W: AsyncWrite + Send + Unpin + 'static,
{
    let mut client = AsyncRwTransport::<RoleServer, R, W>::new_server(read, write);
    let mut upstream = StreamableHttpClientTransport::from_config(
        StreamableHttpClientTransportConfig::with_uri(running.mcp_url())
            .auth_header(running.token.clone()),
    );
    let (queue, mut queued) = mpsc::unbounded_channel::<QueuedSend>();
    let (failures, mut failed) = mpsc::unbounded_channel::<(Option<RequestId>, String)>();
    let sender = tokio::spawn(async move {
        while let Some((id, send)) = queued.recv().await {
            if let Err(error) = send.await {
                // Nothing after a failed send goes out: the proxy ends on it.
                let _ = failures.send((id, error));
                break;
            }
        }
    });
    let mut alive = time::interval_at(time::Instant::now() + ALIVE_EVERY, ALIVE_EVERY);
    alive.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let result = loop {
        tokio::select! {
            message = client.receive() => {
                let Some(message) = message else { break Ok(()) };
                let id = match &message {
                    JsonRpcMessage::Request(request) => Some(request.id.clone()),
                    _ => None,
                };
                let send = upstream.send(message);
                let send: Pin<Box<dyn Future<Output = Result<(), String>> + Send>> =
                    Box::pin(async move { send.await.map_err(|error| error.to_string()) });
                if queue.send((id, send)).is_err() {
                    break Err(anyhow::anyhow!(
                        "the running rCommander did not take a message; this bridge ends"
                    ));
                }
            }
            message = upstream.receive() => {
                let Some(message) = message else {
                    break Err(anyhow::anyhow!(
                        "the connection to the running rCommander closed; this bridge ends"
                    ));
                };
                if let Err(error) = client.send(message).await {
                    break Err(anyhow::Error::from(error));
                }
            }
            _ = alive.tick() => {
                if !instance::probe(running).await {
                    break Err(anyhow::anyhow!(
                        "the running rCommander does not answer; this bridge ends"
                    ));
                }
            }
            Some((id, error)) = failed.recv() => {
                if let Some(id) = id {
                    let answer = ServerJsonRpcMessage::error(
                        rmcp::ErrorData::internal_error(
                            format!("the running rCommander did not take the request: {error}"),
                            None,
                        ),
                        Some(id),
                    );
                    // The bridge ends either way; the answer only spares the client a wait.
                    let _ = client.send(answer).await;
                }
                break Err(anyhow::anyhow!(
                    "the running rCommander did not take a message ({error}); this bridge ends"
                ));
            }
        }
    };
    drop(queue);
    let _ = sender.await.log_panic("mcp.stdio_sender");
    let _ = upstream.close().await;
    let _ = client.close().await;
    result
}

#[cfg(test)]
#[path = "stdio_tests.rs"]
mod tests;
