//! StreamableHttpMcpClient — streamable-HTTP-transport MCP client backed by
//! the `rmcp` crate (1.7+).
//!
//! Mirrors the transport selection in Python's `openjiuwen.core.foundation.tool.mcp.client.streamable_http_client`:
//! connects to a remote MCP server exposing the Streamable HTTP transport
//! (single endpoint, POST JSON-RPC + GET SSE stream), and exposes
//! `list_tools` / `call_tool`.
//!
//! Lifecycle mirrors [`StdioMcpClient`]: `connect` starts the rmcp service
//! (HTTP handshake + initialize); the `RunningService` lives inside an
//! `Option` behind a `Mutex`. `disconnect` cancels the service. The only
//! difference from stdio is the transport construction (`from_uri` vs
//! `TokioChildProcess`) — list/call/disconnect/peer are identical because
//! rmcp's `Peer` is transport-agnostic.
//!
//! Used for modelscope-hosted MCP servers (fetch / 12306 / stock / flight),
//! all of which expose `type: streamable_http`.
//!
//! ## Auto-reconnect on dead session
//!
//! Unlike a stdio subprocess, a remote streamable-http **server** can end the
//! SSE/HTTP session after a period of idle (modelscope kills it in ~tens of
//! minutes). Our cached `RunningService` then goes zombie: rmcp's internal
//! `tx` channel is closed, so the next `call_tool`/`list_tools` returns
//! [`ServiceError::TransportClosed`] (or `TransportSend(_)`). To hide this
//! from callers, `call_tool`/`list_tools` detect a recoverable transport
//! error (or a missing session) and **reconnect once**: cancel the stale
//! `RunningService`, re-`serve_client`, retry the call. Genuine server-side
//! errors (`ServiceError::McpError` — bad params, method-not-found) are NOT
//! retried; reconnecting cannot fix those. See [`Self::reconnect`] and
//! [`is_recoverable_transport_error`].

use std::sync::Mutex;

use async_trait::async_trait;
use rmcp::model::{CallToolRequestParams, Tool};
use rmcp::service::{RunningService, RoleClient};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::{serve_client, Peer, ServiceError};

use super::stdio_client::extract_result_content;
use super::{McpClient, McpServerConfig, McpToolCard, McpToolResult};
use crate::common::exception::{BaseError, StatusCode, build_error};

/// Streamable-HTTP-transport MCP client.
///
/// One `StreamableHttpMcpClient` = one remote URL + one rmcp session. The
/// session is shared across calls via the inner `Mutex<Option<Session>>`.
pub struct StreamableHttpMcpClient {
    config: McpServerConfig,
    /// The running service (owns the peer + HTTP transport + JoinHandle).
    /// `None` when disconnected. Mutex because every call needs a peer clone
    /// (cheap — Peer is `#[derive(Clone)]`, internally Arc-backed).
    session: Mutex<Option<Session>>,
}

/// Held session: the running service (which owns the peer, the streamable-http
/// transport, and the background task JoinHandle). Dropping it via `cancel()`
/// cancels the token + awaits the task, closing the HTTP connection cleanly.
struct Session {
    service: RunningService<RoleClient, ()>,
}

impl StreamableHttpMcpClient {
    pub fn new(config: McpServerConfig) -> Self {
        Self {
            config,
            session: Mutex::new(None),
        }
    }

    /// The remote URL for this server (from `params["url"]`), for diagnostics.
    fn url(&self) -> String {
        self.config
            .params
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or(&self.config.server_path)
            .to_string()
    }
}

#[async_trait]
impl McpClient for StreamableHttpMcpClient {
    async fn connect(&self, retry_times: u32, _timeout: f32) -> Result<bool, BaseError> {
        // HTTP connect + initialize. Retries: re-attempt on handshake failure
        // (modelscope cold start, transient 5xx, session-resumption hiccups).
        let mut last_err: Option<String> = None;
        for attempt in 0..=retry_times {
            if attempt > 0 {
                log::debug!(
                    "MCP streamable_http connect retry {}/{} for server '{}'",
                    attempt,
                    retry_times,
                    self.config.server_name
                );
            }
            match self.try_connect_once().await {
                Ok(()) => return Ok(true),
                Err(e) => {
                    last_err = Some(e.message().to_string());
                    log::warn!(
                        "MCP streamable_http connect attempt {} failed for server '{}': {}",
                        attempt + 1,
                        self.config.server_name,
                        e.message()
                    );
                }
            }
        }
        Err(build_error(
            StatusCode::ToolExecutionError,
            format!(
                "MCP streamable_http connect failed for server '{}' (url={}): {}",
                self.config.server_name,
                self.url(),
                last_err.unwrap_or_default()
            ),
        ))
    }

