use serde_json::Value;

/// Event kind emitted by the team execution service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamExecutionEventType {
    TeamStarted,
    AgentStarted,
    AgentCompleted,
    AgentFailed,
    TeamMerged,
    TeamCompleted,
    TeamFailed,
    TeamCancelled,
    TeamLate,
}

impl TeamExecutionEventType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TeamStarted => "TEAM_STARTED",
            Self::AgentStarted => "AGENT_STARTED",
            Self::AgentCompleted => "AGENT_COMPLETED",
            Self::AgentFailed => "AGENT_FAILED",
            Self::TeamMerged => "TEAM_MERGED",
            Self::TeamCompleted => "TEAM_COMPLETED",
            Self::TeamFailed => "TEAM_FAILED",
            Self::TeamCancelled => "TEAM_CANCELLED",
            Self::TeamLate => "TEAM_LATE",
        }
    }
}

#[derive(Debug, Clone)]
pub struct TeamExecutionEvent {
    pub event_type: TeamExecutionEventType,
    pub task_id: Option<String>,
    pub team_id: String,
    pub session_id: String,
    pub agent_id: Option<String>,
    /// "supervisor" | "worker"
    pub role: Option<String>,
    pub payload: Value,
    pub ts_ms: i64,
}

/// Event sink implemented by the JNI/Java bridge. Implementations must not be
/// called while the execution ledger lock is held.
pub trait TeamEventSink: Send + Sync {
    fn publish(&self, event: TeamExecutionEvent);
}
