//! Mirrors Java `com.openjiuwen.extensions.a2a.server.registry.AgentRegistryService`.
//!
//! Java: registers the published agent card into every configured external
//! `AgentRegistry` when the server endpoint is ready (per-registry error
//! isolation — one failing registry never blocks the others). In the repo the
//! chain runs empty: the demo passes `registries = null` and there are zero
//! `AgentRegistry` implementations, so the loop body never executes.
//!
//! Rust has no external-registry concept: agent registration lives in the
//! internal lookup table in `duplexagent::agent_registry` (the JNI bridge forwards
//! native registrations there, and `RustA2aExecutor` resolves `agent_id`
//! through it). No rust twin exists (report: AgentRegistryService card —
//! "rust 无外部注册概念…合理缺失/能力等价"). This file is the name-mirror
//! documenting that mapping (1:1 Java file layout, 2026-09-04).

/// Marker documenting that the Java endpoint-ready registration scheduler has
/// no rust twin — rust agent resolution goes through the internal registry.
pub const NO_RUST_REGISTRATION_SCHEDULER: bool = true;
