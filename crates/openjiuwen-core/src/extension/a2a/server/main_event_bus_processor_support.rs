//! Mirrors Java `com.openjiuwen.extensions.a2a.server.MainEventBusProcessorSupport`.
//!
//! Java starts/stops the SDK `MainEventBusProcessor` outside CDI via
//! reflection (`start`/`stop` lifecycle on the SDK event bus).
//!
//! Rust has no equivalent: the event bus the SDK processor pumps is not
//! mirrored — the rust A2A server (`lf_axum_server.rs`) dispatches directly to
//! [`handle_jsonrpc_request`]
//! (crate::extension::a2a::server::transport::json_rpc_transport_wrapper::handle_jsonrpc_request)
//! with no Spring `MainEventBus` between transport and executor (report:
//! MainEventBusProcessorSupport card — "SDK/Spring EventBus 适配；rust 走
//! json_rpc_transport_wrapper，无需此桥"). A rust `serve` lifecycle starts its own
//! listener/executor loop; there is no bus object to start or stop.
//!
//! This file is the name-mirror documenting that the Java adapter has no
//! rust counterpart (capability-equivalent via direct dispatch).

/// Marker documenting that the Java `MainEventBusProcessor` lifecycle bridge
/// has no rust twin — the rust server owns its listener loop directly.
pub const NO_RUST_EVENT_BUS_BRIDGE: bool = true;

/// Mirrors Java `start(processor)` — no-op in rust (no SDK event bus to
/// start; the axum listener + dispatch loop start with [`serve`]).
pub fn start() {}

/// Mirrors Java `stop(processor)` — no-op in rust (see [`start`]).
pub fn stop() {}
