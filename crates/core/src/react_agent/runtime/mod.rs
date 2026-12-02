//! Shared execution contracts. This module does not implement a second model loop.
pub mod budget;
pub mod compression_chain;
pub mod context_pipeline;
pub mod executor;
pub mod lease;
pub mod react;
pub mod store;
pub(crate) mod request_manifest;
// 随 `store-sqlite` 刀（§4.4）：`store.rs` 的 sqlite 后端已拆到此处——关刀即出图，
// 与 `store` 面上的 `kv/sqlite.rs` / `db/sqlite.rs` 同进同出。
#[cfg(feature = "store-sqlite")]
pub mod store_sqlite;
pub use compression_chain::{CompressionChain, CompressionChainConfig};
use crate::models::{message::BaseMessage, tool_call::ToolCall};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

// —— 工具执行语境七类型已下沉 `tools::tool_exec_context`（2026-09-30，§5.2）：
// Tool trait 的 context 方法签名表达这些类型，归属随接口；runtime 原路径
// re-export，内部消费方（store/context_pipeline/react/lease/executor）不动。
pub use crate::tools::tool_exec_context::{
    Cancellation, EventSink, ExecutionBackend, RunIdentity, RuntimeEvent, ToolExecutionContext,
    WorkspaceBinding,
};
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
impl ToolOutcome {
    /// A successful tool may carry a user-visible final answer under
    /// `final_reply`. The runtime then completes the run with that text instead
    /// of paying another model round to restate a finished result.
    pub fn final_reply(&self) -> Option<String> {
        let ToolOutcome::Success(value) = self else {
            return None;
        };
        value.get("final_reply")?.as_str().map(str::to_string)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum ToolOutcome {
    Success(Value),
    Failure {
        code: String,
        retriable: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    Denied { reason: String },
    Suspended { interrupt_id: String },
    Cancelled,
}
/// Durable text delivery; errors stop streaming rather than lose replay data.
pub trait ModelTextSink: Send + Sync {
    fn text(&self, text: &str) -> Result<()>;
    fn reset(&self) -> Result<()> {
        Ok(())
    }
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

/// 一次调用作用在什么对象上：路径、命令或任务号。
///
/// 只有规模不够用——「读了 87 次文件」既可能是 20 个文件各读几遍，也可能是
/// 同一个文件读了 87 遍。参数里的正文（`content` / `text` 之类）一律不取：
/// 那里有文件内容与用户数据，日志与压缩提示词都不该承载它们。
///
/// 路径的识别信息在尾部（文件名），命令也一样——成员轮的 shell 几乎都是
/// `cd <会话目录> && 真正的命令`，取头部只剩一截谁都不关心的前缀。
pub(crate) fn tool_target(arguments: &str) -> String {
    const TAIL_KEYS: [&str; 5] = ["path", "file_path", "filepath", "command", "cmd"];
    const HEAD_KEYS: [&str; 1] = ["task_id"];
    const MAX_CHARS: usize = 80;
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(arguments) else {
        return "-".into();
    };
    // 批量读一次作用在多个目标上：只记前两个与总数，否则一串路径会把
    // 80 字符的预算全吃掉，反而看不出这次调用到底读了什么。
    if let Some(Value::Array(items)) = map.get("files") {
        let names: Vec<String> = items
            .iter()
            .filter_map(Value::as_str)
            .map(|text| {
                let flat = text.replace('\n', " ");
                let count = flat.chars().count();
                let keep = MAX_CHARS / 2;
                if count <= keep {
                    flat
                } else {
                    "…".to_string() + &flat.chars().skip(count - keep).collect::<String>()
                }
            })
            .collect();
        if !names.is_empty() {
            let shown: Vec<&str> = names.iter().take(2).map(String::as_str).collect();
            let more = names.len().saturating_sub(shown.len());
            return format!(
                "{} files: {}{}",
                names.len(),
                shown.join(", "),
                if more > 0 {
                    format!(" +{more} more")
                } else {
                    String::new()
                }
            );
        }
    }
    for (keys, from_tail) in [
        (HEAD_KEYS.as_slice(), false),
        (TAIL_KEYS.as_slice(), true),
    ] {
        for key in keys {
            if let Some(Value::String(text)) = map.get(*key) {
                let flat = text.replace('\n', " ");
                let count = flat.chars().count();
                return if count <= MAX_CHARS {
                    flat
                } else if from_tail {
                    "…".to_string() + &flat.chars().skip(count - MAX_CHARS).collect::<String>()
                } else {
                    flat.chars().take(MAX_CHARS).collect::<String>() + "…"
                };
            }
        }
    }
    "-".into()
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
    /// 重试分账（W7 v1-R1-03 / v2-R3-07）：循环层 catch-all 账本——传输/瞬时类
    /// 可重试错误。沿用原字段名，旧快照语义不变。
    #[serde(default)]
    pub model_retries: u32,
    /// 重试分账：内容类反馈（截断/空响应/未完成里程碑）。py 同构 =
    /// 长度续跑独立预算（`_MAX_LENGTH_CONTINUATIONS`），不占异常预算。
    /// 旧快照缺字段按 0 兼容。
    #[serde(default)]
    pub feedback_retries: u32,
    /// 重试分账：坏 tool-call 修复。py 同构 = 校验失败的一次性 repair
    /// 通道，独立于异常预算。旧快照缺字段按 0 兼容。
    #[serde(default)]
    pub repair_retries: u32,
    pub batch_pending: bool,
    pub callback_state: std::collections::HashMap<String, Value>,
    pub input_requests: std::collections::BTreeMap<String, Value>,
    pub queued_inputs: Vec<Value>,
    #[serde(default)]
    pub applied_inputs: usize,
    /// Original request identity and payload, stable across steering and recovery.
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub query_payload: Option<Value>,
    pub output: Option<Value>,
}
impl ReactPosition {
    /// 三个分账计数器统一清零。整步成功（assistant 消息落盘）是当前
    /// runtime 的重置边界，对应 py rail 的 `before_invoke` 重置。
    pub fn reset_retry_counters(&mut self) {
        self.model_retries = 0;
        self.feedback_retries = 0;
        self.repair_retries = 0;
    }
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
        schemas: Vec<crate::tools::tool_info::ToolInfo>,
    ) -> Result<Vec<crate::tools::tool_info::ToolInfo>> {
        Ok(schemas)
    }
}

/// Compatibility adapter reuses the existing foundation Tool implementation.
pub struct CoreToolAdapter(pub Arc<dyn crate::tools::tool_card::Tool>);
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
        // 工具的真实失败原因（参数不合法、任务 id 不存在、权限不够……）是
        // 模型自我纠正的唯一线索，也是宿主排查的唯一线索；只回一句
        // 「tool execution failed」会让调用方既改不了也查不到。
        self.0
            .invoke_with_context(ctx, args)
            .await
            .map_err(|error| RuntimeError::new(ErrorKind::Tool, error.message()))
    }
}

#[cfg(test)]
mod tool_target_tests {
    use super::tool_target;

    #[test]
    fn batch_reads_name_the_targets_they_touched() {
        let args = r#"{"files":["/a/b/one.txt","/a/b/two.txt","/a/b/three.txt"]}"#;
        assert_eq!(
            tool_target(args),
            "3 files: /a/b/one.txt, /a/b/two.txt +1 more"
        );
    }

    #[test]
    fn long_paths_keep_their_tail() {
        let path = format!("/home/someone/chats/chat-1793/{}", "x".repeat(120));
        let args = serde_json::json!({ "path": path }).to_string();
        let target = tool_target(&args);
        assert!(target.starts_with('…'), "{target}");
        assert!(target.ends_with(&"x".repeat(80)), "{target}");
    }
}
