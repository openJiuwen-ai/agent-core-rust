//! Public duplex turn types and the turn-event bridge.

use async_trait::async_trait;
use serde::Serialize;
use serde_json::Value;

use crate::common::exception::BaseError;
use crate::multi_agent_bridge::{self, TeamEvent, TeamEventPayload};

/// Reserved turn id key carried in the team message / session state
/// (`team.turnId`). Shared with P2P metadata.
pub const TEAM_TURN_ID_KEY: &str = "team.turnId";

/// Default per-session concurrent turn limit (`duplex.maxConcurrentTurns`).
pub const DEFAULT_MAX_CONCURRENT_TURNS: usize = 4;
/// Default retention for terminal, delivered turn records (10 minutes).
pub const DEFAULT_TURN_TTL_MS: i64 = 600_000;
/// Default upper bound on retained turn records.
pub const DEFAULT_MAX_RETAINED_TURNS: usize = 1_024;

/// Lifecycle of one duplex turn (mirrors `p0-interface-draft.md` §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DuplexTurnStatus {
    Accepted,
    Running,
    InputRequired,
    Completed,
    Failed,
    Cancelled,
}

impl DuplexTurnStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "ACCEPTED",
            Self::Running => "RUNNING",
            Self::InputRequired => "INPUT_REQUIRED",
            Self::Completed => "COMPLETED",
            Self::Failed => "FAILED",
            Self::Cancelled => "CANCELLED",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

/// How concurrent turn outputs are delivered to the host (P4.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DuplexOutputPolicy {
    /// Deliver merged outputs in turn start order (voice default).
    #[default]
    Queue,
    /// Suppress a turn's output while an older turn is still running.
    Drop,
    /// Deliver each turn's output as soon as it completes.
    Interleave,
}

impl DuplexOutputPolicy {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "queue" => Some(Self::Queue),
            "drop" => Some(Self::Drop),
            "interleave" => Some(Self::Interleave),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queue => "queue",
            Self::Drop => "drop",
            Self::Interleave => "interleave",
        }
    }
}

/// Registry limits for one turn (team-level `duplex` config maps here in P5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DuplexTurnConfig {
    /// Concurrent non-terminal turns allowed per session (0 = unlimited).
    pub max_concurrent_turns: usize,
    pub output_policy: DuplexOutputPolicy,
    /// Terminal, delivered records are pruned after this many ms (0 = never).
    pub ttl_ms: i64,
    /// Upper bound on retained turn records (0 = unlimited).
    pub max_retained_turns: usize,
}

impl Default for DuplexTurnConfig {
    fn default() -> Self {
        Self {
            max_concurrent_turns: DEFAULT_MAX_CONCURRENT_TURNS,
            output_policy: DuplexOutputPolicy::Queue,
            ttl_ms: DEFAULT_TURN_TTL_MS,
            max_retained_turns: DEFAULT_MAX_RETAINED_TURNS,
        }
    }
}

impl DuplexTurnConfig {
    pub fn new(max_concurrent_turns: usize, output_policy: DuplexOutputPolicy) -> Self {
        Self {
            max_concurrent_turns,
            output_policy,
            ..Self::default()
        }
    }
}

/// Admit one turn.
#[derive(Debug, Clone)]
pub struct DuplexTurnStartRequest {
    /// Conversation/session id shared by the turns of one dialogue.
    pub session_id: String,
    pub message: Value,
    /// Optional caller-selected id; generated as `turn_{n}` when absent.
    pub turn_id: Option<String>,
    /// Per-turn override; falls back to the registry default.
    pub config: Option<DuplexTurnConfig>,
}

impl DuplexTurnStartRequest {
    pub fn new(session_id: impl Into<String>, message: Value) -> Self {
        Self {
            session_id: session_id.into(),
            message,
            turn_id: None,
            config: None,
        }
    }
}

/// Execution context handed to the host executor.
#[derive(Debug, Clone)]
pub struct DuplexTurnContext {
    pub turn_id: String,
    /// Logical conversation/session id (shared across turns).
    pub session_id: String,
    /// Per-turn agent session id (`session#turnId`); old workers stay isolated.
    pub turn_session_id: String,
    pub message: Value,
}

/// Host port that actually runs a turn (JNI/Java in P5; stubs in L1 tests).
#[async_trait]
pub trait DuplexTurnExecutor: Send + Sync {
    /// Run one turn to completion. The returned value is the merged output
    /// delivered in `TURN_MERGED`.
    async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError>;

    /// Append an input to an existing turn (steer / same-turn input).
    async fn send_input(
        &self,
        context: &DuplexTurnContext,
        message: Value,
    ) -> Result<(), BaseError>;

    /// Best-effort cancellation hook (e.g. cancel the turn's workers).
    async fn cancel_turn(&self, _context: &DuplexTurnContext) {}
}

/// Sink for `TURN_*` events. The default forwards to the team callback
/// framework; tests inject a recorder.
#[async_trait]
pub trait DuplexTurnEventSink: Send + Sync {
    async fn emit(&self, event: Value);
}

pub(super) struct BridgeTurnEventSink;

#[async_trait]
impl DuplexTurnEventSink for BridgeTurnEventSink {
    async fn emit(&self, event: Value) {
        forward_turn_event_to_team_events(&event).await;
    }
}

/// Forward one `TURN_*` JSON event to the process team callback framework.
///
/// Public so the JNI sink can install its own Java dispatch while keeping the
/// `TeamEvents` path alive.
pub async fn forward_turn_event_to_team_events(event: &Value) {
    let Some(events) = multi_agent_bridge::events() else {
        return;
    };
    let Some(kind) = event.get("type").and_then(Value::as_str) else {
        return;
    };
    let team_event = match kind {
        "TURN_STARTED" => TeamEvent::TurnStarted,
        "TURN_MERGED" => TeamEvent::TurnMerged,
        "TURN_COMPLETED" => TeamEvent::TurnCompleted,
        "TURN_FAILED" => TeamEvent::TurnFailed,
        "TURN_CANCELLED" => TeamEvent::TurnCancelled,
        _ => return,
    };
    let mut payload = TeamEventPayload::new();
    if let Value::Object(map) = event {
        for (key, value) in map {
            payload.insert(key.clone(), value.clone());
        }
    }
    events.emit(team_event, payload).await;
}

/// Snapshot exposed to hosts (`nativeTurnStatus` / `nativeListTurns`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplexTurnSnapshot {
    pub turn_id: String,
    pub session_id: String,
    pub turn_session_id: String,
    pub status: String,
    pub worker_task_ids: Vec<String>,
    pub output: Option<Value>,
    pub error: Option<Value>,
    pub started_at_ms: i64,
    pub updated_at_ms: i64,
}
