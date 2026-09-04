//! In-memory registry of MCP tasks waiting for `input_resp` from an LLM
//! continuation round. Keyed by `correlationId`; consulted by `McpInputRespRail`
//! and `McpAsyncTaskRunner` (both not yet ported). Mirrors Java
//! `com.openjiuwen.core.duplexagent.async.input.McpPendingInputRegistry`.
//!
//! Concurrency mapping: java `ConcurrentHashMap` -> `RwLock<HashMap<String,
//! Arc<PendingMcpInput>>>`; java `volatile boolean completed` / `volatile Map
//! completedContent` -> `AtomicBool` / `Mutex<Option<Value>>` (interior
//! mutability so a cloned `Arc<PendingMcpInput>` shares the live entry, matching
//! java returning the shared object). Java `CompletableFuture<Map>` ->
//! `tokio::sync::watch::Sender<Option<Value>>`: `complete` sends `Some(content)`,
//! `isDone` is `borrow().is_some()`, and an awaiter `subscribe()`s then waits for
//! `Some`. TTL eviction is lazy (runs at the start of the read methods, mirroring
//! java `evictExpired()`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::watch;

use crate::foundation::tool::mcp::task::mcp_elicit_support::ElicitFormRequest;
use crate::foundation::tool::mcp::task::DEFAULT_TASK_TTL_MS;

/// Process-wide singleton registry instance. Mirrors Java `INSTANCE`.
static INSTANCE: OnceLock<McpPendingInputRegistry> = OnceLock::new();

/// In-memory registry of MCP tasks waiting for `input_resp`. Mirrors Java
/// `McpPendingInputRegistry` (final class with a private ctor + `getInstance`).
pub struct McpPendingInputRegistry {
    ttl_ms: u64,
    by_correlation: RwLock<HashMap<String, Arc<PendingMcpInput>>>,
}

