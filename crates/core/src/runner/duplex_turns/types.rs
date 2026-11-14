//! Public duplex turn types and the turn-event bridge.

use async_trait::async_trait;
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;

use crate::common::exception::BaseError;
use crate::multi_agent_bridge::{self, TeamEvent, TeamEventPayload};

/// Reserved turn id key carried in the team message / session state
/// (`team.turnId`). Shared with P2P metadata.
pub const TEAM_TURN_ID_KEY: &str = "team.turnId";

/// Reserved supervisor-agent session id carried in the team message metadata.
///
/// The team session stays per-turn (`session#turnId`) for lifecycle isolation,
/// while the supervisor's controller session is the stable base session. That is
/// what lets the UA gate / supersede machinery see a new user turn.
pub const TEAM_AGENT_SESSION_ID_KEY: &str =
    crate::multi_agent_bridge::team_metadata::AGENT_SESSION_ID;

/// Default retention for terminal, delivered turn records (10 minutes).
pub const DEFAULT_TURN_TTL_MS: i64 = 600_000;
/// Default upper bound on retained turn records.
pub const DEFAULT_MAX_RETAINED_TURNS: usize = 1_024;
/// Default deadline before the runtime hard-cancels a superseded foreground
/// turn that ignored the supersede signal. The successor does not wait on this
/// deadline; UA atomicity only gates it on the old turn's first A.
pub const DEFAULT_UA_BOUNDARY_WAIT_MS: u64 = 3_000;
/// Default merge window: how long the new foreground turn waits for a parked
/// real T before it commits a synthetic placeholder and falls back to a
/// background completion.
pub const DEFAULT_LATE_MERGE_GRACE_MS: u64 = 800;

/// Which slot a turn occupies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TurnKind {
    /// The single foreground turn for a session. A newer foreground turn
    /// supersedes it.
    #[default]
    Foreground,
    /// A synthetic `U*` round carrying a late tool result. It never takes the
    /// foreground slot and never supersedes a foreground turn.
    BackgroundCompletion,
}

impl TurnKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Foreground => "foreground",
            Self::BackgroundCompletion => "background_completion",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "foreground" | "fg" => Some(Self::Foreground),
            "background_completion" | "background" | "bg" | "u*" => {
                Some(Self::BackgroundCompletion)
            }
            _ => None,
        }
    }
}

/// Lifecycle of one duplex turn (mirrors `p0-interface-draft.md` §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DuplexTurnStatus {
    Accepted,
    Running,
    /// A newer foreground turn has been admitted; this turn is retiring.
    Superseding,
    InputRequired,
    Completed,
    Failed,
    Cancelled,
    /// Replaced by a newer foreground user turn. Terminal; output suppressed.
    Superseded,
}

impl DuplexTurnStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "ACCEPTED",
            Self::Running => "RUNNING",
            Self::Superseding => "SUPERSEDING",
            Self::InputRequired => "INPUT_REQUIRED",
            Self::Completed => "COMPLETED",
            Self::Failed => "FAILED",
            Self::Cancelled => "CANCELLED",
            Self::Superseded => "SUPERSEDED",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed | Self::Cancelled | Self::Superseded
        )
    }
}

/// What to do with a tool result that arrives after its foreground turn ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DuplexLateResultPolicy {
    /// Product default: merge inside the new foreground turn's merge window;
    /// after the window, publish the result as a background completion.
    /// `Drop` is reserved for an explicit cancel / obsolete result.
    #[default]
    Auto,
    /// Internal/legacy: park the real T for the placeholder scan and mark the
    /// result merge-queued. Same window as `Auto`, no background fallback.
    Merge,
    /// Skip the merge window and publish U* immediately.
    Background,
    /// Drop the late result (explicit cancel / obsolete / debugging).
    Drop,
}

impl DuplexLateResultPolicy {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" | "default" => Some(Self::Auto),
            "merge" => Some(Self::Merge),
            "background" | "u*" => Some(Self::Background),
            "drop" => Some(Self::Drop),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Merge => "merge",
            Self::Background => "background",
            Self::Drop => "drop",
        }
    }
}

/// Why a turn stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnCancelReason {
    /// The user explicitly cancelled the turn. Hard stop; no late-result U*.
    Explicit,
    /// A newer user turn replaced this one. Silent barge finish.
    Superseded,
}

impl TurnCancelReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Explicit => "explicit",
            Self::Superseded => "superseded",
        }
    }
}

/// How the old foreground turn was retired.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupersedeMode {
    /// The old ReactLoop stopped at its own checkpoint.
    Cooperative,
    /// The old executor was hard-cancelled after the boundary wait.
    HardCancel,
    /// The old turn never started running (it was queued).
    NotStarted,
}

impl SupersedeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cooperative => "cooperative",
            Self::HardCancel => "hard_cancel",
            Self::NotStarted => "not_started",
        }
    }
}

/// Where a late worker result went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LateDelivery {
    /// Parked for the placeholder scan / merged into the new foreground turn.
    MergeQueued,
    /// Published as a background-completion U* round.
    Background,
    /// The call was explicitly interrupted; no result is delivered.
    Interrupted,
    /// Dropped by policy or because the turn/session was released.
    Dropped,
}

impl LateDelivery {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MergeQueued => "merge_queued",
            Self::Background => "background",
            Self::Interrupted => "interrupted",
            Self::Dropped => "dropped",
        }
    }
}

