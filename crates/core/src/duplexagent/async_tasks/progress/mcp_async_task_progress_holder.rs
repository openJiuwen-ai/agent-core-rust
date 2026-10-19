//! Captures MCP async task progress payloads on the DA delegate session, keyed
//! by `mcp_task_id`, for progress rails. Prefer task-bound payload from routing
//! metadata; this holder is a publish-time side cache for parallel progress
//! rounds. Mirrors Java `McpAsyncTaskProgressHolder`.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use crate::duplexagent::async_tasks::api::McpAsyncTaskProgressPayload;

static BY_MCP_TASK_ID: OnceLock<RwLock<HashMap<String, McpAsyncTaskProgressPayload>>> =
    OnceLock::new();

fn store() -> &'static RwLock<HashMap<String, McpAsyncTaskProgressPayload>> {
    BY_MCP_TASK_ID.get_or_init(|| RwLock::new(HashMap::new()))
}

pub struct McpAsyncTaskProgressHolder {
    _private: (),
}

impl McpAsyncTaskProgressHolder {
    /// Mirror Java `capture`.
    pub fn capture(payload: &McpAsyncTaskProgressPayload) {
        let Some(id) = payload.mcp_task_id() else {
            return;
        };
        // Java `isBlank` — whitespace-only ids are skipped too.
        if id.trim().is_empty() {
            return;
        }
        store()
            .write()
            .unwrap()
            .insert(id.to_string(), payload.clone());
    }

    /// Mirror Java `peek` (non-destructive read).
    pub fn peek(mcp_task_id: &str) -> Option<McpAsyncTaskProgressPayload> {
        if mcp_task_id.trim().is_empty() {
            return None;
        }
        store().read().unwrap().get(mcp_task_id).cloned()
    }

    /// Mirror Java `poll` (destructive read).
    pub fn poll(mcp_task_id: &str) -> Option<McpAsyncTaskProgressPayload> {
        if mcp_task_id.trim().is_empty() {
            return None;
        }
        store().write().unwrap().remove(mcp_task_id)
    }

    /// Mirror Java `clear`.
    pub fn clear(mcp_task_id: &str) {
        if mcp_task_id.trim().is_empty() {
            return;
        }
        store().write().unwrap().remove(mcp_task_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(id: &str) -> McpAsyncTaskProgressPayload {
        McpAsyncTaskProgressPayload::builder()
            .stage("working")
            .mcp_task_id(Some(id.to_string()))
            .build()
            .unwrap()
    }

    fn unique_id(label: &str) -> String {
        static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        format!(
            "{label}-{}",
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        )
    }

    #[test]
    #[serial_test::serial(mcp_progress_holder)]
    fn capture_peek_poll_clear_lifecycle() {
        let id = unique_id("mcp");
        assert!(McpAsyncTaskProgressHolder::peek(&id).is_none());
        McpAsyncTaskProgressHolder::capture(&payload(&id));
        assert!(McpAsyncTaskProgressHolder::peek(&id).is_some());
        let polled = McpAsyncTaskProgressHolder::poll(&id);
        assert!(polled.is_some());
        // poll is destructive
        assert!(McpAsyncTaskProgressHolder::peek(&id).is_none());
        assert!(McpAsyncTaskProgressHolder::poll(&id).is_none());
    }

    #[test]
    #[serial_test::serial(mcp_progress_holder)]
    fn clear_removes_entry() {
        let id = unique_id("clr");
        McpAsyncTaskProgressHolder::capture(&payload(&id));
        McpAsyncTaskProgressHolder::clear(&id);
        assert!(McpAsyncTaskProgressHolder::peek(&id).is_none());
    }

    #[test]
    #[serial_test::serial(mcp_progress_holder)]
    fn blank_id_is_noop() {
        McpAsyncTaskProgressHolder::capture(&payload(""));
        assert!(McpAsyncTaskProgressHolder::peek("").is_none());
        assert!(McpAsyncTaskProgressHolder::poll("").is_none());
        McpAsyncTaskProgressHolder::clear("");
    }
}
