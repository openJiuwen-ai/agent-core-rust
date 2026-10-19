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
//! - [`create_client`]: factory that picks the concrete client by
//!   `McpServerConfig.client_type` ("sse" | "stdio" | "streamable_http" |
//!   "openapi" | "playwright") — mirrors Java `McpClientFactory.create`
//!   (override registry first, unknown types error).
//! - [`extract_result_content`]: compact a `CallToolResult` to a single value,
//!   mirroring Python's `extract_mcp_tool_result_content`.
//!
//! Storage of the client itself is host-specific: a binding (JNI/napi/PyO3)
//! constructs a client via [`create_client`] from a `McpServerConfig`, holds it,
//! and exposes `list_tools` / `call_tool` to the host language. The Rust ReAct
//! loop does not directly reference MCP — tools surfaced from MCP are wrapped
//! into the ability manager by the host (see jiuwen_sa_java's McpToolRegistrar).
//!
//! # Java gold (`openjiuwen_extension` …/foundation/tool/mcp) mapping
//!
//! Task/contract types under [`task`] are near 1:1 with Java. Official MCP SDK
//! adapter classes from Java extension have **no same-named modules** here —
//! rust uses rmcp / native HTTP instead:
//!
//! | Java gold | Rust equivalent |
//! |-----------|-----------------|
//! | `client/SdkMcpClient` | `client/sdk_mcp_client` (facade over stdio/streamable/sse/openapi/playwright + task client) |
//! | `client/SdkTransportSupport` | `client/sdk_transport_support` (normalize / parse target / auth query) |
//! | `client/SdkMcpToolResultMapper` | `client/sdk_mcp_tool_result_mapper` (SDK result → normalized map; consumed by `mcp_invoke_result_normalizer` via the async-mcp-tool invoke path) |
//! | `client/McpDynamicAuthRequestCustomizer` | `client/mcp_dynamic_auth_request_customizer` |
//! | `client/McpTransportHttpClientSupport` | `client/mcp_transport_http_client_support` |
//! | `client/McpTaskClientRegistrar` | `register_provider` / `create_client` (no SPI registrar class) |
//! | `task/McpSdkRpcSupport` | `McpClient::send_custom_request` / peer `send_request` (see `task::mcp_task_rpc_steps`) |
//! | `McpInvokeResultNormalizer` | `mcp_invoke_result_normalizer` |
//! | `McpTransportFailures` | `mcp_transport_failures` |
pub mod abstract_http_client;
pub mod client;
pub mod mcp_transport_failures;
pub mod mcp_server_config;
pub mod mcp_server_config_utils;
pub mod mcp_task_tool_handle;
pub mod mcp_tool_card;
pub mod mcp_invoke_result_normalizer;
pub mod openapi_client;
pub mod playwright_client;
pub mod provider;
pub mod sse_client;
pub mod stdio_client;
pub mod streamable_http_client;
pub mod task;

pub use mcp_server_config::McpServerConfig;
pub use mcp_task_tool_handle::McpTaskToolHandle;
pub use mcp_tool_card::McpToolCard;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::common::utils::format_with_schema;
use crate::tools::tool_card::{Tool, ToolCard};

use crate::tools::mcp::client::sdk_mcp_client::OnReconnect;

/// Default no-timeout sentinel (mirrors Python `NO_TIMEOUT`).
pub const NO_TIMEOUT: f32 = -1.0;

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
/// Composite MCP tool id: `serverId.serverName.toolName` (mirrors Java
/// `ToolMgr.generateMcpToolId`).
pub fn generate_mcp_tool_id(server_id: &str, server_name: &str, tool_name: &str) -> String {
    format!("{}.{}.{}", server_id, server_name, tool_name)
}

