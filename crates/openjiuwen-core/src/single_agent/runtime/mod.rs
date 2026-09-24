//! Shared execution contracts. This module does not implement a second model loop.
pub mod budget;
pub mod context_pipeline;
pub mod executor;
pub mod lease;
pub mod react;
pub mod store;
use crate::foundation::llm::{message::BaseMessage, tool_call::ToolCall};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunIdentity {
    pub session_id: String,
    pub run_id: String,
    pub agent_id: String,
    pub parent_run_id: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ExecutionBackend {
    LocalControlled,
    Sandbox { id: String },
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkspaceBinding {
    pub backend: ExecutionBackend,
    pub project_id: String,
    pub repo_id: Option<String>,
    pub worktree_id: Option<String>,
    pub root: std::path::PathBuf,
    pub cwd: std::path::PathBuf,
    pub data_dir: std::path::PathBuf,
    pub temp_dir: std::path::PathBuf,
    pub branch: Option<String>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum RunState {
    Queued,
    Running,
    WaitingInput,
    Completed,
    Cancelled,
    Failed,
    RecoveryRequired,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ErrorKind {
    Conflict,
    InvalidInput,
    NotFound,
    Storage,
    Unsupported,
    Provider,
    Tool,
    Cancelled,
    Deadline,
    RecoveryRequired,
}
#[derive(Clone, Debug, Serialize, Deserialize, thiserror::Error)]
#[error("{kind:?}: {message}")]
pub struct RuntimeError {
    pub kind: ErrorKind,
    pub message: String,
    pub retriable: bool,
}
impl RuntimeError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            retriable: false,
        }
    }
}
pub type Result<T> = std::result::Result<T, RuntimeError>;
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ToolDecision {
    Allow,
    Deny { reason: String },
    Suspend { prompt: String },
    RequestInput { request: InteractionRequest },
    Replace { call: ToolCall },
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum ToolOutcome {
    Success(Value),
    Failure { code: String, retriable: bool },
    Denied { reason: String },
    Suspended { interrupt_id: String },
    Cancelled,
}
/// watch retains cancellation for late subscribers and cannot lose a wakeup.
#[derive(Clone, Debug)]
pub struct Cancellation(Arc<tokio::sync::watch::Sender<bool>>);
impl Default for Cancellation {
    fn default() -> Self {
        Self(Arc::new(tokio::sync::watch::channel(false).0))
    }
}
impl Cancellation {
    pub fn cancel(&self) {
        self.0.send_replace(true);
    }
    pub fn is_cancelled(&self) -> bool {
        *self.0.borrow()
    }
    pub async fn cancelled(&self) {
        let mut rx = self.0.subscribe();
        let _ = rx.wait_for(|v| *v).await;
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RuntimeEvent {
    pub sequence: u64,
    pub identity: RunIdentity,
    pub kind: String,
    pub call_id: Option<String>,
    #[serde(default)]
    pub payload: Value,
}
/// Durable text delivery; errors stop streaming rather than lose replay data.
pub trait ModelTextSink: Send + Sync {
    fn text(&self, text: &str) -> Result<()>;
    fn reset(&self) -> Result<()> {
        Ok(())
    }
}
pub trait EventSink: Send + Sync {
    fn emit(&self, event: &RuntimeEvent);
}
#[derive(Clone)]
pub struct ToolExecutionContext {
    pub identity: RunIdentity,
    pub workspace: WorkspaceBinding,
    pub allowed_tools: BTreeSet<String>,
    pub deadline: Option<tokio::time::Instant>,
    pub cancel: Cancellation,
    pub events: Option<Arc<dyn EventSink>>,
}
#[async_trait]
pub trait ToolGate: Send + Sync {
    /// Recheck tightened policy when an approved call crosses a later safe boundary.
    async fn validate_authorized(
        &self,
        _ctx: &ToolExecutionContext,
        _call: &ToolCall,
    ) -> Result<ToolDecision> {
        Ok(ToolDecision::Allow)
    }
    fn should_pause(&self, _ctx: &ToolExecutionContext) -> Result<bool> {
        Ok(false)
    }
    async fn decide(&self, ctx: &ToolExecutionContext, call: &ToolCall) -> Result<ToolDecision>;
}
#[async_trait]
pub trait ContextualTool: Send + Sync {
    fn name(&self) -> &str;
    async fn invoke(&self, ctx: &ToolExecutionContext, args: Value) -> Result<Value>;
    /// Whether a successful `cancel_and_wait` makes an interrupted invocation
    /// fully reconcilable from durable state. Most tools must keep the default:
    /// stopping a process does not prove whether its external side effect ran.
    /// Orchestration tools may opt in when the work and every nested outcome are
    /// tracked independently and `cancel_and_wait` durably closes that work.
    fn cancellation_is_durable(&self) -> bool {
        false
    }
    /// Idempotently stop and join owned external work for this call. Success
    /// confirms termination, not that the side effect was rolled back.
    async fn cancel_and_wait(&self, _ctx: &ToolExecutionContext, _call_id: &str) -> Result<()> {
        Err(RuntimeError::new(
            ErrorKind::Unsupported,
            "tool has no termination acknowledgement adapter",
        ))
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PendingInterrupt {
    pub id: String,
    pub call_id: String,
    pub prompt: String,
    #[serde(default = "default_interaction_kind")]
    pub kind: String,
    #[serde(default)]
    pub input_schema: Value,
    #[serde(default)]
    pub presentation: Value,
    #[serde(default)]
    pub action: InteractionAction,
}

fn default_interaction_kind() -> String {
    "tool_approval".into()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum InteractionAction {
    #[default]
    AuthorizeTool,
    ResolveTool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct InteractionRequest {
    pub kind: String,
    pub prompt: String,
    #[serde(default)]
    pub input_schema: Value,
    #[serde(default)]
    pub presentation: Value,
    pub action: InteractionAction,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum InteractionDecision {
    Authorize,
    Resolve { input: Value, tool_result: Value },
    Reject { reason: String },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct InteractionReply {
    pub request_id: String,
    pub interrupt_id: String,
    pub tool_call_id: String,
    pub decision: InteractionDecision,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CompletedCall {
    pub call_id: String,
    pub outcome: ToolOutcome,
}
/// A trusted host's reconciliation of an uncertain tool effect. The host must
/// stop the old worker and verify external process/file state before resolving.
/// Abort ends the run as Failed; it makes no claim that effects were rolled back.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum RecoveryResolution {
    VerifiedSuccess(Value),
    VerifiedFailure { code: String, retriable: bool },
    VerifiedNotExecuted,
    Abort,
}
/// Binds a decision to a particular uncertain attempt, not just a reusable call ID.
/// Keep evidence_reference credential-free (for example an artifact identifier).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RecoveryRequest {
    pub request_id: String,
    pub expected_revision: u64,
    pub call_id: String,
    pub evidence_reference: String,
    pub resolution: RecoveryResolution,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExecutionSnapshot {
    pub schema_version: u32,
    pub revision: u64,
    pub identity: RunIdentity,
    pub workspace: WorkspaceBinding,
    pub allowed_tools: BTreeSet<String>,
    pub state: RunState,
    pub messages: Vec<BaseMessage>,
    #[serde(default)]
    pub react: Option<ReactPosition>,
    pub prepared_calls: Vec<ToolCall>,
    pub next_call: usize,
    pub in_flight: Option<String>,
    pub completed: Vec<CompletedCall>,
    pub pending: Option<PendingInterrupt>,
    pub authorized_call: Option<String>,
    pub consumed_requests: BTreeSet<String>,
    /// Canonical request payloads make interaction retries idempotent while
    /// rejecting reuse of a request id with a different answer.
    #[serde(default)]
    pub consumed_interactions: BTreeMap<String, String>,
    /// Additive v1 field; older snapshots have no reconciled attempts.
    #[serde(default)]
    pub recovery_resolutions: Vec<RecoveryRequest>,
    pub product_state: Value,
    pub child_runs: Vec<String>,
    pub consumed_results: BTreeSet<String>,
    pub compression: Value,
    pub outbox: Vec<RuntimeEvent>,
}
impl ExecutionSnapshot {
    pub const VERSION: u32 = 2;
    pub fn new(ctx: &ToolExecutionContext, calls: Vec<ToolCall>) -> Self {
        Self {
            schema_version: Self::VERSION,
            revision: 0,
            identity: ctx.identity.clone(),
            workspace: ctx.workspace.clone(),
            allowed_tools: ctx.allowed_tools.clone(),
            state: RunState::Queued,
            messages: vec![],
            react: None,
            prepared_calls: calls,
            next_call: 0,
            in_flight: None,
            completed: vec![],
            pending: None,
            authorized_call: None,
            consumed_requests: BTreeSet::new(),
            consumed_interactions: BTreeMap::new(),
            recovery_resolutions: vec![],
            product_state: Value::Null,
            child_runs: vec![],
            consumed_results: BTreeSet::new(),
            compression: Value::Null,
            outbox: vec![],
        }
    }

    /// Upgrade additive durable fields from the previous schema. Version 1
    /// lacked typed interaction replies; serde defaults preserve its approval
    /// semantics and the next successful commit writes version 2.
    pub fn upgrade_schema(mut self) -> Result<Self> {
        match self.schema_version {
            Self::VERSION => Ok(self),
            1 => {
                self.schema_version = Self::VERSION;
                Ok(self)
            }
            _ => Err(RuntimeError::new(
                ErrorKind::Unsupported,
                "unsupported snapshot schema",
            )),
        }
    }
}
/// Durable model boundary. No provider credentials or process-local futures are saved.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ReactPosition {
    pub iteration: u32,
    pub model_in_flight: bool,
    #[serde(default)]
    pub model_retries: u32,
    pub batch_pending: bool,
    pub callback_state: std::collections::HashMap<String, Value>,
    pub input_requests: std::collections::BTreeMap<String, Value>,
    pub queued_inputs: Vec<Value>,
    #[serde(default)]
    pub applied_inputs: usize,
    pub output: Option<Value>,
}
#[async_trait]
pub trait AgentRuntime: Send + Sync {
    async fn start(&self, identity: RunIdentity, input: Value) -> Result<ExecutionSnapshot>;
    async fn input(&self, identity: &RunIdentity, request_id: &str, input: Value) -> Result<()>;
    async fn resume(
        &self,
        identity: &RunIdentity,
        interrupt_id: &str,
        request_id: &str,
        approved: bool,
    ) -> Result<ExecutionSnapshot>;
    async fn reply(
        &self,
        identity: &RunIdentity,
        reply: InteractionReply,
    ) -> Result<ExecutionSnapshot> {
        let approved = match reply.decision {
            InteractionDecision::Authorize => true,
            InteractionDecision::Reject { .. } => false,
            InteractionDecision::Resolve { .. } => {
                return Err(RuntimeError::new(
                    ErrorKind::Unsupported,
                    "runtime does not support resolved interaction input",
                ));
            }
        };
        self.resume(identity, &reply.interrupt_id, &reply.request_id, approved)
            .await
    }
    async fn cancel(&self, identity: &RunIdentity) -> Result<()>;
    async fn snapshot(&self, identity: &RunIdentity) -> Result<ExecutionSnapshot>;
    async fn stream(
        &self,
        identity: &RunIdentity,
        after_sequence: u64,
    ) -> Result<Vec<RuntimeEvent>>;
}
/// Product-owned state is copied into each run/context; no global mutable state.
pub trait ContextStateProvider: Send + Sync {
    fn snapshot(&self, identity: &RunIdentity) -> Result<std::collections::HashMap<String, Value>>;
    /// Return guidance when a final answer would leave product-owned work unfinished.
    fn completion_feedback(&self, _identity: &RunIdentity) -> Result<Option<String>> {
        Ok(None)
    }
    /// Stop advancing at a safe boundary without cancelling or clearing the run.
    fn can_advance(&self, _identity: &RunIdentity) -> Result<bool> {
        Ok(true)
    }
    /// Called only at model boundaries. Selection cannot expand the context tool policy.
    fn tool_schemas(
        &self,
        _identity: &RunIdentity,
        schemas: Vec<crate::foundation::tool::tool_info::ToolInfo>,
    ) -> Result<Vec<crate::foundation::tool::tool_info::ToolInfo>> {
        Ok(schemas)
    }
}

/// Compatibility adapter reuses the existing foundation Tool implementation.
pub struct CoreToolAdapter(pub Arc<dyn crate::foundation::tool::tool_card::Tool>);
#[async_trait]
impl ContextualTool for CoreToolAdapter {
    async fn cancel_and_wait(&self, ctx: &ToolExecutionContext, call_id: &str) -> Result<()> {
        self.0.cancel_with_context(ctx, call_id).await.map_err(|_| {
            RuntimeError::new(
                ErrorKind::RecoveryRequired,
                "tool termination is unconfirmed",
            )
        })
    }
    fn name(&self) -> &str {
        self.0.card().name()
    }
    async fn invoke(&self, ctx: &ToolExecutionContext, args: Value) -> Result<Value> {
        self.0
            .invoke_with_context(ctx, args)
            .await
            .map_err(|_| RuntimeError::new(ErrorKind::Tool, "tool execution failed"))
    }
}
