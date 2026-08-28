//! Session-level stream reference counting — mirrors Java
//! `com.openjiuwen.core.session.SessionStreamRefRegistry`.
//!
//! Tracks active parallel streams and MCP async holds per session so checkpoint
//! save can be deferred until the last reference is released. Used by
//! [`TaskScopedAgentSessionApi`](super::task_scoped_agent_session_api::TaskScopedAgentSessionApi)
//! (`post_run` / `flush_checkpoint_if_idle`) and independently by duplex
//! parallel streaming / MCP async task contexts.

use std::collections::HashMap;
use std::sync::Mutex;

/// Tracks active parallel streams + MCP async holds per session so a
/// checkpoint save can be deferred until the last reference is released.
///
/// Mirrors Java `SessionStreamRefRegistry`. Global (process-wide), keyed by
/// session id. The `clear()` helper is test-only.
pub struct SessionStreamRefRegistry;

static REFS: std::sync::OnceLock<Mutex<HashMap<String, i64>>> = std::sync::OnceLock::new();

fn refs_map() -> &'static Mutex<HashMap<String, i64>> {
    REFS.get_or_init(|| Mutex::new(HashMap::new()))
}

impl SessionStreamRefRegistry {
    /// Acquire (increment) the ref count for a session.
    pub fn acquire(session_id: &str) {
        if let Ok(mut m) = refs_map().lock() {
            *m.entry(session_id.to_string()).or_insert(0) += 1;
        }
    }

    /// Release (decrement); returns remaining refs after, clamped at 0.
    pub fn release(session_id: &str) -> i64 {
        let mut remaining = 0i64;
        if let Ok(mut m) = refs_map().lock() {
            if let Some(count) = m.get_mut(session_id) {
                *count -= 1;
                if *count <= 0 {
                    m.remove(session_id);
                    remaining = 0;
                } else {
                    remaining = *count;
                }
            }
        }
        remaining
    }

    /// Current ref count (0 if none).
    pub fn get_ref_count(session_id: &str) -> i64 {
        refs_map()
            .lock()
            .ok()
            .and_then(|m| m.get(session_id).copied())
            .unwrap_or(0)
    }

    /// Clear all refs — test-only.
    pub fn clear() {
        if let Ok(mut m) = refs_map().lock() {
            m.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ref_registry_acquire_release_balance() {
        SessionStreamRefRegistry::clear();
        SessionStreamRefRegistry::acquire("r1");
        SessionStreamRefRegistry::acquire("r1");
        assert_eq!(SessionStreamRefRegistry::get_ref_count("r1"), 2);
        let rem = SessionStreamRefRegistry::release("r1");
        assert_eq!(rem, 1);
        let rem = SessionStreamRefRegistry::release("r1");
        assert_eq!(rem, 0);
        assert_eq!(SessionStreamRefRegistry::get_ref_count("r1"), 0);
        SessionStreamRefRegistry::clear();
    }

    #[test]
    fn ref_registry_release_underflow_clamps_to_zero() {
        SessionStreamRefRegistry::clear();
        assert_eq!(SessionStreamRefRegistry::release("none"), 0);
        SessionStreamRefRegistry::clear();
    }
}