#[async_trait]
pub trait McpClient: Send + Sync {
    /// Install a reconnect hook. Optional - the default no-op suits
    /// implementations without reconnection callbacks; `SdkMcpClient`
    /// overrides it to delegate to its own `set_on_reconnect`. The
    /// process-wide default wiring lives in `ResourceMgr::add_mcp_server`
    /// (see the contract note there); java origin: `SdkMcpClient.setOnReconnect`.
    async fn set_reconnect_hook(&self, _cb: Option<OnReconnect>) {}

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
    async fn get_tool_info(
        &self,
        tool_name: &str,
        timeout: f32,
    ) -> Result<Option<McpToolCard>, BaseError> {
        let tools = self.list_tools(timeout).await?;
        Ok(tools.into_iter().find(|t| t.name() == tool_name))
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

// ---------------------------------------------------------------------------
// McpClientProvider SPI + McpClientFactory registry
// ---------------------------------------------------------------------------

/// Provider SPI for [`McpClient`] - mirrors Java `McpClientProvider`.
///
/// `type_name()` is the transport key (e.g. `"streamable_http"`, `"sse"`);
/// `create()` builds a client from a config. Overrides go through
/// [`register_provider`] (mirror of Java `McpClientFactory.register`); the
/// built-in entries are seeded at lazy init, and their composition already
/// includes Java's `McpTaskClientRegistrar` upgrade (facade for sse /
/// streamable_http), so no host registration is required for the default
/// behavior.
pub trait McpClientProvider: Send + Sync {
    fn type_name(&self) -> &str;
    fn create(&self, config: McpServerConfig) -> Arc<dyn McpClient>;

    /// Optional second view over the created client: the task-capability
    /// trait object built from the *same* client in one construction.
    /// Providers whose concrete client implements
    /// [`task::McpTaskClientCapabilities`] return both views here; in Java the
    /// one object *is* both interfaces (`instanceof`), rust has no cross-trait
    /// downcast, so the views must be produced before the type is erased.
    /// Default `None` — callers fall back to wrapping the erased client in
    /// [`task::mcp_task_client::McpTaskClient`].
    fn create_with_task_view(
        &self,
        config: McpServerConfig,
    ) -> Option<(Arc<dyn McpClient>, Arc<dyn task::McpTaskClientCapabilities>)> {
        None
    }
}

/// Registry of `McpClientProvider` overrides - mirrors Java
/// `McpClientFactory.REGISTRY` (ConcurrentHashMap) + `ServiceLoader` discovery.
///
/// Rust uses an explicit [`register_provider`] (mirror of Java
/// `McpClientFactory.register`) instead of classpath `ServiceLoader`. The
/// five built-in providers are seeded at lazy init (see [`provider_map`]);
/// currently no host registers overrides — the registry is a reserved SPI.
static MCP_PROVIDER_MAP: OnceLock<Mutex<HashMap<String, Arc<dyn McpClientProvider>>>> =
    OnceLock::new();

fn provider_map() -> &'static Mutex<HashMap<String, Arc<dyn McpClientProvider>>> {
    MCP_PROVIDER_MAP.get_or_init(|| {
        // Mirrors Java `McpClientFactory`'s static block: the
        // ServiceLoader-discovered built-in providers populate REGISTRY before
        // any lookup, so `create` needs only one registry path — there is no
        // built-in dispatch fallback. [`register_provider`] overwrites these
        // entries afterwards (Java `register`), so overrides always win.
        let mut map: HashMap<String, Arc<dyn McpClientProvider>> = HashMap::new();
        map.insert(
            "stdio".to_string(),
            Arc::new(provider::StdioMcpClientProvider),
        );
        map.insert(
            "streamable_http".to_string(),
            Arc::new(provider::StreamableHttpMcpClientProvider),
        );
        map.insert("sse".to_string(), Arc::new(provider::SseMcpClientProvider));
        map.insert(
            "openapi".to_string(),
            Arc::new(provider::OpenApiMcpClientProvider),
        );
        map.insert(
            "playwright".to_string(),
            Arc::new(provider::PlaywrightMcpClientProvider),
        );
        Mutex::new(map)
    })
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

/// Whether a provider can serve `type_name` (mirrors Java
/// `McpClientFactory.hasProvider`). Case-insensitive. The built-in providers
/// are seeded into the registry (Java's ServiceLoader static block), so
/// built-in types are present unless overwritten.
pub fn has_provider(type_name: &str) -> bool {
    provider_map()
        .lock()
        .map(|m| m.contains_key(&normalize_client_type(type_name)))
        .unwrap_or(false)
}

/// Create a client from config (mirrors Java `McpClientFactory.create`).
///
/// Single registry path, exactly like Java: normalize `client_type`
/// (lowercase; `streamable-http` -> `streamable_http`), look up the provider
/// map — seeded with the five built-in providers (Java's ServiceLoader static
/// block) plus any host overrides via [`register_provider`] — and delegate to
/// `provider.create(config)`. There is no built-in dispatch fallback.
///
/// The built-in composition mirrors Java's live wiring: `sse` /
/// `streamable_http` resolve to the [`client::sdk_mcp_client::SdkMcpClient`]
/// facade (task_client / lock / on_reconnect, via Java's
/// `McpTaskClientRegistrar`), while `stdio` / `openapi` / `playwright` resolve
/// to raw transports.
///
/// Mirrors Java's strict contract: an unknown client type fails with
/// [`StatusCode::ToolMcpClientNotSupported`] (Java throws
/// `UnsupportedOperationException`).
pub fn create_client(config: McpServerConfig) -> Result<Arc<dyn McpClient>, BaseError> {
    create_client_with_task_view(config).map(|(client, _task)| client)
}

/// Create a client plus its optional task-capability view, from one
/// construction (mirrors Java's "the client object *is* the task view via
/// `instanceof`" — see [`McpClientProvider::create_with_task_view`]).
///
/// Same registry path as [`create_client`]: normalize `client_type`, look up
/// the provider (built-ins + host overrides), and delegate. Providers that
/// override `create_with_task_view` (the `sse` / `streamable_http`
/// [`client::sdk_mcp_client::SdkMcpClient`] facade) return both views of the
/// same client; all others fall back to the erased client with a `None` task
/// view (callers then wrap via [`task::mcp_task_client::McpTaskClient`]).
pub fn create_client_with_task_view(
    config: McpServerConfig,
) -> Result<
    (
        Arc<dyn McpClient>,
        Option<Arc<dyn task::McpTaskClientCapabilities>>,
    ),
    BaseError,
> {
    let ct = normalize_client_type(&config.client_type);
    let provider = provider_map().lock().ok().and_then(|m| m.get(&ct).cloned());
    match provider {
        Some(p) => {
            log::debug!(
                "create_client: using registered provider '{}' for server '{}'",
                ct,
                config.server_name
            );
            if let Some((client, task_view)) = p.create_with_task_view(config.clone()) {
                return Ok((client, Some(task_view)));
            }
            Ok((p.create(config), None))
        }
        None => Err(build_error(
            StatusCode::ToolMcpClientNotSupported,
            format!("Unsupported MCP client type: {}", config.client_type),
        )),
    }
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
    /// Task-capability view of the same client, carried from the creation
    /// point (mirrors Java: `McpTool.mcpClient` *is* the task view via
    /// `instanceof`; rust has no cross-trait downcast, so the provider hands
    /// both views out before the type is erased — see
    /// [`McpClientProvider::create_with_task_view`]). `Some` only for the
    /// facade path (sse / streamable_http); the duplex adapter falls back to
    /// wrapping [`McpClient`] in [`task::mcp_task_client::McpTaskClient`]
    /// when `None`.
    task_client: Option<Arc<dyn task::McpTaskClientCapabilities>>,
}

impl McpTool {
    /// Build an `McpTool` from a live client, the tool's card, and the
    /// composite `tool_id` (`serverId.serverName.toolName`, mirroring Java
    /// `ToolMgr.generateMcpToolId`). The `tool_id` becomes the `ToolCard.id`
    /// so the tool is addressable in the registry by that composite key.
    pub fn new(
        client: Arc<dyn McpClient>,
        card: McpToolCard,
        tool_id: String,
        task_client: Option<Arc<dyn task::McpTaskClientCapabilities>>,
    ) -> Self {
        let mut tc = ToolCard::new(&tool_id, card.name(), card.description());
        tc.input_params = card.input_params.clone();
        Self {
            client,
            tool_card: tc,
            mcp_card: card,
            task_client,
        }
    }

    /// The backing MCP client (for `ToolMgr` to drive `list_resources` etc.).
    pub fn client(&self) -> &Arc<dyn McpClient> {
        &self.client
    }

    /// The task-capability view carried from the creation point, if any
    /// (facade path). `None` for clients whose provider did not produce a
    /// task view (stdio / openapi / playwright / custom providers).
    pub fn task_client(&self) -> Option<&Arc<dyn task::McpTaskClientCapabilities>> {
        self.task_client.as_ref()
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

    async fn invoke_inner(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError> {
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

    async fn invoke_as_stream_inner(
        &self,
        _inputs: serde_json::Value,
    ) -> Vec<Result<serde_json::Value, BaseError>> {
        vec![Err(build_error(
            StatusCode::ToolStreamNotSupported,
            format!("card={}", self.tool_card.name()),
        ))]
    }
}