/// Registry limits for one turn. The foreground slot is a hard invariant, not a
/// configurable count; only retention and late-result behavior are configurable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplexTurnConfig {
    pub late_result_policy: DuplexLateResultPolicy,
    /// Grace before the runtime hard-cancels a superseded foreground turn that
    /// ignored the supersede signal. The successor does not block on it (UA
    /// atomicity gates it on the old turn's first A instead).
    pub ua_boundary_wait_ms: u64,
    /// How long a foreground turn waits at finalization for a recast background
    /// turn's answer before answering alone. A result that arrives within the
    /// window is merged into this answer; a later result is spoken separately.
    pub merge_window_ms: u64,
    /// Grace after the boundary wait during which a parked real T may still be
    /// consumed by the placeholder scan.
    pub late_merge_grace_ms: u64,
    /// Tool names that should be closed as `INTERRUPTED_NO_RESULT` on supersede
    /// instead of being allowed to finish.
    pub interrupt_on_supersede: Vec<String>,
    /// Terminal, delivered records are pruned after this many ms (0 = never).
    pub ttl_ms: i64,
    /// Upper bound on retained turn records (0 = unlimited).
    pub max_retained_turns: usize,
}

impl Default for DuplexTurnConfig {
    fn default() -> Self {
        Self {
            late_result_policy: DuplexLateResultPolicy::Auto,
            ua_boundary_wait_ms: DEFAULT_UA_BOUNDARY_WAIT_MS,
            merge_window_ms: 2_000,
            late_merge_grace_ms: DEFAULT_LATE_MERGE_GRACE_MS,
            interrupt_on_supersede: Vec::new(),
            ttl_ms: DEFAULT_TURN_TTL_MS,
            max_retained_turns: DEFAULT_MAX_RETAINED_TURNS,
        }
    }
}

impl DuplexTurnConfig {
    pub fn new(late_result_policy: DuplexLateResultPolicy) -> Self {
        Self {
            late_result_policy,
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
    /// Foreground (default) or a background completion U* round.
    pub kind: TurnKind,
    /// Per-turn override; falls back to the registry default.
    pub config: Option<Arc<DuplexTurnConfig>>,
}

impl DuplexTurnStartRequest {
    pub fn new(session_id: impl Into<String>, message: Value) -> Self {
        Self {
            session_id: session_id.into(),
            message,
            turn_id: None,
            kind: TurnKind::Foreground,
            config: None,
        }
    }

    pub fn background(session_id: impl Into<String>, message: Value) -> Self {
        Self {
            kind: TurnKind::BackgroundCompletion,
            ..Self::new(session_id, message)
        }
    }
}

/// Execution context handed to the host executor.
#[derive(Debug, Clone)]
pub struct DuplexTurnContext {
    pub turn_id: String,
    /// Logical conversation/session id (shared across turns).
    pub session_id: String,
    /// Per-turn team session id. Kept for wire compatibility; under the
    /// single-foreground model it is derived from the base session and the
    /// supervisor uses `session_id` as its agent session.
    pub turn_session_id: String,
    pub kind: TurnKind,
    /// React host task ids observed for this turn.
    pub host_task_ids: Vec<String>,
    /// How long this turn waits at finalization for the superseded turn's tool
    /// results before answering.
    pub merge_window_ms: u64,
    pub message: Value,
}

/// Request sent to the executor when a foreground turn is superseded.
#[derive(Debug, Clone, Default)]
pub struct SupersedeRequest {
    pub superseded_by: String,
    /// Turn being superseded (the late result's source turn).
    pub source_turn_id: String,
    pub host_task_ids: Vec<String>,
    pub late_result_policy: DuplexLateResultPolicy,
    /// How long the supersede hook waits for a parked real T before committing
    /// a synthetic placeholder (the merge window).
    pub late_merge_grace_ms: u64,
    pub interrupt_on_supersede: Vec<String>,
}

/// Executor's acknowledgement of a supersede request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SupersedeAck {
    pub host_task_ids: Vec<String>,
    pub detached_call_ids: Vec<String>,
    pub interrupted_call_ids: Vec<String>,
}

/// A worker result that arrived after its turn ended.
#[derive(Debug, Clone)]
pub struct LateWorkerResult {
    pub session_id: String,
    pub turn_id: String,
    pub worker_task_id: String,
    pub parent_tool_call_id: String,
    pub tool_name: String,
    pub host_task_id: Option<String>,
    pub tool_result: Value,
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

    /// 执行器能否修复共享上下文中的迟到 staging 结果，并运行 turn-runtime
    /// 后台完成轮。只有单 Agent 执行器覆盖为 `true`；团队/A2A 执行器沿用
    /// 既有的 controller 发布 `U*` 路径。
    fn supports_staging_background(&self) -> bool {
        false
    }

    /// Mark the old host superseded and run the placeholder scan on the shared
    /// supervisor context. The default is a no-op for simple executors.
    async fn supersede_turn(
        &self,
        _context: &DuplexTurnContext,
        _request: SupersedeRequest,
    ) -> Result<SupersedeAck, BaseError> {
        Ok(SupersedeAck::default())
    }

    /// Stop the turn. `Explicit` is a hard stop; `Superseded` should detach
    /// in-flight workers so their results can be merged or published as U*.
    async fn cancel_turn(&self, _context: &DuplexTurnContext, _reason: TurnCancelReason) {}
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
        "TURN_SUPERSEDED" => TeamEvent::TurnSuperseded,
        "TURN_LATE_RESULT" => TeamEvent::TurnLateResult,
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
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    pub host_task_ids: Vec<String>,
    pub worker_task_ids: Vec<String>,
    pub output: Option<Value>,
    pub error: Option<Value>,
    pub started_at_ms: i64,
    pub updated_at_ms: i64,
}
