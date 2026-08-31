//! Tracks in-flight A2A server executions by task id so `cancel` can abort
//! the worker — mirrors Java
//! `com.openjiuwen.extensions.a2a.server.A2aTaskExecutionRegistry`.
//!
//! Java maps taskId → worker `Thread` and cancels via `Thread.interrupt()`.
//! Rust maps taskId → the drive task's `AbortHandle` and cancels via
//! `abort()`.
//!
//! The deferred handoff settle registry is deliberately NOT here — it mirrors
//! Java `DeferredA2aHandoffSettle` (a different gold file) and lives in
//! `duplexagent/schema/deferred_a2a_handoff_settle`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use tokio::task::AbortHandle;

/// Wrapper around the worker's [`AbortHandle`]. The `Arc` identity doubles as
/// the "which execution registered this slot" marker for the conditional
/// unregister — Java compares `Thread.currentThread()` on remove.
pub struct RegisteredExecution {
    abort: AbortHandle,
}

fn active() -> &'static Mutex<HashMap<String, Arc<RegisteredExecution>>> {
    static ACTIVE: OnceLock<Mutex<HashMap<String, Arc<RegisteredExecution>>>> = OnceLock::new();
    ACTIVE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Register a worker's abort handle for `task_id`. Returns `None` (and
/// registers nothing) when `task_id` is blank — mirrors Java's guard. The
/// returned `Arc` is the caller's ticket for [`unregister`].
pub fn register(task_id: &str, abort: AbortHandle) -> Option<Arc<RegisteredExecution>> {
    if task_id.trim().is_empty() {
        return None;
    }
    let execution = Arc::new(RegisteredExecution { abort });
    active()
        .lock()
        .unwrap()
        .insert(task_id.to_string(), Arc::clone(&execution));
    log::debug!("[A2A-CANCEL] registered taskId={}", task_id);
    Some(execution)
}

/// Conditional remove — only the execution that registered the slot may
/// remove it (mirrors Java `remove(taskId, Thread.currentThread())`, so a
/// stale worker cannot evict a newer execution of the same task id).
pub fn unregister(task_id: &str, execution: &Arc<RegisteredExecution>) -> bool {
    if task_id.trim().is_empty() {
        return false;
    }
    let mut map = active().lock().unwrap();
    let remove = map
        .get(task_id)
        .map(|current| Arc::ptr_eq(current, execution))
        .unwrap_or(false);
    if remove {
        map.remove(task_id);
        log::debug!("[A2A-CANCEL] unregistered taskId={}", task_id);
    }
    remove
}

/// Abort the worker registered for `task_id` — mirrors Java
/// `Thread.interrupt()`. Returns whether a live entry was found. The slot is
/// left in place for the worker's own [`unregister`], mirroring Java (interrupt
/// does not unregister).
pub fn cancel(task_id: &str) -> bool {
    if task_id.trim().is_empty() {
        return false;
    }
    let Some(execution) = active().lock().unwrap().get(task_id).cloned() else {
        log::info!("[A2A-CANCEL] no active worker for taskId={}", task_id);
        return false;
    };
    execution.abort.abort();
    log::info!("[A2A-CANCEL] aborted worker for taskId={}", task_id);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn blank_task_ids_are_ignored() {
        let worker = tokio::spawn(async {});
        assert!(register("   ", worker.abort_handle()).is_none());
        assert!(!cancel(""));
        assert!(!cancel("  "));
        assert!(!unregister("", &register("t", worker.abort_handle()).unwrap()));
        let _ = worker.await;
    }

    #[tokio::test]
    async fn cancel_aborts_the_registered_worker() {
        let worker = tokio::spawn(async {
            tokio::time::sleep(Duration::from_secs(60)).await;
        });
        let execution = register("t1", worker.abort_handle()).expect("registers");
        assert!(cancel("t1"));
        assert!(worker.await.unwrap_err().is_cancelled());
        // The slot survives the abort until the worker unregisters itself.
        assert!(unregister("t1", &execution));
        assert!(!cancel("t1"));
    }

    #[tokio::test]
    async fn unregister_is_conditional_on_execution_identity() {
        let w1 = tokio::spawn(async {
            tokio::time::sleep(Duration::from_secs(60)).await;
        });
        let e1 = register("t2", w1.abort_handle()).unwrap();
        let w2 = tokio::spawn(async {
            tokio::time::sleep(Duration::from_secs(60)).await;
        });
        // A newer execution of the same task id replaces the slot.
        let e2 = register("t2", w2.abort_handle()).unwrap();
        // The stale execution cannot evict the live slot.
        assert!(!unregister("t2", &e1));
        assert!(cancel("t2"));
        assert!(unregister("t2", &e2));
        w1.abort();
        let _ = w1.await;
        let _ = w2.await;
    }
}
