//! Reads duplex-specific fields from a config when backed by
//! [`DuplexControllerConfig`]. Mirrors Java `DuplexControllerConfigSupport`.
//!
//! Java's `asDuplex(ControllerConfig)` uses `instanceof` to downcast; Rust
//! structs have no runtime polymorphism, so callers pass
//! `Option<&DuplexControllerConfig>` directly (`None` == "not a duplex config",
//! preserving the Java `null`-return semantics). The `as_duplex` helper itself
//! is therefore a no-op identity kept only for call-site familiarity.

use super::duplex_controller_config::DuplexControllerConfig;

/// Identity "downcast" - in Rust the caller already holds the typed config (or
/// `None`). Mirrors Java `asDuplex` for API parity.
pub fn as_duplex(config: Option<&DuplexControllerConfig>) -> Option<&DuplexControllerConfig> {
    config
}

pub fn is_parallel_coordination_enabled(config: Option<&DuplexControllerConfig>) -> bool {
    config
        .map(|c| c.enable_parallel_coordination)
        .unwrap_or(false)
}

pub fn is_parallel_session_queries_enabled(config: Option<&DuplexControllerConfig>) -> bool {
    config
        .map(|c| c.allow_parallel_session_queries)
        .unwrap_or(false)
}

pub fn is_immediate_matcher_tool_dispatch_enabled(config: Option<&DuplexControllerConfig>) -> bool {
    config
        .map(|c| c.enable_immediate_matcher_tool_dispatch)
        .unwrap_or(false)
}

/// When true, the shared session buffer (`default_context_id`) is wrapped with
/// a session-locked model context - mirrors Java
/// `isSessionSharedBufferLockEnabled` (== parallel session queries).
pub fn is_session_shared_buffer_lock_enabled(config: Option<&DuplexControllerConfig>) -> bool {
    is_parallel_session_queries_enabled(config)
}

pub fn is_session_ua_atomicity_enabled(config: Option<&DuplexControllerConfig>) -> bool {
    config
        .map(|c| c.enable_session_ua_atomicity)
        .unwrap_or(false)
}

pub fn is_in_flight_delegation_placeholder_enabled(
    config: Option<&DuplexControllerConfig>,
) -> bool {
    config
        .map(|c| c.enable_in_flight_delegation_placeholder)
        .unwrap_or(false)
}

pub fn is_background_completion_event_enabled(config: Option<&DuplexControllerConfig>) -> bool {
    config
        .map(|c| c.enable_background_completion_event)
        .unwrap_or(false)
}

/// Resolve the default task type, falling back to `"default_task_type"` when
/// absent/blank - mirrors Java `resolveDefaultTaskType`.
pub fn resolve_default_task_type(config: Option<&DuplexControllerConfig>) -> String {
    config
        .map(|c| c.default_task_type().to_string())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DuplexControllerConfig::fallback_default_task_type().to_string())
}

/// Whether parallel session queries are allowed; `None` (non-duplex config)
/// defaults to `true` - mirrors Java `isAllowParallelSessionQueries`
/// (`duplex == null || duplex.isAllowParallelSessionQueries()`).
pub fn is_allow_parallel_session_queries(config: Option<&DuplexControllerConfig>) -> bool {
    config
        .map(|c| c.allow_parallel_session_queries)
        .unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn none_falls_back_to_defaults() {
        assert!(!is_parallel_coordination_enabled(None));
        assert!(!is_session_ua_atomicity_enabled(None));
        assert!(is_allow_parallel_session_queries(None)); // null -> true
        assert!(!is_parallel_session_queries_enabled(None)); // null -> false
        assert_eq!(resolve_default_task_type(None), "default_task_type");
    }

    #[test]
    fn some_reads_fields() {
        let mut c = DuplexControllerConfig::default();
        c.enable_parallel_coordination = true;
        c.set_default_task_type("dt").unwrap();
        let opt = Some(&c);
        assert!(is_parallel_coordination_enabled(opt));
        assert_eq!(resolve_default_task_type(opt), "dt");
    }
}
