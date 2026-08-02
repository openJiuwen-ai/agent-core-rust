//! MCP (Model Context Protocol) client — Rust implementation.
//!
//! Mirrors Python `openjiuwen.core.foundation.tool.mcp`:
//! - [`McpClient`] trait: `connect / disconnect / list_tools / call_tool` (async).
//! - [`StdioMcpClient`]: stdio transport via the `rmcp` crate (TokioChildProcess
//!   + ClientSession), aligning with Python's `StdioClient` (which uses the
//!   `mcp` Python SDK's `stdio_client`).
//! - [`StreamableHttpMcpClient`]: streamable HTTP transport via rmcp 1.7+
//!   (`StreamableHttpClientTransport::from_uri`), aligning with Python's
//!   `StreamableHttpClient`. Used for modelscope-hosted MCP servers.
//! - [`build_client`]: factory that picks the concrete client by
//!   `McpServerConfig.client_type` ("stdio" | "streamable_http").
//! - [`extract_result_content`]: compact a `CallToolResult` to a single value,
//!   mirroring Python's `extract_mcp_tool_result_content`.
//!
//! Storage of the client itself is host-specific: a binding (JNI/napi/PyO3)
//! constructs a client via [`build_client`] from a `McpServerConfig`, holds it,
//! and exposes `list_tools` / `call_tool` to the host language. The Rust ReAct
//! loop does not directly reference MCP — tools surfaced from MCP are wrapped
//! into the ability manager by the host (see jiuwen_sa_java's McpToolRegistrar).

pub mod stdio_client;
pub mod streamable_http_client;
pub mod abstract_http_client;
pub mod sse_client;
pub mod playwright_client;
pub mod openapi_client;
pub mod provider;
pub mod task;
pub mod normalizer;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::common::utils::format_with_schema;
use crate::foundation::tool::base::{Tool, ToolCard};
use crate::foundation::tool::schema::McpToolInfo;

/// Default no-timeout sentinel (mirrors Python `NO_TIMEOUT`).
pub const NO_TIMEOUT: f32 = -1.0;

/// MCP server configuration — mirrors Python `McpServerConfig` / Java `McpServerConfig`.
///
/// `params` carries transport-specific fields:
/// - stdio: `{command, args, env, cwd}`
/// - streamable_http: `{url}`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerConfig {
    pub server_id: String,
    pub server_name: String,
    pub server_path: String,
    /// "stdio" | "streamable_http" (dispatched by [`build_client`]).
    #[serde(default = "default_client_type")]
    pub client_type: String,
    #[serde(default)]
    pub params: HashMap<String, serde_json::Value>,
    /// Authentication headers (mirrors Java `auth_headers: Map<String,String>`).
    #[serde(default)]
    pub auth_headers: HashMap<String, String>,
    /// Authentication query parameters (mirrors Java `auth_query_params`).
    #[serde(default)]
    pub auth_query_params: HashMap<String, String>,
}

fn default_client_type() -> String {
    "stdio".to_string()
}

/// MCP tool metadata — mirrors Python `McpToolCard` (name/server_name/
/// description/input_params). `input_params` is the JSON Schema for the tool.
///
/// Note: `input_params` serializes as `inputParams` (camelCase) to match the
/// Java `McpToolCard` side, where the field is inherited from `ToolCard` and
/// has no `@JsonProperty("input_params")` override (Jackson defaults to
/// camelCase). The other fields (name/server_name/description) are snake_case
/// on both sides via `@JsonProperty`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpToolCard {
    /// Composite tool id `serverId.serverName.toolName` (set by `ToolMgr` on
    /// registration; empty for freshly-listed cards). Mirrors Java `ToolCard.id`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub name: String,
    pub server_name: String,
    /// Server identifier - mirrors Java `McpToolCard.serverId`
    /// (`@JsonProperty("server_id")`). Populated from `config.server_id` by
    /// `StdioMcpClient`/`StreamableHttpMcpClient` `list_tools` so the Java host
    /// can route on server id (e.g. `CockpitMcpToolCards.upgrade` matches
    /// `"ui-agent-mcp"`, `CockpitMcpTool` matches `"media-agent-mcp"`) on the
    /// native path - matching `CockpitSdkMcpClient.listTools` which sets
    /// `card.setServerId(config.getServerId())`. Empty for freshly-listed cards
    /// when the config carries no server id; skipped from JSON when empty to
    /// match the `id` field's behavior.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub server_id: String,
    pub description: String,
    /// JSON Schema object (parameters). Serializes as `inputParams` to match
    /// Java's `ToolCard.inputParams` field (camelCase, no @JsonProperty override).
    #[serde(rename = "inputParams")]
    pub input_params: serde_json::Value,
}

