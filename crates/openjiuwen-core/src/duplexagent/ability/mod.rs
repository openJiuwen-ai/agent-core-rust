//! Duplex ability support split from Java `DuplexAbilityManager`:
//! JSON / tool-info / MCP / A2A capabilities.
//!
//! Mirrors the Java `com.openjiuwen.core.duplexagent.ability` package. The
//! `remote_a2a_tool_executor` (streaming A2A) is intentionally **not** ported
//! here — that path is owned separately and deferred per plan.

pub mod duplex_mcp_tool_adapter;
pub mod tool_call_json_support;
pub mod tool_info_list_support;
