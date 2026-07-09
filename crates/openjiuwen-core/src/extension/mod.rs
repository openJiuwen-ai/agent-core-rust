//! Extension protocols layered on top of the core agent framework.
//!
//! Mirrors the Python `openjiuwen.extensions` namespace. Capabilities here are
//! cross-cutting protocol clients/servers (A2A, …) that the ReAct loop consumes
//! as tools or that expose an agent as a protocol endpoint. Each sub-module is
//! self-contained: a trait + config + factory in core, wrapped by PyO3 / JNI
//! bindings in the binding crates (same pattern as `foundation::tool::mcp`).

pub mod a2a;
pub mod store;