impl McpToolCard {
    /// Build the LLM-facing tool info for this MCP tool — mirrors Java
    /// `McpToolCard.toolInfo()` returning `McpToolInfo` (extends ToolInfo
    /// with `server_name`). Blank-fallback name -> "" (MCP cards carry no
    /// id-fallback semantics here; the card's name is the tool name).
    pub fn tool_info(&self) -> McpToolInfo {
        McpToolInfo {
            type_: "function".to_string(),
            name: self.name.clone(),
            description: self.description.clone(),
            parameters: self.input_params.clone(),
            server_name: self.server_name.clone(),
        }
    }
}

/// Compact representation of a tool result — mirrors Python
/// `extract_mcp_tool_result_content`: the last content item's text, or data,
/// or a best-effort string.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum McpToolResult {
    /// Plain text result (most common).
    Text(String),
    /// Non-text result (image placeholder, raw data, etc.) — already stringified.
    Other(String),
}

impl McpToolResult {
    pub fn into_string(self) -> String {
        match self {
            McpToolResult::Text(s) | McpToolResult::Other(s) => s,
        }
    }
}

/// MCP client trait — mirrors Python `McpClient` ABC.
///
/// All methods are async and take a timeout in seconds (`NO_TIMEOUT` = no
/// timeout). Implementations bridge to the rmcp crate (Rust) or to a host
/// SDK (Java/Python) via the binding layer.
#[async_trait]
pub trait McpClient: Send + Sync {
    /// Connect to the MCP server. Returns true on success.
    async fn connect(&self, retry_times: u32, timeout: f32) -> Result<bool, BaseError>;

    /// Disconnect from the server.
    async fn disconnect(&self, timeout: f32) -> Result<bool, BaseError>;

    /// List all tools exposed by the server.
    async fn list_tools(&self, timeout: f32) -> Result<Vec<McpToolCard>, BaseError>;

    /// Call a tool by name with the given arguments. Returns the compact
    /// result content.
    async fn call_tool(
        &self,
        tool_name: &str,
        arguments: &serde_json::Value,
        timeout: f32,
    ) -> Result<McpToolResult, BaseError>;

    /// Get info for a specific tool (default: scan list_tools).
    async fn get_tool_info(&self, tool_name: &str, timeout: f32) -> Result<Option<McpToolCard>, BaseError> {
        let tools = self.list_tools(timeout).await?;
        Ok(tools.into_iter().find(|t| t.name == tool_name))
    }

    /// List resources exposed by the server (default: empty - mirrors Java's
    /// `listResources` default `List.of()`).
    async fn list_resources(&self, _timeout: f32) -> Result<Vec<serde_json::Value>, BaseError> {
        Ok(Vec::new())
    }

    /// Read one resource by URI (default: unsupported - mirrors Java's
    /// `readResource` default throwing `UnsupportedOperationException`).
    async fn read_resource(
        &self,
        _uri: &str,
        _timeout: f32,
    ) -> Result<Vec<serde_json::Value>, BaseError> {
        Err(build_error(
            StatusCode::ToolMcpExecutionError,
            "MCP resource read is not supported by this client",
        ))
    }

    /// Server path / identifier (for logging).
    fn server_path(&self) -> &str;

