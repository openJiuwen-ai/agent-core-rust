//! Mirrors Java `com.openjiuwen.extensions.a2a.server.registry.AgentRegistryService`.
//!
//! Java: registers the published agent card into every configured external
//! `AgentRegistry` when the server endpoint is ready (per-registry error
//! isolation — one failing registry never blocks the others). In the repo the
//! chain runs empty: the demo passes `registries = null` and there are zero
//! `AgentRegistry` implementations, so the loop body never executes.
//!
//! Rust 执行器在请求到达时查询进程内的控制器和 ReAct 注册表，无需调度外部注册任务。

/// Marker documenting that the Java endpoint-ready registration scheduler has
/// no rust twin — rust agent resolution goes through the internal registry.
pub const NO_RUST_REGISTRATION_SCHEDULER: bool = true;
