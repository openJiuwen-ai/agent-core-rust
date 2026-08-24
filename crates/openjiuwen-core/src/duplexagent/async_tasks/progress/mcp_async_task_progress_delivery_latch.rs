//! Synchronizes MCP poll threads with DA progress delivery (ReAct + notify) for
//! stages that must complete before the runner blocks (e.g. `input_required`).
//! Mirrors Java `McpAsyncTaskProgressDeliveryLatch` (final class with static
//! methods + a process-wide static map -> unit struct with associated functions
//! + a module-level `OnceLock<RwLock<HashMap>>`, matching
//! `InFlightDelegationRegistry`).
//!
//! Java uses `CountDownLatch(1)` (one `countDown` releases all awaiters); the
//! rust equivalent is a `tokio::sync::watch::channel<bool>` - `complete` sends
//! `true` (releasing any concurrent awaiter that has subscribed), `await_latch`
//! subscribes and waits for `true` with a timeout. As in Java, `complete`
//! removes the latch before signaling, so a `complete` before `await_latch`
//! leaves no latch to find - the later await returns `false` (missing). Java
//! `await` throws `InterruptedException`; rust await is cancellable and returns
//! `bool`.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use tokio::sync::watch;

/// Process-wide latch registry: `delivery_key -> watch sender`. Mirrors java
/// `LATCHES` (`ConcurrentHashMap<String, CountDownLatch>`).
fn latches() -> &'static RwLock<HashMap<String, watch::Sender<bool>>> {
    static L: OnceLock<RwLock<HashMap<String, watch::Sender<bool>>>> = OnceLock::new();
    L.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Mirrors Java `deliveryKey(mcpTaskId, stage)`; a blank/absent `mcp_task_id`
/// collapses to `"?"` (java null guard). `stage` is non-null in rust
/// ([`McpAsyncTaskProgressPayload::stage`] returns `&str`), so the java
/// `stage != null` guard is dropped.
pub fn delivery_key(mcp_task_id: Option<&str>, stage: &str) -> String {
    format!("{}:{}", mcp_task_id.unwrap_or("?"), stage)
}

/// Mirrors Java `register(mcpTaskId, stage)`: install a fresh latch for the
/// delivery key. Java returns the `CountDownLatch`; rust callers resolve the
/// latch by key via [`await_latch`], so nothing is returned.
pub fn register(mcp_task_id: Option<&str>, stage: &str) {
    let key = delivery_key(mcp_task_id, stage);
    let (tx, _rx) = watch::channel(false);
    latches().write().unwrap().insert(key.clone(), tx);
    log::info!("[MCP-TASK-PROGRESS-DA] latch registered key={}", key);
}

/// Mirrors Java `complete(mcpTaskId, stage)`: remove the latch and release it
/// (Java `LATCHES.remove(key)` then `countDown()`). Any concurrent awaiter that
/// has already subscribed is notified; with no subscriber `send` is a no-op
/// (the latch is already gone from the map, so a later [`await_latch`] returns
/// `false` - matching Java's null-`get` path).
pub fn complete(mcp_task_id: Option<&str>, stage: &str) {
    let key = delivery_key(mcp_task_id, stage);
    let tx = latches().write().unwrap().remove(&key);
    if let Some(tx) = tx {
        let _ = tx.send(true);
        log::info!("[MCP-TASK-PROGRESS-DA] latch released key={}", key);
    }
}

/// Mirrors Java `await(mcpTaskId, stage, timeoutMs)`. Returns `true` if the
/// latch was released within the timeout, `false` if it is missing or timed
/// out. Removes the latch afterward only if this exact channel is still
/// registered (java `remove(key, latch)`).
pub async fn await_latch(mcp_task_id: Option<&str>, stage: &str, timeout_ms: u64) -> bool {
    let key = delivery_key(mcp_task_id, stage);
    let tx = latches().read().unwrap().get(&key).cloned();
    let Some(tx) = tx else {
        log::warn!("[MCP-TASK-PROGRESS-DA] latch missing key={}", key);
        return false;
    };
    // Already completed before this await (watch retains the last value).
    if *tx.borrow() {
        return true;
    }
    let mut rx = tx.subscribe();
    let released = tokio::time::timeout(
        std::time::Duration::from_millis(timeout_ms),
        rx.wait_for(|v| *v),
    )
    .await
    .is_ok();
    // Remove only if this exact channel is still registered (java
    // `LATCHES.remove(key, latch)`).
    {
        let mut map = latches().write().unwrap();
        if map.get(&key).map(|v| v.same_channel(&tx)).unwrap_or(false) {
            map.remove(&key);
        }
    }
    if !released {
        log::warn!(
            "[MCP-TASK-PROGRESS-DA] latch timeout key={}, timeoutMs={}",
            key,
            timeout_ms
        );
    }
    released
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn await_blocks_until_complete() {
        let id = "latch-await-blocks";
        register(Some(id), "input_required");
        // complete from a concurrent task after a short delay.
        let idc = id.to_string();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            complete(Some(&idc), "input_required");
        });
        let released = await_latch(Some(id), "input_required", 1000).await;
        assert!(released);
    }

    #[tokio::test]
    async fn await_times_out() {
        let id = "latch-timeout";
        register(Some(id), "input_required");
        let released = await_latch(Some(id), "input_required", 30).await;
        assert!(!released);
    }

    #[tokio::test]
    async fn await_missing_latch_returns_false() {
        let released = await_latch(Some("latch-missing"), "input_required", 30).await;
        assert!(!released);
    }

    #[tokio::test]
    async fn complete_before_await_is_missing() {
        // complete removes the latch; a later await finds it gone (java `get`
        // returns null -> "latch missing" -> false). The normal flow always
        // awaits before complete; this documents the edge behavior.
        let id = "latch-complete-first";
        register(Some(id), "input_required");
        complete(Some(id), "input_required");
        let released = await_latch(Some(id), "input_required", 30).await;
        assert!(!released);
    }

    #[test]
    fn delivery_key_handles_blank_mcp_task_id() {
        assert_eq!(delivery_key(None, "input_required"), "?:input_required");
        assert_eq!(
            delivery_key(Some("t1"), "input_required"),
            "t1:input_required"
        );
    }
}
