//! In-memory stash for concurrent-plan [`LlmPendingResult`] keyed by react
//! `task_id`.
//!
//! Java puts `LlmPendingResult` in `Task.inputs` when the task never leaves the
//! JVM. Rust/JNI paths serialize tasks through [`AsyncTaskManager`], so the
//! typed pending object cannot round-trip in `task.inputs`. The routing handler
//! stores the live [`LlmPendingResult`] here at `create_react_task` time;
//! [`ReActTaskExecutor`] consumes it and calls
//! [`ReactLoop::run_from_pending`](crate::duplexagent::react::ReactLoop::run_from_pending)
//! instead of re-invoking the model.

use std::collections::HashMap;
use std::sync::OnceLock;

use tokio::sync::Mutex;

use super::llm_pending_result::LlmPendingResult;

fn registry() -> &'static Mutex<HashMap<String, LlmPendingResult>> {
    static REG: OnceLock<Mutex<HashMap<String, LlmPendingResult>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Stash a concurrent-plan result until the react executor runs this task.
pub async fn store(task_id: impl Into<String>, pending: LlmPendingResult) {
    registry()
        .lock()
        .await
        .insert(task_id.into(), pending);
}

/// Whether a pending result is waiting for this task (used by JNI composite
/// executor to prefer the native rust react path).
pub async fn contains(task_id: &str) -> bool {
    registry().lock().await.contains_key(task_id)
}

/// Remove and return the stashed pending result for `task_id`, if any.
pub async fn take(task_id: &str) -> Option<LlmPendingResult> {
    registry().lock().await.remove(task_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_engine::context::ModelContext;
    use crate::controller::schema::event::Event;
    use crate::foundation::llm::{AssistantMessage, UserMessage};

    fn sample_pending() -> LlmPendingResult {
        LlmPendingResult::new(
            AssistantMessage::new("plan"),
            UserMessage::new("hi"),
            ModelContext::new("s1", 200),
            Event::new(crate::controller::schema::event::EventType::Input),
        )
    }

    #[tokio::test]
    async fn store_take_round_trip() {
        let id = format!("task-{}", uuid::Uuid::new_v4());
        store(&id, sample_pending()).await;
        assert!(contains(&id).await);
        assert!(take(&id).await.is_some());
        assert!(!contains(&id).await);
        assert!(take(&id).await.is_none());
    }
}
