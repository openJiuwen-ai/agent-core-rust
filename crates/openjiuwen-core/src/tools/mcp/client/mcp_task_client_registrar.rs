//! Mirrors Java `com.openjiuwen.core.foundation.tool.mcp.client.McpTaskClientRegistrar`.
//!
//! Java: idempotently replaces the core default MCP HTTP transports
//! (`streamable_http` / `sse`) with the official-SDK-backed `SdkMcpClient`
//! provider (`DuplexSdkMcpClientProvider`, type name `duplex_sdk`) via
//! `McpClientFactory.register` + `ensureRegistered` double-checked locking.
//!
//! Rust has no registrar class: the SPI registry is [`register_provider`] and
//! client construction is [`create_client`], both in [`super::super`] (the mcp
//! module). Java's `ensureRegistered` upgrade (SdkMcpClient facade for
//! `sse` / `streamable_http`) is folded into the built-in provider composition
//! seeded at registry lazy init, so no startup registration is needed
//! (report: McpTaskClientRegistrar card — "无 Registrar 类；
//! register_provider / create_client"). This file is the name-mirror
//! re-exporting that mapping (1:1 Java file layout, 2026-09-04).

/// The capability-equivalents of Java `McpTaskClientRegistrar.ensureRegistered`:
/// provider registration and client construction live on the mcp module.
pub use super::super::{create_client, register_provider};