    /// Send an arbitrary MCP JSON-RPC request and return the raw response.
    ///
    /// Used for MCP extension methods (e.g. `tasks/get`, `tasks/update`,
    /// `tasks/result`, or a task-augmented `tools/call` carrying `_meta` and
    /// a `task` field). The core does NOT interpret task semantics — the
    /// caller (host binding / extension adapter) builds the `params` payload
    /// per the MCP spec and parses the returned JSON itself.
    ///
    /// `params` may be `Value::Null` for methods that take no params; the
    /// implementation maps that to a params-less request. Default impl
    /// returns unsupported so concrete clients must opt in.
    async fn send_custom_request(
        &self,
        _method: &str,
        _params: &serde_json::Value,
        _timeout: f32,
    ) -> Result<serde_json::Value, BaseError> {
        Err(build_error(
            StatusCode::ToolMcpExecutionError,
            "send_custom_request is not supported by this client",
        ))
    }
}

/// Construct a concrete [`McpClient`] from a server config, dispatching on
/// `client_type`:
/// - `"stdio"` → [`stdio_client::StdioMcpClient`] (rmcp `TokioChildProcess`).
/// - `"streamable_http"` →
///   [`streamable_http_client::StreamableHttpMcpClient`] (rmcp
///   `StreamableHttpClientTransport::from_uri`, reads `params["url"]`).
///
/// Unknown client types fall back to stdio (the historical default) with a
/// warning, so a misconfigured SSE/Legacy entry degrades to a stdio attempt
/// rather than crashing the agent — the connect will then fail loudly per
/// server, which `McpToolRegistrar` skips fault-tolerantly.
///
/// Used by the JNI binding (`JniMcpClient.nativeCreate`) so one Java factory
/// (`OfficialMcpClientFactory`) can serve both stdio and streamable_http
/// servers through the same `McpClient` handle.
pub fn build_client(config: McpServerConfig) -> Arc<dyn McpClient> {
    let ct = config.client_type.as_str();
    match ct {
        "streamable_http" => {
            log::debug!(
                "build_client: streamable_http — server='{}'",
                config.server_name
            );
            Arc::new(streamable_http_client::StreamableHttpMcpClient::new(config))
        }
        "stdio" | "" => {
            log::debug!("build_client: stdio — server='{}'", config.server_name);
            Arc::new(stdio_client::StdioMcpClient::new(config))
        }
        "sse" => {
            log::debug!("build_client: sse — server='{}'", config.server_name);
            Arc::new(sse_client::SseClient::new(config))
        }
        "openapi" => {
            log::debug!("build_client: openapi — server='{}'", config.server_name);
            Arc::new(openapi_client::OpenApiClient::new(config))
        }
        "playwright" => {
            log::debug!("build_client: playwright — server='{}'", config.server_name);
            Arc::new(playwright_client::PlaywrightClient::new(config))
        }
        other => {
            log::warn!(
                "build_client: client_type='{}' on server '{}' not supported on rust backend \
                 (supported: stdio, streamable_http, sse, openapi, playwright) — falling back to stdio",
                other,
                config.server_name
            );
            Arc::new(stdio_client::StdioMcpClient::new(config))
        }
    }
}


// ---------------------------------------------------------------------------
// McpClientProvider SPI + McpClientFactory registry
// ---------------------------------------------------------------------------

/// Provider SPI for [`McpClient`] - mirrors Java `McpClientProvider`.
///
/// `type_name()` is the transport key (e.g. `"streamable_http"`, `"sse"`);
/// `create()` builds a client from a config. The JNI host registers Java
/// SDK-backed providers (e.g. `CockpitSdkMcpClient`) to override the built-in
/// stdio / streamable_http transports.
pub trait McpClientProvider: Send + Sync {
    fn type_name(&self) -> &str;
    fn create(&self, config: McpServerConfig) -> Arc<dyn McpClient>;
}

/// Registry of `McpClientProvider` overrides - mirrors Java
/// `McpClientFactory.REGISTRY` (ConcurrentHashMap) + `ServiceLoader` discovery.
///
/// Rust uses an explicit [`register_provider`] (the JNI host wires providers at
/// startup) instead of classpath `ServiceLoader`. The built-in stdio and
/// streamable_http transports are always available via [`build_client`] as the
/// fallback when no override is registered for a type.
static MCP_PROVIDER_MAP: OnceLock<Mutex<HashMap<String, Arc<dyn McpClientProvider>>>> = OnceLock::new();