    async fn disconnect(&self, _timeout: f32) -> Result<bool, BaseError> {
        // Take the RunningService out of the slot (Option::take) so we own it,
        // then call `.cancel().await` — cancels the CancellationToken AND awaits
        // the background task's JoinHandle, which drops the transport → closes
        // the HTTP connection. rmcp 1.7 `cancel` returns Result<QuitReason,
        // JoinError>; a JoinError here is non-fatal (task already ended).
        let taken = {
            let mut session = self.session.lock().map_err(|e| {
                build_error(StatusCode::ToolExecutionError, format!("session lock: {e}"))
            })?;
            session.take()
        };
        if let Some(s) = taken {
            if let Err(e) = s.service.cancel().await {
                log::warn!(
                    "MCP streamable_http cancel join error for server '{}': {}",
                    self.config.server_name,
                    e
                );
            }
            log::info!(
                "MCP streamable_http disconnected: server='{}'",
                self.config.server_name
            );
        }
        Ok(true)
    }

    async fn list_tools(&self, _timeout: f32) -> Result<Vec<McpToolCard>, BaseError> {
        // First attempt against the cached session (if any). On a recoverable
        // transport error (server expired the SSE session), reconnect once
        // and retry — see the module doc on auto-reconnect.
        let tools = match self.peer().ok() {
            Some(peer) => match peer.list_all_tools().await {
                Ok(t) => t,
                Err(e) if is_recoverable_transport_error(&e) => {
                    log::warn!(
                        "MCP streamable_http list_tools transport error for server '{}', reconnecting: {}",
                        self.config.server_name,
                        e
                    );
                    self.reconnect().await?;
                    self.peer()?.list_all_tools().await.map_err(|e| {
                        build_error(
                            StatusCode::ToolExecutionError,
                            format!(
                                "MCP list_tools failed for server '{}' (after reconnect): {}",
                                self.config.server_name, e
                            ),
                        )
                    })?
                }
                Err(e) => {
                    return Err(build_error(
                        StatusCode::ToolExecutionError,
                        format!(
                            "MCP list_tools failed for server '{}': {}",
                            self.config.server_name, e
                        ),
                    ))
                }
            },
            None => {
                // No cached session (previous failure cleared it, or never
                // connected) — reconnect then list.
                log::debug!(
                    "MCP streamable_http list_tools: no session for server '{}', reconnecting",
                    self.config.server_name
                );
                self.reconnect().await?;
                self.peer()?.list_all_tools().await.map_err(|e| {
                    build_error(
                        StatusCode::ToolExecutionError,
                        format!(
                            "MCP list_tools failed for server '{}' (after reconnect): {}",
                            self.config.server_name, e
                        ),
                    )
                })?
            }
        };
        let cards = tools
            .into_iter()
            .map(|t: Tool| McpToolCard {
                id: String::new(),
                name: t.name.to_string(),
                server_name: self.config.server_name.clone(),
                server_id: self.config.server_id.clone(),
                description: t.description.unwrap_or_default().to_string(),
                input_params: serde_json::to_value(&*t.input_schema)
                    .unwrap_or(serde_json::Value::Null),
            })
            .collect();
        Ok(cards)
    }

