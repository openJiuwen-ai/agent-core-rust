//! Tracks terminal MCP task ids for remote delegation progress so stale
//! `working` notifications can be dropped after `cancelled` / `completed`.
//! Mirrors Java `RemoteDelegationMcpTaskLifecycleRegistry`.
//!
//! Java's `ConcurrentHashMap<String, String>` (key = mcp task id, value =
//! terminal stage; only key existence is ever checked) becomes a process-wide
//! `OnceLock<RwLock<HashMap<String, String>>>`. The value records the terminal
//! stage for diagnostics; `is_terminal` only tests key presence, matching Java.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;

fn registry() -> &'static RwLock<HashMap<String, String>> {
    static R: OnceLock<RwLock<HashMap<String, String>>> = OnceLock::new();
    R.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Record `mcp_task_id` as terminal with the given `stage`. No-op unless both
/// are non-blank and `stage` is a terminal stage. Mirrors Java `markTerminal`.
pub fn mark_terminal(mcp_task_id: &str, stage: &str) {
    if mcp_task_id.trim().is_empty() || stage.trim().is_empty() {
        return;
    }
    if !is_terminal_stage(stage) {
        return;
    }
    let mut map = registry().write().unwrap();
    map.insert(mcp_task_id.to_string(), stage.to_string());
}

/// Whether `mcp_task_id` has reached a terminal stage. Mirrors Java `isTerminal`.
pub fn is_terminal(mcp_task_id: &str) -> bool {
    if mcp_task_id.trim().is_empty() {
        return false;
    }
    registry().read().unwrap().contains_key(mcp_task_id)
}

/// Whether stale `working` notifications for `mcp_task_id` should be dropped.
/// Mirrors Java `shouldSuppressWorking`.
pub fn should_suppress_working(mcp_task_id: &str) -> bool {
    is_terminal(mcp_task_id)
}

/// Forget the terminal marker for `mcp_task_id`. Mirrors Java `clear`.
pub fn clear(mcp_task_id: &str) {
    if mcp_task_id.trim().is_empty() {
        return;
    }
    let mut map = registry().write().unwrap();
    map.remove(mcp_task_id);
}

fn is_terminal_stage(stage: &str) -> bool {
    stage.eq_ignore_ascii_case(RemoteDelegationProgressPayload::STAGE_CANCELLED)
        || stage.eq_ignore_ascii_case(RemoteDelegationProgressPayload::STAGE_COMPLETED)
        || stage.eq_ignore_ascii_case(RemoteDelegationProgressPayload::STAGE_FAILED)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    // Process-wide static state risks cross-test interference; use a unique
    // counter so each test addresses its own mcp task id.
    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn unique_id() -> String {
        format!(
            "lifecycle-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        )
    }

    #[test]
    fn mark_terminal_only_for_terminal_stages() {
        let id = unique_id();
        mark_terminal(&id, "working");
        assert!(!is_terminal(&id));
        mark_terminal(&id, "completed");
        assert!(is_terminal(&id));
        assert!(should_suppress_working(&id));
        clear(&id);
        assert!(!is_terminal(&id));
    }

    #[test]
    fn mark_terminal_case_insensitive() {
        let id = unique_id();
        mark_terminal(&id, "CANCELLED");
        assert!(is_terminal(&id));
        clear(&id);
    }

    #[test]
    fn mark_terminal_ignores_blank() {
        let id = unique_id();
        mark_terminal("", "completed");
        mark_terminal(&id, "");
        mark_terminal("  ", "completed");
        assert!(!is_terminal(""));
        assert!(!is_terminal(&id));
        assert!(!is_terminal("  "));
    }

    #[test]
    fn clear_blank_is_noop() {
        // must not panic
        clear("");
        clear("   ");
    }
}