fn provider_map() -> &'static Mutex<HashMap<String, Arc<dyn McpClientProvider>>> {
    MCP_PROVIDER_MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Normalize a `client_type` for registry lookup: lowercase, and
/// `streamable-http` -> `streamable_http` (mirrors Java `McpClientFactory.create`).
fn normalize_client_type(client_type: &str) -> String {
    let lower = client_type.to_ascii_lowercase();
    if lower == "streamable-http" {
        "streamable_http".to_string()
    } else {
        lower
    }
}

/// Register an MCP client provider under its `type_name` (mirrors Java
/// `McpClientFactory.register`). The provider overrides the built-in transport
/// for that type. Lookup is case-insensitive (so a Java `"SSE"` registration
/// matches a lowercase `"sse"` lookup).
pub fn register_provider(provider: Arc<dyn McpClientProvider>) {
    let name = normalize_client_type(provider.type_name());
    if let Ok(mut map) = provider_map().lock() {
        map.insert(name, provider);
    }
}

/// Whether an override provider is registered for `type_name` (mirrors Java
/// `McpClientFactory.hasProvider`). Case-insensitive.
pub fn has_provider(type_name: &str) -> bool {
    provider_map()
        .lock()
        .map(|m| m.contains_key(&normalize_client_type(type_name)))
        .unwrap_or(false)
}

/// Create a client from config (mirrors Java `McpClientFactory.create`).
///
/// Normalizes `client_type` (lowercase; `streamable-http` -> `streamable_http`),
/// consults the override registry first, then falls back to the built-in
/// [`build_client`] dispatch (stdio / streamable_http / stdio fallback). A
/// registered override always wins over the built-in transport, so the JNI host
/// can substitute its SDK-backed client for `streamable_http` / `sse`.
pub fn create_client(config: McpServerConfig) -> Arc<dyn McpClient> {
    let ct = normalize_client_type(&config.client_type);
    let override_provider = provider_map()
        .lock()
        .ok()
        .and_then(|m| m.get(&ct).cloned());
    if let Some(provider) = override_provider {
        log::debug!(
            "create_client: using registered provider '{}' for server '{}'",
            ct,
            config.server_name
        );
        return provider.create(config);
    }
    build_client(config)
}

// ---------------------------------------------------------------------------
// McpTool - a Tool backed by a single MCP server tool
// ---------------------------------------------------------------------------

/// A [`Tool`] that wraps a single MCP server tool for LLM function calling.
///
/// Mirrors Java `McpTool extends Tool`: `invoke` calls `McpClient::call_tool`
/// with the inputs and returns `{"result": <text>}`; streaming is unsupported
/// (returns [`StatusCode::ToolStreamNotSupported`], matching Java's
/// `stream()` throwing).
pub struct McpTool {
    client: Arc<dyn McpClient>,
    tool_card: ToolCard,
    /// The original MCP tool card (carries `server_id`/`server_name`, which the
    /// flattened `ToolCard` loses). Retained so the duplex ability manager's
    /// mcp.task direct-connection chain can build an `AsyncMcpTool` wrapper with
    /// the correct `server_id` (needed for `McpTaskToolCards::upgrade` +
    /// `requires_task_mode`). Mirrors java `McpTool` holding its `McpToolCard`.
    mcp_card: McpToolCard,
}

impl McpTool {
    /// Build an `McpTool` from a live client, the tool's card, and the
    /// composite `tool_id` (`serverId.serverName.toolName`, mirroring Java
    /// `ToolMgr.generateMcpToolId`). The `tool_id` becomes the `ToolCard.id`
    /// so the tool is addressable in the registry by that composite key.
    pub fn new(client: Arc<dyn McpClient>, card: McpToolCard, tool_id: String) -> Self {
        let mut tc = ToolCard::new(&tool_id, &card.name, &card.description);
        tc.input_params = card.input_params.clone();
        Self {
            client,
            tool_card: tc,
            mcp_card: card,
        }
    }

