use serde_json::{Map, Value};

/// Lifecycle of a local async tool task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalAsyncToolStatus {
    Started,
    Running,
    Completed,
    Failed,
    Cancelled,
    Late,
    Abandoned,
}

impl LocalAsyncToolStatus {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed | Self::Cancelled | Self::Late | Self::Abandoned
        )
    }
}

/// Stable error codes exposed across the JNI boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalAsyncToolErrorCode {
    InvalidRequest,
    NotFound,
    AlreadyTerminal,
    SessionReleased,
    WindowClosed,
    Timeout,
    Cancelled,
    MergeGroupConflict,
    DuplicateCallId,
    CapacityExceeded,
}

impl LocalAsyncToolErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidRequest => "LAT_INVALID_REQUEST",
            Self::NotFound => "LAT_NOT_FOUND",
            Self::AlreadyTerminal => "LAT_ALREADY_TERMINAL",
            Self::SessionReleased => "LAT_SESSION_RELEASED",
            Self::WindowClosed => "LAT_WINDOW_CLOSED",
            Self::Timeout => "LAT_TIMEOUT",
            Self::Cancelled => "LAT_CANCELLED",
            Self::MergeGroupConflict => "LAT_MERGE_GROUP_CONFLICT",
            Self::DuplicateCallId => "LAT_DUPLICATE_CALL_ID",
            Self::CapacityExceeded => "LAT_CAPACITY_EXCEEDED",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelReason {
    UserBargeIn,
    NewUserTurn,
    SessionRelease,
    Timeout,
    Explicit,
}

#[derive(Debug, Clone)]
pub struct StartAsyncToolRequest {
    pub session_id: String,
    pub agent_id: String,
    pub call_id: String,
    pub tool_name: String,
    pub user_query: Option<String>,
    pub host_task_id: Option<String>,
    pub ua_turn_seq: Option<i64>,
    pub merge_group_id: Option<String>,
    pub deadline_ms: Option<u64>,
    pub payload: Value,
}

impl StartAsyncToolRequest {
    pub fn new(
        session_id: impl Into<String>,
        call_id: impl Into<String>,
        tool_name: impl Into<String>,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            agent_id: "system-local".to_string(),
            call_id: call_id.into(),
            tool_name: tool_name.into(),
            user_query: None,
            host_task_id: None,
            ua_turn_seq: None,
            merge_group_id: None,
            deadline_ms: None,
            payload: Value::Null,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AsyncToolHandle {
    pub task_id: String,
    pub status: LocalAsyncToolStatus,
}

#[derive(Debug, Clone)]
pub struct AsyncToolProgress {
    pub task_id: String,
    pub stage: String,
    pub message: Option<String>,
    pub payload: Value,
    pub seq: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct AsyncToolCompletion {
    pub task_id: String,
    pub result: Value,
    pub result_type: Option<String>,
    pub metadata: Map<String, Value>,
}

impl AsyncToolCompletion {
    pub fn new(task_id: impl Into<String>, result: Value) -> Self {
        Self {
            task_id: task_id.into(),
            result,
            result_type: None,
            metadata: Map::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AsyncToolFailure {
    pub task_id: String,
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

impl AsyncToolFailure {
    pub fn new(task_id: impl Into<String>, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            task_id: task_id.into(),
            code: code.into(),
            message: message.into(),
            retryable: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AsyncToolSnapshot {
    pub task_id: String,
    pub call_id: String,
    pub status: LocalAsyncToolStatus,
    pub merge_group_id: Option<String>,
    pub started_at_ms: i64,
    pub deadline_ms: Option<u64>,
}
