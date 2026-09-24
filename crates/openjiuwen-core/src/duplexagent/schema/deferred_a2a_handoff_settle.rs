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
/// Java system-property key (`-Dopenjiuwen.a2a.deferred-handoff-timeout-seconds=…`).
/// The property itself is consumed by the JNI Java shell
/// (`DuplexAsyncDelegationHandoff.resolveDeferredHandoffTimeoutSeconds`), which
/// pushes the value into rust via
/// [`set_deferred_handoff_timeout_override`] — core has no JVM property
/// access, so the JNI bridge is the property channel (mirrors the
/// gated-tool release-timeout dual-channel split).
pub const DEFERRED_HANDOFF_TIMEOUT_PROPERTY: &str =
    "openjiuwen.a2a.deferred-handoff-timeout-seconds";
/// Env-var override for non-JVM deployments (upper-snake of the property key).
const DEFERRED_HANDOFF_TIMEOUT_ENV: &str = "OPENJIUWEN_A2A_DEFERRED_HANDOFF_TIMEOUT_SECONDS";
/// Runtime override injected by the JNI bridge from the Java system property.
static TIMEOUT_OVERRIDE: OnceLock<u64> = OnceLock::new();
const DEFAULT_DEFERRED_HANDOFF_SETTLE_TIMEOUT_SECONDS: u64 = 600;

task_local! {
    /// Current A2A task id bound for the duration of a handler invoke.
    static CURRENT_A2A_TASK_ID: RefCell<Option<String>>;
}

fn pending() -> &'static RwLock<HashMap<String, watch::Sender<Option<Value>>>> {
    static PENDING: OnceLock<RwLock<HashMap<String, watch::Sender<Option<Value>>>>> =
        OnceLock::new();
    PENDING.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Host React `task_id` → inbound A2A task id. Needed because the A2A poll
/// loop binds [`CURRENT_A2A_TASK_ID`] on its tokio task while tool rails /
/// JNI callbacks run on the React worker (different task_local); Java keeps
/// one ThreadLocal on the shared worker thread instead.
fn host_bound_a2a() -> &'static RwLock<HashMap<String, String>> {
    static CELL: OnceLock<RwLock<HashMap<String, String>>> = OnceLock::new();
    CELL.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Record / clear the A2A id for a host React task (cross tokio-task + JNI).
pub fn bind_for_host_task(host_task_id: &str, a2a_task_id: Option<&str>) {
    if host_task_id.trim().is_empty() {
        return;
    }
    let mut map = host_bound_a2a().write().unwrap();
    match a2a_task_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(id) => {
            map.insert(host_task_id.to_string(), id.to_string());
        }
        None => {
            map.remove(host_task_id);
        }
    }
}

