//! Duplex ability support split from Java `DuplexAbilityManager`:
//! JSON / tool-info / MCP / A2A capabilities.
//!
//! Mirrors the Java `com.openjiuwen.core.duplexagent.ability` package. The
//! streaming A2A invoke itself stays deferred (JNI CallbackTool / Java
//! `StreamingRemoteAgent`); `remote_a2a_tool_executor` holds the rust-core
//! parts (remote-agent arg defaults + remote error builder) mirroring Java
//! `RemoteA2aToolExecutor`.

pub mod duplex_mcp_tool_adapter;
pub mod remote_a2a_tool_executor;
pub mod tool_call_json_support;
pub mod tool_info_list_support;