    async fn call_tool(
        &self,
        tool_name: &str,
        arguments: &serde_json::Value,
        _timeout: f32,
    ) -> Result<McpToolResult, BaseError> {
        let args_obj = match arguments {
            serde_json::Value::Object(m) => Some(m.clone()),
            serde_json::Value::Null => None,
            _ => {
                // Non-object arguments: MCP tools expect a JSON object of
                // named params. Coerce by wrapping in a "value" key.
                let mut map = serde_json::Map::new();
                map.insert("value".to_string(), arguments.clone());
                Some(map)
            }
        };
        // rmcp 1.7: peer.call_tool takes CallToolRequestParams directly.
        let mut params = CallToolRequestParams::new(tool_name.to_string());
        if let Some(args) = args_obj {
            params = params.with_arguments(args);
        }

        let result = match self.peer().ok() {
            Some(peer) => match peer.call_tool(params.clone()).await {
                Ok(r) => r,
                Err(e) if is_recoverable_transport_error(&e) => {
                    log::warn!(
                        "MCP streamable_http call_tool '{}' transport error on server '{}', reconnecting: {}",
                        tool_name,
                        self.config.server_name,
                        e
                    );
                    self.reconnect().await?;
                    self.peer()?.call_tool(params).await.map_err(|e| {
                        build_error(
                            StatusCode::ToolExecutionError,
                            format!(
                                "MCP call_tool '{}' failed on server '{}' (after reconnect): {}",
                                tool_name, self.config.server_name, e
                            ),
                        )
                    })?
                }
                Err(e) => {
                    return Err(build_error(
                        StatusCode::ToolExecutionError,
                        format!(
                            "MCP call_tool '{}' failed on server '{}': {}",
                            tool_name, self.config.server_name, e
                        ),
                    ))
                }
            },
            None => {
                // No cached session — reconnect then call. Same path as the
                // recoverable-error branch above.
                log::debug!(
                    "MCP streamable_http call_tool '{}': no session for server '{}', reconnecting",
                    tool_name,
                    self.config.server_name
                );
                self.reconnect().await?;
                self.peer()?.call_tool(params).await.map_err(|e| {
                    build_error(
                        StatusCode::ToolExecutionError,
                        format!(
                            "MCP call_tool '{}' failed on server '{}' (after reconnect): {}",
                            tool_name, self.config.server_name, e
                        ),
                    )
                })?
            }
        };
        Ok(extract_result_content(result))
    }

    fn server_path(&self) -> &str {
        &self.config.server_path
    }

    async fn send_custom_request(
        &self,
        method: &str,
        params: &serde_json::Value,
        _timeout: f32,
    ) -> Result<serde_json::Value, BaseError> {
        use rmcp::model::{ClientRequest, CustomRequest, ServerResult};

        let build_req = || {
            CustomRequest::new(
                method.to_string(),
                if params.is_null() {
                    None
                } else {
                    Some(params.clone())
                },
            )
        };

        let send = |peer: Peer<RoleClient>| {
            let req = ClientRequest::CustomRequest(build_req());
            async move { peer.send_request(req).await }
        };

        let result = match self.peer().ok() {
            Some(peer) => match send(peer.clone()).await {
                Ok(r) => r,
                Err(e) if is_recoverable_transport_error(&e) => {
                    log::warn!(
                        "MCP streamable_http send_custom '{}' transport error on server '{}', reconnecting: {}",
                        method,
                        self.config.server_name,
                        e
                    );
                    self.reconnect().await?;
                    send(self.peer()?).await.map_err(|e| {
                        build_error(
                            StatusCode::ToolMcpExecutionError,
                            format!(
                                "MCP send_custom '{}' failed on server '{}' (after reconnect): {}",
                                method, self.config.server_name, e
                            ),
                        )
                    })?
                }
                Err(e) => {
                    return Err(build_error(
                        StatusCode::ToolMcpExecutionError,
                        format!(
                            "MCP send_custom '{}' failed on server '{}': {}",
                            method, self.config.server_name, e
                        ),
                    ))
                }
            },
            None => {
                log::debug!(
                    "MCP streamable_http send_custom '{}': no session for server '{}', reconnecting",
                    method,
                    self.config.server_name
                );
                self.reconnect().await?;
                send(self.peer()?).await.map_err(|e| {
                    build_error(
                        StatusCode::ToolMcpExecutionError,
                        format!(
                            "MCP send_custom '{}' failed on server '{}' (after reconnect): {}",
                            method, self.config.server_name, e
                        ),
                    )
                })?
            }
        };

        // CustomResult is the catch-all for custom methods; a strongly-typed
        // ServerResult variant may still come back for a method rmcp knows
        // (e.g. a plain tools/call). Accept both — the host adapter parses.
        match result {
            ServerResult::CustomResult(c) => Ok(c.0),
            other => Ok(serde_json::to_value(other).unwrap_or(serde_json::Value::Null)),
        }
    }
}