impl McpPendingInputRegistry {
    /// Mirrors Java `getInstance()` - the process-wide singleton (TTL =
    /// [`DEFAULT_TASK_TTL_MS`]).
    pub fn instance() -> &'static McpPendingInputRegistry {
        INSTANCE.get_or_init(|| McpPendingInputRegistry {
            ttl_ms: DEFAULT_TASK_TTL_MS,
            by_correlation: RwLock::new(HashMap::new()),
        })
    }

    /// Visible for unit tests. Mirrors Java `createForTest(long ttlMs)`.
    pub fn create_for_test(ttl_ms: u64) -> Self {
        McpPendingInputRegistry {
            ttl_ms,
            by_correlation: RwLock::new(HashMap::new()),
        }
    }

    /// Mirrors Java `register(PendingMcpInput)`. No-op only when `correlation_id`
    /// is absent (`None`); blank strings are registered like Java `""`.
    pub fn register(&self, pending: PendingMcpInput) {
        self.evict_expired();
        let correlation_id = pending.correlation_id.clone();
        let mcp_task_id = pending.mcp_task_id.clone();
        let session_id = pending.session_id.clone();
        self.by_correlation
            .write()
            .unwrap()
            .insert(correlation_id.clone(), Arc::new(pending));
        log::debug!(
            "[MCP-PENDING] register correlationId={}, taskId={}, sessionId={}",
            correlation_id,
            mcp_task_id,
            session_id
        );
    }

    /// Mirrors Java `findByCorrelation(String)`.
    pub fn find_by_correlation(&self, correlation_id: &str) -> Option<Arc<PendingMcpInput>> {
        self.evict_expired();
        self.by_correlation
            .read()
            .unwrap()
            .get(correlation_id)
            .cloned()
    }

    /// Mirrors Java `findByMcpTaskId(String)` - the first non-completed entry
    /// matching `mcp_task_id`. A blank `mcp_task_id` matches nothing (java
    /// `mcpTaskId != null` guard collapses to a blank check).
    pub fn find_by_mcp_task_id(&self, mcp_task_id: &str) -> Option<Arc<PendingMcpInput>> {
        self.evict_expired();
        if mcp_task_id.is_empty() {
            return None;
        }
        self.by_correlation
            .read()
            .unwrap()
            .values()
            .find(|p| mcp_task_id == p.mcp_task_id.as_str() && !p.completed.load(Ordering::Acquire))
            .cloned()
    }

    /// Mirrors Java `hasWaitingForSession(String)`. A blank `session_id` returns
    /// false (java `sessionId == null` guard collapses to a blank check).
    pub fn has_waiting_for_session(&self, session_id: &str) -> bool {
        if session_id.is_empty() {
            return false;
        }
        self.evict_expired();
        self.by_correlation
            .read()
            .unwrap()
            .values()
            .any(|p| session_id == p.session_id.as_str() && !p.completed.load(Ordering::Acquire))
    }

    /// Mirrors Java `findOpenBySessionId(String)` - the first non-completed
    /// entry for `session_id`.
    pub fn find_open_by_session_id(&self, session_id: &str) -> Option<Arc<PendingMcpInput>> {
        if session_id.is_empty() {
            return None;
        }
        self.evict_expired();
        self.by_correlation
            .read()
            .unwrap()
            .values()
            .find(|p| session_id == p.session_id.as_str() && !p.completed.load(Ordering::Acquire))
            .cloned()
    }

    /// Mirrors Java `listOpenBySessionId(String)` - every non-completed entry
    /// for `session_id`. Used by the Path C rail to reject the 0-open and
    /// >1-open cases, matching `McpInputRespRail.routeSubmitMcpInputResp`.
    pub fn list_open_by_session_id(&self, session_id: &str) -> Vec<Arc<PendingMcpInput>> {
        if session_id.is_empty() {
            return Vec::new();
        }
        self.evict_expired();
        self.by_correlation
            .read()
            .unwrap()
            .values()
            .filter(|p| session_id == p.session_id.as_str() && !p.completed.load(Ordering::Acquire))
            .cloned()
            .collect()
    }

    /// Mark a pending entry completed and resolve its response signal with
    /// `content`. Mirrors Java `complete(String, Map)`. Returns `true` when a
    /// waiting entry was found and completed.
    ///
    /// Faithful to java's `volatile` check-then-set (non-atomic); the
    /// `response_signal.send` is idempotent in effect because the `completed`
    /// flag gates a single resolution (java's `CompletableFuture.complete` is
    /// likewise idempotent).
    pub fn complete(&self, correlation_id: &str, content: Value) -> bool {
        let pending = match self
            .by_correlation
            .read()
            .unwrap()
            .get(correlation_id)
            .cloned()
        {
            Some(p) => p,
            None => return false,
        };
        if pending.completed.load(Ordering::Acquire) {
            return false;
        }
        let safe_content = safe_content(content);
        let keys = content_keys(&safe_content);
        pending.mark_completed(safe_content.clone());
        pending.response_resolved.store(true, Ordering::Release);
        let _ = pending.response_signal.send(Some(safe_content));
        log::info!(
            "[MCP-PENDING] complete correlationId={}, taskId={}, keys={}",
            correlation_id,
            pending.mcp_task_id,
            keys
        );
        true
    }

    /// Mirrors Java `getCompletedContent(String)` - the completed content, or
    /// `None` when the entry is absent or not yet completed.
    pub fn get_completed_content(&self, correlation_id: &str) -> Option<Value> {
        match self
            .by_correlation
            .read()
            .unwrap()
            .get(correlation_id)
            .cloned()
        {
            Some(p) if p.completed.load(Ordering::Acquire) => p.completed_content(),
            _ => None,
        }
    }

    /// Mirrors Java `remove(String)` — no-op when `correlation_id` is `None`
    /// (java `correlationId == null`).
    pub fn remove(&self, correlation_id: Option<&str>) {
        if let Some(id) = correlation_id {
            self.by_correlation.write().unwrap().remove(id);
        }
    }

    /// Remove all pending rows for `mcp_task_id` after local failure/cancel so
    /// delegate resume hints and `input_resp` routing stop targeting a dead task.
    /// Mirrors Java `discardByMcpTaskId(String)`.
    pub fn discard_by_mcp_task_id(&self, mcp_task_id: &str) {
        if mcp_task_id.is_empty() {
            return;
        }
        self.evict_expired();
        for pending in self.by_correlation.read().unwrap().values() {
            if mcp_task_id == pending.mcp_task_id.as_str() && !pending.is_response_done() {
                pending.response_resolved.store(true, Ordering::Release);
                let _ = pending.response_signal.send(Some(empty_content()));
            }
        }
        let mut removed = 0usize;
        self.by_correlation.write().unwrap().retain(|_, pending| {
            if mcp_task_id == pending.mcp_task_id.as_str() {
                removed += 1;
                false
            } else {
                true
            }
        });
        if removed > 0 {
            log::info!(
                "[MCP-PENDING] discardByMcpTaskId taskId={}, removed={}",
                mcp_task_id,
                removed
            );
        }
    }

    /// Unblock any pending `input_resp` wait for `mcp_task_id` when the server
    /// has moved the task to a terminal state (e.g. `cancelled`). Mirrors Java
    /// `releaseByMcpTaskId(String)`. The java `mcpTaskId != null` guard collapses.
    pub fn release_by_mcp_task_id(&self, mcp_task_id: &str) {
        self.evict_expired();
        let to_release: Vec<Arc<PendingMcpInput>> = self
            .by_correlation
            .read()
            .unwrap()
            .values()
            .filter(|p| {
                mcp_task_id == p.mcp_task_id.as_str() && !p.completed.load(Ordering::Acquire)
            })
            .cloned()
            .collect();
        for pending in to_release {
            pending.mark_completed(empty_content());
            // java `if (!responseFuture().isDone()) responseFuture().complete(...)`:
            // the swap makes the isDone guard idempotent (only the first
            // resolution sends).
            if !pending.response_resolved.swap(true, Ordering::AcqRel) {
                let _ = pending.response_signal.send(Some(empty_content()));
            }
            log::info!(
                "[MCP-PENDING] releaseByMcpTaskId taskId={}, correlationId={}",
                mcp_task_id,
                pending.correlation_id
            );
        }
    }

    /// Clears all entries - test only. Mirrors Java `clearForTests()`.
    pub fn clear_for_tests(&self) {
        self.by_correlation.write().unwrap().clear();
    }

    /// Mirrors Java `evictExpired()` - lazily drop entries older than `ttl_ms`.
    /// No-op when `ttl_ms == 0` (java `ttlMs <= 0`).
    fn evict_expired(&self) {
        if self.ttl_ms == 0 {
            return;
        }
        let ttl = Duration::from_millis(self.ttl_ms);
        self.by_correlation
            .write()
            .unwrap()
            .retain(|_, p| p.created_at.elapsed() <= ttl);
    }
}

