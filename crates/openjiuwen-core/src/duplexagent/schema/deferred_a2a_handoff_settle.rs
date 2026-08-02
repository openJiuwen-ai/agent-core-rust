//! Deferred A2A handoff settle: process-wide pending slots + a task-local
//! current A2A task id.
//!
//! Mirrors Java `DeferredA2aHandoffSettle`. A deferred handoff lets an A2A
//! handler return a provisional answer while a background delegation
//! completes; the host later settles the deferred slot with the real result.
//!
//! Port mapping:
//! - `ConcurrentHashMap<String, CompletableFuture<Map>>` ->
//!   `RwLock<HashMap<String, watch::Sender<Option<Value>>>>` (a `watch` channel
//!   is multi-consumer and fulfills `complete`/`await` semantics; `await` waits
//!   via `tokio::time::timeout`).
//! - `ThreadLocal<String>` -> `tokio::task_local!` (tokio work-stealing makes
//!   `thread_local!` unsound across `.await` points).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::watch;
use tokio::task_local;

const RESULT_TYPE_DELEGATION_PROGRESS: &str = "delegation_progress";
const _DEFERRED_HANDOFF_TIMEOUT_PROPERTY: &str = "openjiuwen.a2a.deferred-handoff-timeout-seconds";
const DEFERRED_HANDOFF_TIMEOUT_ENV: &str = "OPENJIUWEN_A2A_DEFERRED_HANDOFF_TIMEOUT_SECONDS";
const DEFAULT_DEFERRED_HANDOFF_SETTLE_TIMEOUT_SECONDS: u64 = 600;

task_local! {
    /// Current A2A task id bound for the duration of a handler invoke.
    static CURRENT_A2A_TASK_ID: RefCell<Option<String>>;
}

fn pending(
) -> &'static RwLock<HashMap<String, watch::Sender<Option<Value>>>> {
    static PENDING: OnceLock<RwLock<HashMap<String, watch::Sender<Option<Value>>>>> = OnceLock::new();
    PENDING.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Bind `a2a_task_id` as the current task id for the duration of `future` -
/// mirrors Java `bindA2aTaskId` (set) wrapping a handler scope.
pub async fn bind_a2a_task_id<R, F>(a2a_task_id: Option<String>, future: F) -> R
where
    F: std::future::Future<Output = R>,
{
    CURRENT_A2A_TASK_ID
        .scope(RefCell::new(a2a_task_id), future)
        .await
}

/// Set/replace the current A2A task id from within a [`bind_a2a_task_id`]
/// scope - mirrors Java `bindA2aTaskId` (set).
pub fn set_current_a2a_task_id(a2a_task_id: Option<String>) {
    let _ = CURRENT_A2A_TASK_ID.try_with(|cell| *cell.borrow_mut() = a2a_task_id);
}

/// Clear the current A2A task id - mirrors Java `clearA2aTaskId`.
pub fn clear_current_a2a_task_id() {
    set_current_a2a_task_id(None);
}

/// Current A2A task id, or `None` outside a bound scope - mirrors Java
/// `currentA2aTaskId`.
pub fn current_a2a_task_id() -> Option<String> {
    CURRENT_A2A_TASK_ID
        .try_with(|cell| cell.borrow().clone())
        .ok()
        .flatten()
}

/// Register a pending slot for `a2a_task_id` (idempotent) and return a
/// receiver that resolves on [`complete`] - mirrors Java `register`.
///
/// A blank id returns an already-resolved receiver carrying an empty object
/// (mirrors `CompletableFuture.completedFuture(Map.of())`).
pub fn register(a2a_task_id: &str) -> watch::Receiver<Option<Value>> {
    if a2a_task_id.trim().is_empty() {
        let (_tx, rx) = watch::channel(Some(serde_json::json!({})));
        return rx;
    }
    let mut map = pending().write().unwrap();
    let tx = map
        .entry(a2a_task_id.to_string())
        .or_insert_with(|| watch::channel(None).0);
    tx.subscribe()
}

/// Whether a pending slot exists for `a2a_task_id`.
pub fn has_pending(a2a_task_id: &str) -> bool {
    !a2a_task_id.trim().is_empty() && pending().read().unwrap().contains_key(a2a_task_id)
}

/// Fulfill a pending slot with `result`. Does NOT remove the slot (removal
/// happens in [`await_result`]) - mirrors Java `complete`.
pub fn complete(a2a_task_id: &str, result: Option<Value>) -> bool {
    if a2a_task_id.trim().is_empty() {
        return false;
    }
    let map = pending().read().unwrap();
    if let Some(tx) = map.get(a2a_task_id) {
        let payload = result.unwrap_or_else(|| serde_json::json!({}));
        let _ = tx.send(Some(payload));
        true
    } else {
        log::warn!(
            "[DeferredA2aHandoffSettle] no pending slot for a2aTaskId={}",
            a2a_task_id
        );
        false
    }
}

