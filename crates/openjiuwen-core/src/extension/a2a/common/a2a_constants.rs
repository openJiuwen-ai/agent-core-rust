//! Shared A2A constants — mirrors Java `A2aConstants`.

/// JSON-RPC path mounted by the Rust a2a server.
pub const JSON_RPC_PATH: &str = "/a2a/jsonrpc";

/// Well-known agent card path served by the Rust a2a server.
pub const WELL_KNOWN_AGENT_CARD_PATH: &str = "/.well-known/agent-card.json";

/// Default call timeout in seconds (mirrors Python `A2ASSECallTool` 180s default).
pub const DEFAULT_TIMEOUT: f32 = 180.0;

/// No-timeout sentinel (mirrors Python `NO_TIMEOUT` / MCP `NO_TIMEOUT`).
pub const NO_TIMEOUT: f32 = -1.0;

/// Default agent-card input modes (`text/plain` + `application/json`).
pub const DEFAULT_INPUT_MODES: [&str; 2] = ["text/plain", "application/json"];

/// Default agent-card output modes.
pub const DEFAULT_OUTPUT_MODES: [&str; 2] = ["text/plain", "application/json"];