/// A pending MCP task awaiting `input_resp`. Mirrors Java
/// `McpPendingInputRegistry.PendingMcpInput` (static final inner class).
pub struct PendingMcpInput {
    correlation_id: String,
    mcp_task_id: String,
    session_id: String,
    originating_tool_name: String,
    input_request_key: String,
    elicit: ElicitFormRequest,
    response_signal: watch::Sender<Option<Value>>,
    /// Whether the response signal has been resolved (java
    /// `responseFuture().isDone()`). Tracked separately from `completed` (which
    /// mirrors java's `completed` boolean) and from the watch value: a
    /// `watch::Sender::send` with no receiver returns `Err` and stores nothing,
    /// so the isDone state must not depend on the watch holding `Some`.
    response_resolved: AtomicBool,
    created_at: Instant,
    completed: AtomicBool,
    completed_content: Mutex<Option<Value>>,
}

impl PendingMcpInput {
    /// Mirrors the Java ctor. `response_signal` is the `CompletableFuture<Map>`
    /// equivalent (`tokio::sync::watch::Sender<Option<Value>>`); `None`
    /// collapses the java `null -> new CompletableFuture<>()` default (a fresh
    /// unawaited signal).
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        correlation_id: impl Into<String>,
        mcp_task_id: impl Into<String>,
        session_id: impl Into<String>,
        originating_tool_name: impl Into<String>,
        input_request_key: impl Into<String>,
        elicit: ElicitFormRequest,
        response_signal: Option<watch::Sender<Option<Value>>>,
    ) -> Self {
        let response_signal = response_signal.unwrap_or_else(|| watch::channel(None).0);
        PendingMcpInput {
            correlation_id: correlation_id.into(),
            mcp_task_id: mcp_task_id.into(),
            session_id: session_id.into(),
            originating_tool_name: originating_tool_name.into(),
            input_request_key: input_request_key.into(),
            elicit,
            response_signal,
            response_resolved: AtomicBool::new(false),
            created_at: Instant::now(),
            completed: AtomicBool::new(false),
            completed_content: Mutex::new(None),
        }
    }

    pub fn correlation_id(&self) -> &str {
        &self.correlation_id
    }

    pub fn mcp_task_id(&self) -> &str {
        &self.mcp_task_id
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn originating_tool_name(&self) -> &str {
        &self.originating_tool_name
    }

    pub fn input_request_key(&self) -> &str {
        &self.input_request_key
    }

    pub fn elicit(&self) -> &ElicitFormRequest {
        &self.elicit
    }

    /// The completable response signal (java `responseFuture()`). Awaiters
    /// `subscribe()` then wait for `Some(content)`.
    pub fn response_signal(&self) -> &watch::Sender<Option<Value>> {
        &self.response_signal
    }

    pub fn created_at(&self) -> &Instant {
        &self.created_at
    }

    /// Mirrors Java `completed()`.
    pub fn completed(&self) -> bool {
        self.completed.load(Ordering::Acquire)
    }

    /// Mirrors Java `completedContent()` (nullable `Map` -> `Option<Value>`).
    pub fn completed_content(&self) -> Option<Value> {
        self.completed_content.lock().unwrap().clone()
    }

    /// Mirrors Java package-private `markCompleted(Map)`.
    pub fn mark_completed(&self, content: Value) {
        self.completed.store(true, Ordering::Release);
        *self.completed_content.lock().unwrap() = Some(content);
    }

    /// Mirrors Java `responseFuture().isDone()`.
    pub fn is_response_done(&self) -> bool {
        self.response_resolved.load(Ordering::Acquire)
    }
}