/// Fail a pending slot: completes it with a synthetic `answer` payload
/// describing the failure - mirrors Java `fail`.
pub fn fail(a2a_task_id: &str, error: Option<&str>) {
    if a2a_task_id.trim().is_empty() {
        return;
    }
    let message = error
        .filter(|m| !m.trim().is_empty())
        .map(|m| m.to_string())
        .unwrap_or_else(|| "deferred U*d settle failed".to_string());
    let payload = serde_json::json!({
        "result_type": "answer",
        "output": format!("后台委派收尾失败：{}", message),
        "error": true
    });
    complete(a2a_task_id, Some(payload));
}

/// Await a pending slot's result up to `timeout`, then remove the slot -
/// mirrors Java `await`. Returns `None` on absent slot or timeout.
pub async fn await_result(a2a_task_id: &str, timeout: Duration) -> Option<Value> {
    if a2a_task_id.trim().is_empty() {
        return None;
    }
    let rx = {
        let map = pending().read().unwrap();
        map.get(a2a_task_id)?.subscribe()
    };
    let outcome = tokio::time::timeout(timeout, async move {
        let mut rx = rx;
        loop {
            if let Some(v) = rx.borrow().clone() {
                return Some(v);
            }
            if rx.changed().await.is_err() {
                return None;
            }
        }
    })
    .await;
    // removal mirrors java's conditional remove (simplified to unconditional)
    pending().write().unwrap().remove(a2a_task_id);
    match outcome {
        Ok(v) => v,
        Err(_) => {
            log::warn!(
                "[DeferredA2aHandoffSettle] await timed out for a2aTaskId={}",
                a2a_task_id
            );
            None
        }
    }
}

/// Clear all pending slots (mirrors Java `clearAll`; the task-local is cleared
/// by exiting the [`bind_a2a_task_id`] scope).
pub fn clear_all() {
    pending().write().unwrap().clear();
}

/// Whether a result-type value denotes delegation progress - mirrors Java
/// `isDelegationProgressType` (case-insensitive, trimmed).
pub fn is_delegation_progress_type(result_type: Option<&Value>) -> bool {
    result_type
        .and_then(|v| v.as_str())
        .map(|s| s.trim().eq_ignore_ascii_case(RESULT_TYPE_DELEGATION_PROGRESS))
        .unwrap_or(false)
}

/// Resolve the deferred-handoff settle timeout (seconds) from the env
/// override, defaulting to 600 - mirrors Java
/// `resolveDeferredHandoffTimeoutSeconds`.
pub fn resolve_deferred_handoff_timeout_seconds() -> u64 {
    std::env::var(DEFERRED_HANDOFF_TIMEOUT_ENV)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_DEFERRED_HANDOFF_SETTLE_TIMEOUT_SECONDS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn register_complete_await_round_trip() {
        let _rx = register("task-A");
        assert!(has_pending("task-A"));
        // complete before await: the watch slot retains the value, so the
        // awaiter resolves immediately on subscribe (no race).
        complete("task-A", Some(serde_json::json!({"output": "done"})));
        let v = await_result("task-A", Duration::from_millis(500)).await;
        assert_eq!(v.unwrap()["output"], "done");
        assert!(!has_pending("task-A")); // removed after await
    }

    #[tokio::test]
    async fn register_concurrent_complete_resolves_awaiter() {
        let _rx = register("task-B");
        let awaiter = tokio::spawn(async {
            await_result("task-B", Duration::from_secs(2)).await
        });
        // yield so the awaiter can subscribe before we complete
        tokio::task::yield_now().await;
        tokio::task::yield_now().await;
        complete("task-B", Some(serde_json::json!({"output": "ok"})));
        let v = awaiter.await.unwrap();
        assert_eq!(v.unwrap()["output"], "ok");
    }

    #[tokio::test]
    async fn await_absent_returns_none() {
        let v = await_result("nope", Duration::from_millis(50)).await;
        assert!(v.is_none());
    }

    #[tokio::test]
    async fn await_timeout_returns_none_and_removes() {
        let _rx = register("task-T");
        let v = await_result("task-T", Duration::from_millis(50)).await;
        assert!(v.is_none());
        assert!(!has_pending("task-T"));
    }

    #[tokio::test]
    async fn task_local_bind_and_read() {
        assert!(current_a2a_task_id().is_none());
        let id = bind_a2a_task_id(Some("a2a-1".into()), async {
            assert_eq!(current_a2a_task_id().as_deref(), Some("a2a-1"));
            set_current_a2a_task_id(Some("a2a-2".into()));
            assert_eq!(current_a2a_task_id().as_deref(), Some("a2a-2"));
            clear_current_a2a_task_id();
            assert!(current_a2a_task_id().is_none());
            42
        })
        .await;
        assert_eq!(id, 42);
        assert!(current_a2a_task_id().is_none());
    }

    #[test]
    fn delegation_progress_type_check() {
        assert!(is_delegation_progress_type(Some(&serde_json::json!("delegation_progress"))));
        assert!(is_delegation_progress_type(Some(&serde_json::json!("  Delegation_Progress  "))));
        assert!(!is_delegation_progress_type(Some(&serde_json::json!("answer"))));
        assert!(!is_delegation_progress_type(None));
    }
}
