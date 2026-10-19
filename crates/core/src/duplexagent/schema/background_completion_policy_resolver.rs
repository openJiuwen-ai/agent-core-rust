//! Resolves the [`BackgroundCompletionPolicy`] from a host agent or
//! `ReactRuntimeConfig`.
//!
//! Mirrors Java `BackgroundCompletionPolicyResolver` (1:1 file mirror). Java
//! resolves reflectively (`agent.getClass().getMethod("getRuntimeConfig")`)
//! and falls back to `BackgroundCompletionPolicy.DEFAULT` on null /
//! reflection failure. Rust has no runtime reflection — the host agent is
//! typed (`DuplexReActAgent`), so the resolve chain collapses into direct
//! accessor calls; the Java `resolve(Controller)` / `resolveByAgentId` paths
//! (reflection through `Runner.resourceMgr()` agent lookup) are replaced by
//! the same typed access on the caller's already-resolved agent.

use crate::duplexagent::duplex_react_agent::DuplexReActAgent;
use crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy;
use crate::duplexagent::react::react_runtime_config::ReactRuntimeConfig;

/// Resolve the policy from a `ReactRuntimeConfig` - mirrors Java
/// `resolve(ReactRuntimeConfig)`.
pub fn resolve(config: &ReactRuntimeConfig) -> BackgroundCompletionPolicy {
    config.background_completion_policy().clone()
}

/// Resolve the policy from a host agent (rust replaces the Java
/// `getRuntimeConfig()` reflection with the typed accessor) - mirrors Java
/// `resolve(Object agent)` on a host-agent argument.
pub fn resolve_host_agent(agent: &DuplexReActAgent) -> BackgroundCompletionPolicy {
    resolve(agent.runtime_config())
}

/// Default policy - mirrors Java `BackgroundCompletionPolicy.DEFAULT` fallback
/// (`BackgroundCompletionPolicy::default`).
pub fn resolve_default() -> BackgroundCompletionPolicy {
    BackgroundCompletionPolicy::default()
}
