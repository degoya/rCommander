//! The server's integration tests, one binary for all of them so a run links rc-engine once
//! (RC-120-36, as rc-ops did in RC-080-49): each module was a test binary of its own. A test's
//! name is its module and its function, e.g. `cargo nextest run -p rc-mcp --test mcp tool_gate::`.
//!
//! `secret_canaries` and `secret_canary` install the process-wide log subscriber, one each: they
//! need the process of its own that nextest gives every test (`scripts/check.sh`, CI), and fail
//! under `cargo test`, which runs a binary's tests as threads of one process. No test here sets
//! an environment variable or the current directory.

// What the tests share, the set-up and an in-process client; its two server types come from
// `super`, this root.
#[path = "../../src/test_support.rs"]
mod test_support;

use rc_mcp::{McpContext, RcMcpServer};

mod mcp_coverage;
mod no_unlock_or_trust;
mod secret_canaries;
mod secret_canary;
mod tool_contract;
mod tool_gate;
mod transports;