/// Empty content map (java `Map.of()`).
fn empty_content() -> Value {
    Value::Object(serde_json::Map::new())
}

/// Mirrors Java `content != null ? content : Map.of()`.
fn safe_content(content: Value) -> Value {
    if content.is_null() {
        empty_content()
    } else {
        content
    }
}

/// Comma-joined keys of an object content (java `safeContent.keySet()`); for
/// non-object content, a placeholder.
fn content_keys(content: &Value) -> String {
    match content {
        Value::Object(m) => m.keys().cloned().collect::<Vec<_>>().join(","),
        _ => String::from("<non-object>"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundation::tool::mcp::task::mcp_elicit_support::form_request;
    use serde_json::json;
    use std::thread;

    /// Fresh registry with eviction disabled (ttl = 0) for isolated tests.
    fn registry() -> McpPendingInputRegistry {
        McpPendingInputRegistry::create_for_test(0)
    }

    fn pending(correlation: &str, task: &str, session: &str) -> PendingMcpInput {
        PendingMcpInput::new(
            correlation,
            task,
            session,
            "uiagent_action",
            "input_key",
            form_request("please answer", Value::Null),
            None,
        )
    }

    #[test]
    fn register_and_find_by_correlation() {
        let reg = registry();
        reg.register(pending("c1", "t1", "s1"));
        let found = reg.find_by_correlation("c1").expect("entry present");
        assert_eq!(found.mcp_task_id(), "t1");
        assert_eq!(found.session_id(), "s1");
        assert_eq!(found.input_request_key(), "input_key");
        assert_eq!(found.elicit().message, "please answer");
        assert!(!found.completed());
        assert!(reg.find_by_correlation("missing").is_none());
    }

    #[test]
    fn register_blank_correlation_is_allowed() {
        let reg = registry();
        reg.register(pending("", "t1", "s1"));
        assert!(reg.find_by_correlation("").is_some());
    }

    #[test]
    fn complete_resolves_and_returns_true() {
        let reg = registry();
        reg.register(pending("c1", "t1", "s1"));
        let ok = reg.complete("c1", json!({"answer": "42"}));
        assert!(ok);
        let found = reg.find_by_correlation("c1").expect("entry present");
        assert!(found.completed());
        assert!(found.is_response_done());
        assert_eq!(found.completed_content(), Some(json!({"answer": "42"})));
        assert_eq!(
            reg.get_completed_content("c1"),
            Some(json!({"answer": "42"}))
        );
    }

    #[test]
    fn complete_twice_second_returns_false() {
        let reg = registry();
        reg.register(pending("c1", "t1", "s1"));
        assert!(reg.complete("c1", json!({"answer": "1"})));
        // Second complete is a no-op (already completed).
        assert!(!reg.complete("c1", json!({"answer": "2"})));
        // First content wins.
        assert_eq!(
            reg.get_completed_content("c1"),
            Some(json!({"answer": "1"}))
        );
    }

    #[test]
    fn complete_unknown_correlation_returns_false() {
        let reg = registry();
        assert!(!reg.complete("missing", json!({})));
    }

    #[test]
    fn complete_null_content_becomes_empty_object() {
        let reg = registry();
        reg.register(pending("c1", "t1", "s1"));
        assert!(reg.complete("c1", Value::Null));
        assert_eq!(reg.get_completed_content("c1"), Some(json!({})));
    }

    #[test]
    fn find_by_mcp_task_id_skips_completed() {
        let reg = registry();
        reg.register(pending("c1", "t-shared", "s1"));
        reg.register(pending("c2", "t-shared", "s2"));
        // First match is non-completed.
        assert!(reg.find_by_mcp_task_id("t-shared").is_some());
        // Complete c1; the remaining open entry is c2.
        assert!(reg.complete("c1", json!({})));
        let open = reg.find_by_mcp_task_id("t-shared").expect("open entry");
        assert_eq!(open.correlation_id(), "c2");
        // Complete c2 too -> none open.
        assert!(reg.complete("c2", json!({})));
        assert!(reg.find_by_mcp_task_id("t-shared").is_none());
        assert!(reg.find_by_mcp_task_id("").is_none());
    }

    #[test]
    fn has_waiting_for_session_and_find_open() {
        let reg = registry();
        reg.register(pending("c1", "t1", "s1"));
        assert!(reg.has_waiting_for_session("s1"));
        assert!(reg.find_open_by_session_id("s1").is_some());
        assert!(!reg.has_waiting_for_session("s2"));
        assert!(reg.find_open_by_session_id("s2").is_none());
        assert!(!reg.has_waiting_for_session(""));
        // Completing removes it from the "waiting/open" set.
        assert!(reg.complete("c1", json!({})));
        assert!(!reg.has_waiting_for_session("s1"));
        assert!(reg.find_open_by_session_id("s1").is_none());
    }

    #[test]
    fn release_by_mcp_task_id_completes_and_signals() {
        let reg = registry();
        reg.register(pending("c1", "t1", "s1"));
        reg.register(pending("c2", "t2", "s1"));
        reg.release_by_mcp_task_id("t1");
        let released = reg.find_by_correlation("c1").expect("entry present");
        assert!(released.completed());
        assert!(released.is_response_done());
        assert_eq!(released.completed_content(), Some(empty_content()));
        // Unrelated task untouched.
        let other = reg.find_by_correlation("c2").expect("entry present");
        assert!(!other.completed());
    }

    #[test]
    fn get_completed_content_none_before_complete() {
        let reg = registry();
        reg.register(pending("c1", "t1", "s1"));
        assert!(reg.get_completed_content("c1").is_none());
        assert!(reg.get_completed_content("missing").is_none());
    }

    #[test]
    fn remove_drops_entry() {
        let reg = registry();
        reg.register(pending("c1", "t1", "s1"));
        reg.remove(Some("c1"));
        assert!(reg.find_by_correlation("c1").is_none());
    }

    #[test]
    fn remove_none_is_noop() {
        let reg = registry();
        reg.register(pending("c1", "t1", "s1"));
        reg.remove(None);
        assert!(reg.find_by_correlation("c1").is_some());
    }

    #[test]
    fn eviction_removes_expired_entries() {
        // 10 ms TTL; entries older than that are evicted on the next access.
        let reg = McpPendingInputRegistry::create_for_test(10);
        reg.register(pending("c1", "t1", "s1"));
        // Present immediately (not yet expired).
        assert!(reg.find_by_correlation("c1").is_some());
        thread::sleep(Duration::from_millis(40));
        // Evicted on access.
        assert!(reg.find_by_correlation("c1").is_none());
    }

    #[test]
    fn discard_by_mcp_task_id_removes_rows() {
        let reg = registry();
        reg.register(pending("c1", "t1", "s1"));
        reg.register(pending("c2", "t2", "s1"));
        reg.discard_by_mcp_task_id("t1");
        assert!(reg.find_by_correlation("c1").is_none());
        assert!(reg.find_by_correlation("c2").is_some());
    }

    #[tokio::test]
    async fn complete_signals_subscribed_receiver() {
        // The runner pattern: create the signal, pass the sender into the
        // pending entry, keep the receiver to await.
        let reg = registry();
        let (tx, mut rx) = watch::channel(None);
        let pending_entry = PendingMcpInput::new(
            "c1",
            "t1",
            "s1",
            "uiagent_action",
            "input_key",
            form_request("please answer", Value::Null),
            Some(tx),
        );
        reg.register(pending_entry);
        // Not yet resolved.
        assert!(rx.borrow().is_none());

        // A concurrent awaiter resolves once complete fires.
        let awaiter = tokio::spawn(async move {
            tokio::time::timeout(Duration::from_millis(500), rx.wait_for(|v| v.is_some()))
                .await
                .is_ok()
        });

        // Yield once so the awaiter subscribes before complete fires.
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert!(reg.complete("c1", json!({"answer": "42"})));

        assert!(awaiter.await.expect("awaiter"));
    }
}
