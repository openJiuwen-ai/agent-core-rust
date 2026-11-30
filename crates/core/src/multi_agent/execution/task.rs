use serde_json::Value;

/// Lifecycle of an asynchronous team turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamExecutionStatus {
    Accepted,
    Running,
    Completed,
    Failed,
    Cancelled,
    /// Reserved for a late completion accepted under `LatePolicy::Background`.
    Late,
}

impl TeamExecutionStatus {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed | Self::Cancelled | Self::Late
        )
    }
}

/// Stable error codes exposed across the JNI boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamExecutionErrorCode {
    InvalidRequest,
    Busy,
    CapacityExceeded,
    NotFound,
    SessionReleased,
    Cancelled,
    Timeout,
    RunnerError,
}

impl TeamExecutionErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidRequest => "TEAM_INVALID_REQUEST",
            Self::Busy => "TEAM_BUSY",
            Self::CapacityExceeded => "TEAM_CAPACITY_EXCEEDED",
            Self::NotFound => "LAT_TEAM_NOT_FOUND",
            Self::SessionReleased => "LAT_SESSION_RELEASED",
            Self::Cancelled => "TEAM_CANCELLED",
            Self::Timeout => "TEAM_TIMEOUT",
            Self::RunnerError => "TEAM_RUNNER_ERROR",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamCancelReason {
    UserBargeIn,
    NewUserTurn,
    SessionRelease,
    Timeout,
    Explicit,
}

impl TeamCancelReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UserBargeIn => "user_barge_in",
            Self::NewUserTurn => "new_user_turn",
            Self::SessionRelease => "session_release",
            Self::Timeout => "timeout",
            Self::Explicit => "explicit",
        }
    }
}

/// Late-result delivery policy for worker results that arrive after cancel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LatePolicy {
    #[default]
    Drop,
    Background,
}

#[derive(Debug, Clone)]
pub struct TeamStartRequest {
    pub team_id: String,
    pub session_id: String,
    pub supervisor_id: String,
    pub message: Value,
    pub deadline_ms: Option<u64>,
}

impl TeamStartRequest {
    pub fn new(
        team_id: impl Into<String>,
        session_id: impl Into<String>,
        supervisor_id: impl Into<String>,
        message: Value,
    ) -> Self {
        Self {
            team_id: team_id.into(),
            session_id: session_id.into(),
            supervisor_id: supervisor_id.into(),
            message,
            deadline_ms: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TeamExecutionHandle {
    pub task_id: String,
    pub status: TeamExecutionStatus,
}

#[derive(Debug, Clone)]
pub struct TeamExecutionSnapshot {
    pub task_id: String,
    pub team_id: String,
    pub session_id: String,
    pub status: TeamExecutionStatus,
    pub started_at_ms: i64,
    pub deadline_ms: Option<u64>,
}
