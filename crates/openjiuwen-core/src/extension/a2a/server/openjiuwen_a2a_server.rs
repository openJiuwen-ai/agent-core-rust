//! Mirrors Java `com.openjiuwen.extensions.a2a.server.OpenJiuwenA2aServer`.
//!
//! Java is the Spring/non-CDI assembly entry: it wires the SDK
//! `JSONRPCHandler` + `OpenJiuwenA2aRequestHandler` + `OpenJiuwenA2aAgentExecutor`
//! into a published `AgentCard`, and its native-serving path is the rust
//! `lf_axum_server` (Java `nativeServe`). The demo main path does not go
//! through this class — the Spring auto-config builds it, and `build()` swaps
//! the transport executor to the rust/JNI path when rust is live.
//!
//! Rust has no 1:1 type twin: the axum serving capability lives in
//! [`serve`](crate::extension::a2a::server::lf_axum_server::serve)
//! (`lf_axum_server.rs`), and the per-method dispatch it hosts is
//! [`handle_jsonrpc_request`]
//! (crate::extension::a2a::server::transport::json_rpc_transport_wrapper::handle_jsonrpc_request).
//! This file is the name-mirror of the Java assembly entry documenting that
//! mapping (report: OpenJiuwenA2aServer card, keep/java-only).

/// Re-export the rust native-serving entry that mirrors Java `nativeServe`
/// (the axum A2A server over `openjiuwen_a2a_agent_executor`).
pub use crate::extension::a2a::server::lf_axum_server::serve;

/// The dispatch `RequestHandler` equivalent rust hosts inside the axum server
/// (Java `OpenJiuwenA2aRequestHandler`'s SDK `DefaultRequestHandler` assembly
/// is sunk here).
pub use crate::extension::a2a::server::transport::json_rpc_transport_wrapper::handle_jsonrpc_request;