use serde_json::Value;

/// Event kind emitted by the local async tool runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalAsyncToolEventType {
    Progress,
    Completed,
    Failed,
    Cancelled,
    Merged,
    Late,
}

#[derive(Debug, Clone)]
pub struct LocalAsyncToolEvent {
    pub event_type: LocalAsyncToolEventType,
    pub task_id: Option<String>,
    pub session_id: String,
    pub merge_group_id: Option<String>,
    pub window_id: Option<String>,
    pub leader_call_id: Option<String>,
    pub payload: Value,
    pub ts_ms: i64,
}

/// Event sink implemented by the JNI/Java bridge. Implementations must not be
/// called while a core lock is held.
pub trait AsyncToolEventSink: Send + Sync {
    fn publish(&self, event: LocalAsyncToolEvent);
}
