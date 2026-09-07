//! Mirrors Java `com.openjiuwen.extensions.a2a.server.OpenJiuwenA2aRequestHandler`.
//!
//! Java bootstraps the SDK `DefaultRequestHandler` + `MainEventBusProcessor`
//! (+ in-memory `TaskStore`/queue manager) for Spring/non-CDI use — the
//! SDK request-handling assembly this repo serves over.
//!
//! Rust has no same-named twin: the SDK dispatch + `RequestHandler` execution
//! chain is sunk into
//! [`handle_jsonrpc_request`]
//! (crate::extension::a2a::server::transport::json_rpc_transport_wrapper::handle_jsonrpc_request)
//! (`json_rpc_transport_wrapper.rs`), backed by a cached `DefaultRequestHandler`-style
//! executor in the JNI bridge — no Java request-handler object exists on the
//! rust path (report: OpenJiuwenA2aRequestHandler card — "SDK RequestHandler
//! 装配已由 json_rpc_transport_wrapper + JNI 薄壳取代").
//!
//! This file is the name-mirror documenting that mapping.

/// The rust dispatch entry that supersedes the Java SDK request-handler
/// assembly (see module doc).
pub use crate::extension::a2a::server::transport::json_rpc_transport_wrapper::handle_jsonrpc_request;