//! The server's own tools, which wrap no engine command (RC-120-10), each with the class the gate
//! holds it to; the page lists them below the commands. `scripts/mcp-coverage.sh` reads this
//! table without compiling, so a row keeps this exact shape -
//! `ServerTool { tool: "<name>", class: CommandClass::<Class>, summary: "<text>" },` - with no
//! escaped quotes in the summary.

use rc_engine::CommandClass;

/// A tool of the server itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerTool {
    pub tool: &'static str,
    /// The class the gate holds every call of it to.
    pub class: CommandClass,
    pub summary: &'static str,
}

/// The server's own tools, sorted by name.
pub const SERVER_TOOLS: &[ServerTool] = &[
    ServerTool {
        tool: "code_api",
        class: CommandClass::Read,
        summary: "Code Mode: how a program calls a tool, and every read tool it can call as one compact line, from the tools' own schemas",
    },
    ServerTool {
        tool: "code_execute",
        class: CommandClass::Read,
        summary: "Code Mode: run one JavaScript program that calls the read tools itself and answers only its result; off unless the person switched it on",
    },
];