    /// The backing MCP client (for `ToolMgr` to drive `list_resources` etc.).
    pub fn client(&self) -> &Arc<dyn McpClient> {
        &self.client
    }

    /// The original MCP tool card (with `server_id`/`server_name`). Used by the
    /// duplex mcp.task direct-connection chain to build an `AsyncMcpTool`.
    pub fn mcp_card(&self) -> &McpToolCard {
        &self.mcp_card
    }
}

#[async_trait]
impl Tool for McpTool {
    fn card(&self) -> &ToolCard {
        &self.tool_card
    }

    fn as_mcp_tool(&self) -> Option<&McpTool> {
        Some(self)
    }

    async fn invoke(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError> {
        // Schema-validate/format inputs against the card's input_params when
        // non-empty — mirrors Java McpTool.invoke's
        // SchemaUtils.formatWithSchema(arguments, inputParams).
        let validated = {
            let params = &self.tool_card.input_params;
            if !params.is_null() && params.is_object() && !params.as_object().unwrap().is_empty() {
                format_with_schema(&inputs, params).unwrap_or_else(|_| inputs.clone())
            } else {
                inputs.clone()
            }
        };
        let args = if validated.is_null() || !validated.is_object() {
            serde_json::Value::Object(serde_json::Map::new())
        } else {
            validated
        };
        let result = self
            .client
            .call_tool(self.tool_card.name(), &args, NO_TIMEOUT)
            .await
            .map_err(|e| {
                build_error(
                    StatusCode::ToolMcpExecutionError,
                    format!(
                        "invoke failed: {}, method=invoke, card={}",
                        e,
                        self.tool_card.name()
                    ),
                )
            })?;
        Ok(serde_json::json!({ "result": result.into_string() }))
    }

    async fn invoke_as_stream(
        &self,
        _inputs: serde_json::Value,
    ) -> Vec<Result<serde_json::Value, BaseError>> {
        vec![Err(build_error(
            StatusCode::ToolStreamNotSupported,
            format!("card={}", self.tool_card.name()),
        ))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_tool_card_server_id_round_trip() {
        // Populated server_id serializes as snake_case "server_id" (matches
        // Java McpToolCard @JsonProperty("server_id")) and round-trips.
        let card = McpToolCard {
            id: String::new(),
            name: "search".to_string(),
            server_name: "ui-agent-mcp".to_string(),
            server_id: "ui-agent-mcp".to_string(),
            description: "search tool".to_string(),
            input_params: serde_json::json!({"type": "object"}),
        };
        let json = serde_json::to_string(&card).unwrap();
        assert!(
            json.contains("\"server_id\":\"ui-agent-mcp\""),
            "server_id must serialize as snake_case: {}",
            json
        );
        // input_params still serializes as camelCase "inputParams".
        assert!(
            json.contains("\"inputParams\""),
            "inputParams must stay camelCase: {}",
            json
        );
        let back: McpToolCard = serde_json::from_str(&json).unwrap();
        assert_eq!(back.server_id, "ui-agent-mcp");
        assert_eq!(back.server_name, "ui-agent-mcp");
    }

    #[test]
    fn mcp_tool_card_empty_server_id_skipped() {
        // Empty server_id is skipped from JSON (matches the `id` field's
        // skip_serializing_if behavior) so a freshly-listed card with no
        // server id serializes without the key; Java deserializes to "".
        let card = McpToolCard {
            id: String::new(),
            name: "calc".to_string(),
            server_name: "mock".to_string(),
            server_id: String::new(),
            description: "mock".to_string(),
            input_params: serde_json::json!({"type": "object"}),
        };
        let json = serde_json::to_string(&card).unwrap();
        assert!(
            !json.contains("server_id"),
            "empty server_id must be skipped: {}",
            json
        );
        let back: McpToolCard = serde_json::from_str(&json).unwrap();
        assert_eq!(back.server_id, "");
    }
}
