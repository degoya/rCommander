//! The MCP server inside the running app: Streamable HTTP on 127.0.0.1 over the window's own
//! engine, so an agent drives the panels on screen. `rcommander mcp` (stdio) finds it through the
//! instance file and forwards to it.
//!
//! On unless the setting `mcp.http.enabled` is `false`; the port is `mcp.http.port`, any free one
//! when it is 0 or unset (`rc_mcp::config`); the token new at each app start where
//! `mcp.token.rotate_on_start` is on ([`launch`]). The settings dialog (RC-010-09) edits both and the
//! token, and [`restart`]s the server with them at once. A server that cannot start leaves the
//! app running and says why in the status bar.

use std::{
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use rc_db::Db;
use rc_engine::Engine;
use rc_mcp::{HttpHandle, McpContext, McpHttpConfig, McpToken, config, serve_http};

use crate::{i18n::error_text, recover::LockOrRecover as _};

/// A token that could not be read, made or renewed: logged, and said by its code.
fn token_failed(error: &rc_db::DbError) -> McpStatus {
    tracing::warn!(%error, "the MCP token could not be read or written");
    McpStatus::Failed(error_text("mcp_token_unavailable"))
}

/// A server that did not start: logged, and said by its code - a port in use apart.
fn serve_failed(error: &anyhow::Error) -> McpStatus {
    tracing::warn!("the MCP server did not start: {error:#}");
    let in_use = error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|io| io.kind() == std::io::ErrorKind::AddrInUse);
    let code = if in_use {
        "mcp_port_in_use"
    } else {
        "mcp_start_failed"
    };
    McpStatus::Failed(error_text(code))
}

/// What the status bar says about the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpStatus {
    /// Switched off in the settings.
    Off,
    /// Serving on this address.
    Serving(SocketAddr),
    /// It could not start, for this reason (never with the token in it).
    Failed(String),
}

/// The running server, shared by the window (which restarts it) and the start (which stops it
/// after the window closed).
pub type McpServer = Arc<Mutex<Option<HttpHandle>>>;

/// Starts the server as the settings in `db` say, writing `instance_file` when given. The handle
/// stops it (and removes the instance file) when shut down or dropped.
pub async fn start(
    engine: Engine,
    db: Db,
    instance_file: Option<PathBuf>,
) -> (Option<HttpHandle>, McpStatus) {
    if !config::enabled(&db).await {
        return (None, McpStatus::Off);
    }
    let port = config::port(&db).await;
    let token = match McpToken::load_or_create(&db).await {
        Ok(token) => token,
        Err(error) => return (None, token_failed(&error)),
    };
    let config = McpHttpConfig {
        port,
        token,
        instance_file,
    };
    match serve_http(McpContext::new(engine, db), config).await {
        Ok(handle) => {
            let addr = handle.addr();
            (Some(handle), McpStatus::Serving(addr))
        }
        Err(error) => (None, serve_failed(&error)),
    }
}

/// [`start`] as the app starts: with a new token first where `mcp.token.rotate_on_start` asks for
/// one (RC-080-66). A restart from the settings dialog keeps the token. The engine gets the
/// guards of MCP jobs first, whether or not the server runs: a job an earlier run kept may need
/// them (RC-130-21).
pub async fn launch(
    engine: Engine,
    db: Db,
    instance_file: Option<PathBuf>,
) -> (Option<HttpHandle>, McpStatus) {
    rc_mcp::attach_guards(&engine, &db);
    if config::enabled(&db).await
        && let Err(error) = McpToken::at_start(&db).await
    {
        return (None, token_failed(&error));
    }
    start(engine, db, instance_file).await
}

/// Stops the server in `server`, if one runs, and starts it again as the settings now say: off,
/// on another port, or with a new token - the old token stops working.
pub async fn restart(
    server: McpServer,
    engine: Engine,
    db: Db,
    instance_file: Option<PathBuf>,
) -> McpStatus {
    let running = server.lock_or_recover("mcp.server").take();
    if let Some(running) = running {
        // A server that failed while it ran is replaced all the same.
        let _ = running.shutdown().await;
    }
    let (handle, status) = start(engine, db, instance_file).await;
    *server.lock_or_recover("mcp.server") = handle;
    status
}

#[cfg(test)]
#[path = "mcp_tests.rs"]
mod tests;