fn a2a_for_host_task(host_task_id: &str) -> Option<String> {
    if host_task_id.trim().is_empty() {
        return None;
    }
    host_bound_a2a().read().unwrap().get(host_task_id).cloned()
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

/// Set/replace the current A2A task id - mirrors Java `bindA2aTaskId` (set).
///
/// Also records the id under the current React host task id so JNI tool rails
/// (running outside the A2A poll task_local) still resolve
/// [`current_a2a_task_id`].
pub fn set_current_a2a_task_id(a2a_task_id: Option<String>) {
    let _ = CURRENT_A2A_TASK_ID.try_with(|cell| *cell.borrow_mut() = a2a_task_id.clone());
    if let Some(host) = super::react_round_context::current_task_id() {
        bind_for_host_task(&host, a2a_task_id.as_deref());
    }
}

/// Clear the current A2A task id - mirrors Java `clearA2aTaskId`.
pub fn clear_current_a2a_task_id() {
    set_current_a2a_task_id(None);
}

/// Current A2A task id - mirrors Java `currentA2aTaskId`.
///
/// Prefers the A2A-handler task_local, then the host-React-task map (React
/// worker / JNI callback path after barge).
pub fn current_a2a_task_id() -> Option<String> {
    if let Ok(Some(id)) = CURRENT_A2A_TASK_ID.try_with(|cell| cell.borrow().clone()) {
        if !id.trim().is_empty() {
            return Some(id);
        }
    }
    super::react_round_context::current_task_id().and_then(|h| a2a_for_host_task(&h))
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
    if map.contains_key(a2a_task_id) {
        log::info!(
            "[DEFERRED-SETTLE] register reuse pending slot taskId={}",
            a2a_task_id
        );
    } else {
        log::info!(
            "[DEFERRED-SETTLE] register new pending slot taskId={}",
            a2a_task_id
        );
    }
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
        // Java logs the raw Object (`toString`) and counts
        // `String.valueOf(output).length()` — only the `output` key, no
        // `response` fallback; null output counts 0.
        let result_type = match payload.get("result_type") {
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
            None => "null".to_string(),
        };
        let output_len = match payload.get("output") {
            Some(Value::String(s)) => s.len(),
            Some(other) => other.to_string().len(),
            None => 0,
        };
        log::info!(
            "[DEFERRED-SETTLE] complete slot taskId={} resultType={} outputLen={}",
            a2a_task_id,
            result_type,
            output_len
        );
        let _ = tx.send(Some(payload));
        true
    } else {
        log::warn!(
            "No deferred A2A handoff settle pending for taskId={}",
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
    let mut rx = {
        let map = pending().read().unwrap();
        map.get(a2a_task_id)?.subscribe()
    };
    let outcome = tokio::time::timeout(timeout, async {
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
    // Mirrors Java's conditional remove (`PENDING.remove(a2aTaskId, future)`
    // two-arg form): drop the slot only when it still holds the channel this
    // awaiter watched. A concurrent re-register under the same task id (new
    // sender) survives a stale awaiter's completion/timeout — the new slot's
    // channel differs, so the probe subscribe is not the same channel as our
    // `rx` and the slot is left alone.
    {
        let map = pending().read().unwrap();
        let still_ours = map
            .get(a2a_task_id)
            .map(|tx| tx.subscribe().same_channel(&rx))
            .unwrap_or(false);
        drop(map);
        if still_ours {
            pending().write().unwrap().remove(a2a_task_id);
        }
    }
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
    host_bound_a2a().write().unwrap().clear();
}

/// Whether a result-type value denotes delegation progress - mirrors Java
/// `isDelegationProgressType` (case-insensitive, trimmed).
pub fn is_delegation_progress_type(result_type: Option<&Value>) -> bool {
    result_type
        .and_then(|v| v.as_str())
        .map(|s| {
            s.trim()
                .eq_ignore_ascii_case(RESULT_TYPE_DELEGATION_PROGRESS)
        })
        .unwrap_or(false)
}

/// Inject the timeout override from the JNI shell (Java system property
/// `openjiuwen.a2a.deferred-handoff-timeout-seconds`). First call wins —
/// mirrors a property read at class-load time; later property changes are not
/// observed (Java `resolveDeferredHandoffTimeoutSeconds` reads once per call,
/// but rust only sees the value the shell pushed at registration).
pub fn set_deferred_handoff_timeout_override(seconds: u64) {
    let _ = TIMEOUT_OVERRIDE.set(seconds);
}

/// Resolve the deferred-handoff settle timeout (seconds). Precedence mirrors
/// the Java property-then-default chain across the two channels rust can see:
/// JNI-injected override (Java `-D` property) → env override → 600 default.
/// Mirrors Java `resolveDeferredHandoffTimeoutSeconds`.
pub fn resolve_deferred_handoff_timeout_seconds() -> u64 {
    if let Some(seconds) = TIMEOUT_OVERRIDE.get() {
        return *seconds;
    }
    std::env::var(DEFERRED_HANDOFF_TIMEOUT_ENV)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_DEFERRED_HANDOFF_SETTLE_TIMEOUT_SECONDS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[serial_test::serial(duplex_handoff_globals)]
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
    #[serial_test::serial(duplex_handoff_globals)]
    async fn register_concurrent_complete_resolves_awaiter() {
        let _rx = register("task-B");
        let awaiter = tokio::spawn(async { await_result("task-B", Duration::from_secs(2)).await });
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
    #[serial_test::serial(duplex_handoff_globals)]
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
        assert!(is_delegation_progress_type(Some(&serde_json::json!(
            "delegation_progress"
        ))));
        assert!(is_delegation_progress_type(Some(&serde_json::json!(
            "  Delegation_Progress  "
        ))));
        assert!(!is_delegation_progress_type(Some(&serde_json::json!(
            "answer"
        ))));
        assert!(!is_delegation_progress_type(None));
    }

    #[tokio::test]
    #[serial_test::serial(duplex_handoff_globals)]
    async fn host_task_bind_resolves_outside_task_local() {
        // Do not call clear_all() — it wipes the process-wide pending map and
        // races sibling deferred-settle tests under cargo's parallel runner.
        bind_for_host_task("host-bind-test-1", Some("a2a-99"));
        assert!(current_a2a_task_id().is_none());
        crate::duplexagent::schema::react_round_context::bind_task_scope(
            Some("host-bind-test-1".into()),
            async {
                assert_eq!(current_a2a_task_id().as_deref(), Some("a2a-99"));
            },
        )
        .await;
        bind_for_host_task("host-bind-test-1", None);
    }

    /// JNI-injected override wins over env/default (mirrors Java property
    /// channel). Keep LAST: `set_…` is one-shot on a process-wide OnceLock.
    #[test]
    fn jni_override_takes_precedence() {
        set_deferred_handoff_timeout_override(777);
        assert_eq!(resolve_deferred_handoff_timeout_seconds(), 777);
    }
}
