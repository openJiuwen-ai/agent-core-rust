//! Mirrors Java `com.openjiuwen.core.foundation.tool.mcp.task.McpSdkRpcSupport`.
//!
//! Java: package-private helper that sends custom MCP JSON-RPC requests
//! through an initialized `McpSyncClient` (`sendRequest` /
//! `sendToolResultRequest`) and converts arbitrary values to maps
//! (`toPlainMap`). The send path is a reflection hack — the official SDK
//! exposes no generic `sendRequest`, so Java reflects through
//! `delegate → initializer → mcpSession → sendRequest(Mono)` and blocks.
//!
//! Rust has no 1:1 class: the [`McpClient`](super::super::McpClient) trait
//! already exposes sending directly (`send_custom_request`; the stdio /
//! streamable_http peers implement it as `send_request`, and the hand-rolled
//! sse HTTP transport implements it as `call_rpc`), so no reflection is
//! needed — behavior aligned, implementation different (report:
//! McpSdkRpcSupport card — "rust 直接 peer.send_request…无需反射"). The
//! step-wise task RPC flow lives in [`super::mcp_task_rpc_steps`]. This file
//! is the name-mirror documenting that mapping (1:1 Java file layout,
//! 2026-09-04).

/// Marker documenting that the Java SDK reflection send-helper has no rust
/// twin — rust sends via the `McpClient` trait directly.
pub const NO_RUST_SDK_RPC_REFLECTION: bool = true;
