//! The MCP case of RC-120-28 (`scripts/perf.sh --cases`): `list_dir` over a folder of
//! [`ENTRIES`] entries, one default page, called through the whole server - the gate, the tool,
//! the audit log and the mask over the answer - over an in-process pipe, as an agent calls it.
//!
//! `cargo run --release -p rc-mcp --example list_dir_perf -- <calls>` prints `mcp_list_dir_ms`
//! (one call, the mean of `<calls>`), `mcp_list_dir_bytes` (the answer's text) and
//! `mcp_list_dir_calls`.

use std::{error::Error, time::Instant};

use rc_db::Db;
use rc_engine::{Engine, VfsPath};
use rc_mcp::{McpContext, RcMcpServer};
use rmcp::{ServiceExt as _, model::CallToolRequestParams};
use serde_json::{Map, Value};

/// The entries of the folder listed: one page of `list_dir`.
const ENTRIES: usize = 1000;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let calls: u32 = std::env::args()
        .nth(1)
        .ok_or("usage: list_dir_perf <calls>")?
        .parse()?;
    let root = tempfile::tempdir()?;
    let folder = root.path().join("folder");
    std::fs::create_dir(&folder)?;
    for index in 0..ENTRIES {
        std::fs::write(folder.join(format!("f{index:04}.dat")), b"x")?;
    }
    let db = Db::open(root.path().join("perf.db")).await?;
    let engine = Engine::headless(VfsPath::local(root.path())).await?;
    let server = RcMcpServer::new(McpContext::new(engine, db));
    let (server_side, client_side) = tokio::io::duplex(1 << 20);
    tokio::spawn(async move {
        if let Ok(running) = server.serve(server_side).await {
            let _ = running.waiting().await;
        }
    });
    let client = ().serve(client_side).await?;
    let mut arguments = Map::new();
    arguments.insert(
        "path".to_owned(),
        Value::String(folder.display().to_string()),
    );
    let mut bytes = 0;
    let started = Instant::now();
    for _ in 0..calls {
        let call = CallToolRequestParams::new("list_dir").with_arguments(arguments.clone());
        let answer = client.call_tool(call).await?;
        if answer.is_error == Some(true) {
            return Err("list_dir answered with an error".into());
        }
        bytes = answer
            .content
            .first()
            .and_then(|content| content.as_text())
            .map_or(0, |text| text.text.len());
    }
    let took = started.elapsed().as_secs_f64() * 1000.0 / f64::from(calls.max(1));
    println!("mcp_list_dir_ms\t{took:.2}");
    println!("mcp_list_dir_bytes\t{bytes}");
    println!("mcp_list_dir_calls\t{calls}");
    client.cancel().await?;
    Ok(())
}
