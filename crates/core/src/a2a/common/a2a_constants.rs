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

/// Default protocol binding declared on agent-card interfaces — mirrors Java
/// `A2aConstants.DEFAULT_PROTOCOL_BINDING` ("HTTP+JSON"). The JSON-RPC
/// transport still rides HTTP; this is the *declared* binding only (wire
/// behaviour unchanged — declaration-level parity for agent-card wire output).
pub const DEFAULT_PROTOCOL_BINDING: &str = "HTTP+JSON";

/// Default agent-card version — mirrors Java `A2aConstants.DEFAULT_VERSION`
/// (distinct from the SDK protocol `VERSION = "1.0"` used for interface
/// `protocolVersion`).
pub const DEFAULT_VERSION: &str = "1.0.0";

/// Default agent-card name — mirrors Java `A2aConstants.DEFAULT_AGENT_NAME`.
pub const DEFAULT_AGENT_NAME: &str = "unknown";

/// Transport name for the JSON-RPC interface — mirrors Java
/// `A2aConstants.TRANSPORT_JSONRPC`.
pub const TRANSPORT_JSONRPC: &str = "JSONRPC";

/// Default SDK protocol version — mirrors Java
/// `A2aConstants.DEFAULT_PROTOCOL_VERSION`.
pub const DEFAULT_PROTOCOL_VERSION: &str = "1.0";

/// User-role wire name — mirrors Java `A2aConstants.ROLE_USER`.
pub const ROLE_USER: &str = "ROLE_USER";

/// Artifact id used for message-shaped results — mirrors Java
/// `A2aConstants.MESSAGE_ARTIFACT_ID`.
pub const MESSAGE_ARTIFACT_ID: &str = "message";

/// Host-event kind key — mirrors Java `A2aConstants.AGENT_EVENT_KIND`.
pub const AGENT_EVENT_KIND: &str = "event_kind";

/// Host-event artifact-delta value — mirrors Java
/// `A2aConstants.AGENT_EVENT_ARTIFACT_DELTA`.
pub const AGENT_EVENT_ARTIFACT_DELTA: &str = "artifact_delta";

/// Server-context streaming flag key — mirrors Java
/// `A2aConstants.SERVER_CONTEXT_IS_STREAM_KEY`.
pub const SERVER_CONTEXT_IS_STREAM_KEY: &str = "isStream";