impl StreamableHttpMcpClient {
    /// One connect attempt: build the streamable-http transport from the URL,
    /// serve, store session. rmcp's `StreamableHttpClientTransport::from_uri`
    /// owns the reqwest client + SSE stream + POST channel internally; the
    /// `RunningService` owns the transport.
    async fn try_connect_once(&self) -> Result<(), BaseError> {
        let url = self.url();
        if url.is_empty() {
            return Err(build_error(
                StatusCode::ConfigError,
                format!(
                    "streamable_http MCP server '{}' missing url (checked params.url and server_path)",
                    self.config.server_name
                ),
            ));
        }
        let transport = StreamableHttpClientTransport::from_uri(url.as_str());
        let service = serve_client((), transport).await.map_err(|e| {
            build_error(
                StatusCode::ToolExecutionError,
                format!(
                    "MCP streamable_http serve failed for server '{}': {}",
                    self.config.server_name,
                    e
                ),
            )
        })?;

        let mut session = self.session.lock().map_err(|e| {
            build_error(StatusCode::ToolExecutionError, format!("session lock: {e}"))
        })?;
        *session = Some(Session { service });
        log::info!(
            "MCP streamable_http connected: server='{}' url={}",
            self.config.server_name,
            url
        );
        Ok(())
    }

    /// Tear down the cached session (if any) and re-establish it.
    ///
    /// Called from `call_tool`/`list_tools` when the transport is dead
    /// (modelscope expired the SSE session → rmcp `tx` channel closed →
    /// `ServiceError::TransportClosed`) or when the session slot is `None`
    /// (a previous failure cleared it). Cancels the stale `RunningService`
    /// (closes the HTTP connection + reaps the bg task) then re-runs
    /// [`Self::try_connect_once`]. Reconnect is NOT recursive: it calls
    /// `try_connect_once` directly (no retry loop — `connect()` owns retry).
    /// On failure the slot stays `None`; the next call will attempt
    /// reconnect again, bounded by `call_tool`/`list_tools` retrying once.
    async fn reconnect(&self) -> Result<(), BaseError> {
        // Take the stale session out (Option::take) so we own it, then cancel.
        // Same pattern as disconnect(): cancel() consumes self, cancels the
        // CancellationToken + awaits the JoinHandle → drops the transport →
        // closes the HTTP connection. JoinError here is non-fatal.
        let taken = {
            let mut session = self.session.lock().map_err(|e| {
                build_error(StatusCode::ToolExecutionError, format!("session lock: {e}"))
            })?;
            session.take()
        };
        if let Some(s) = taken {
            if let Err(e) = s.service.cancel().await {
                log::warn!(
                    "MCP streamable_http reconnect: cancel join error for server '{}': {}",
                    self.config.server_name,
                    e
                );
            }
        }
        log::info!(
            "MCP streamable_http reconnecting: server='{}' url={}",
            self.config.server_name,
            self.url()
        );
        self.try_connect_once().await
    }

    /// Clone out a `Peer` (cheap — Peer is `#[derive(Clone)]`, Arc-backed).
    /// Held only long enough to clone, so the Mutex is not held across .await.
    fn peer(&self) -> Result<Peer<RoleClient>, BaseError> {
        let session = self.session.lock().map_err(|e| {
            build_error(StatusCode::ToolExecutionError, format!("session lock: {e}"))
        })?;
        let sess = session
            .as_ref()
            .ok_or_else(|| {
                build_error(
                    StatusCode::ToolExecutionError,
                    format!(
                        "MCP not connected to server '{}'",
                        self.config.server_name
                    ),
                )
            })?;
        Ok(sess.service.peer().clone())
    }
}

/// Whether a `ServiceError` from `call_tool`/`list_tools` indicates the rmcp
/// transport is dead (and thus a reconnect can recover it), vs. a genuine
/// server-side error that reconnecting cannot fix.
///
/// - `TransportClosed`: rmcp's `tx` channel closed (server ended the SSE
///   stream / session expired). The canonical "stale session" signal.
/// - `TransportSend(_)`: a send-side transport failure (connection reset,
///   broken pipe, etc.). Also worth a reconnect attempt.
/// - `McpError`: the server returned a valid JSON-RPC error response (bad
///   params, method-not-found, internal error). Reconnecting won't change
///   the server's answer → NOT recoverable.
/// - `Timeout` / `Cancelled` / `UnexpectedResponse`: not transport-death;
///   retrying on a fresh session won't help → NOT recoverable.
fn is_recoverable_transport_error(e: &ServiceError) -> bool {
    matches!(
        e,
        ServiceError::TransportClosed | ServiceError::TransportSend(_)
    )
}
