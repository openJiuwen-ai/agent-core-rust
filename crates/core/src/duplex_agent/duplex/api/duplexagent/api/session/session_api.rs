//! 双工会话的不可变输入、回执和宿主端口。每个端口只接收本次操作的快照。

use super::sessionloop::SnapshotRows;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use async_trait::async_trait;
use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

// 会话调度和协议发送需要在同一进程内比较纳秒时间。只在开启诊断后初始化起点。
pub(crate) static TRACE_ORIGIN: std::sync::LazyLock<tokio::time::Instant> =
    std::sync::LazyLock::new(|| std::time::Instant::now().into());

/// 会话属性、引用及持久化分片。
pub type Attributes = BTreeMap<String, String>;
/// 工具回执确认时按插入顺序提交的副作用，供外部 `Tools` 实现使用。
pub type ToolEffects = indexmap::IndexMap<String, String>;
/// 单次持久化结果，键为分片标识。
pub type Receipts = BTreeMap<String, Receipt>;
/// 端口返回的结果。
pub type PortResult<T> = Result<T, PortError>;

/// 跨端口的失败。仅明确标为安全的答复或拒绝原因可以面向用户。
#[derive(Clone, Debug, thiserror::Error)]
pub enum PortError {
    /// 发生可重试或不可重试的技术故障。
    #[error("{reason}")]
    Failure { reason: String, retryable: bool },
    /// 在发出工具请求前被策略拒绝。载荷必须是可安全展示的 JSON。
    #[error("tool rejected")]
    ToolRejected(String),
    /// 策略要求终止本轮。可附带不包含工具调用的安全答复。
    #[error("{reason}")]
    RoundStop {
        reason: String,
        safe: Option<Answer>,
    },
}

impl PortError {
    /// 创建不可重试的校验错误。
    pub fn invalid(reason: impl Into<String>) -> Self {
        Self::Failure {
            reason: reason.into(),
            retryable: false,
        }
    }
}

/// 工具事实类型。进度、发送失败和执行失败分别处理。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReportKind {
    Started,
    AttemptFailed,
    Control,
    Working,
    Completed,
    Failed,
    NeedsInput,
    ReplyAnswer,
    ReplyQuestion,
    CancelRequested,
    Cancelled,
    HandledExternally,
    ForceFinish,
}
/// 强制结束的作用范围。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FinishScope {
    Call,
    Group,
}
/// 工具发送或执行的证据，决定非幂等调用是否允许重试。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SendEvidence {
    #[default]
    None,
    NotSent,
    NotExecuted,
    Sent,
    Unknown,
}

/// 租户、智能体、设备和会话共同确定隔离范围。各字段不得为空白。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scope {
    pub tenant_id: String,
    pub agent_id: String,
    pub device_id: String,
    pub session_id: String,
}
/// 智能体配置。role 仅允许 SA 或 DA，config_json 必须是 JSON 对象。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Definition {
    pub agent_id: String,
    pub role: String,
    pub config_json: String,
    /// 模型启动前依次执行的匹配器。
    pub pre: Vec<String>,
    /// 和模型同时运行的匹配器，按列表顺序仲裁。
    pub race: Vec<String>,
}

/// 一次用户请求。剩余时间从进入会话邮箱开始计算。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Input {
    pub input_id: String,
    pub text: String,
    /// DA 必须指定委派回复目标，SA 必须留空。
    pub reply_to: Option<String>,
    pub remaining: Duration,
    /// `duplex.preemptActiveRound=false` 仅排队，不抢占活动轮或撤销已排队的重试。省略时沿用默认抢占策略。
    /// 指定 `duplex.rejoinTool` 时，被抢占且未播报的整批同名终态回执可重入同版本窗口。
    /// 原截止时间必须晚于该窗口按输入时配置延长后的结束时间。
    pub attributes: Attributes,
}

impl Input {
    pub(crate) const REJOIN_TOOL: &'static str = "duplex.rejoinTool";
    pub(crate) const PREEMPT_ACTIVE_ROUND: &'static str = "duplex.preemptActiveRound";

    // Java Duration.toMillis 向下取整，正预算至少保留一毫秒，超长预算按 long 上限处理。
    pub(crate) fn remaining_ms(&self) -> u64 {
        self.remaining.as_millis().clamp(1, i64::MAX as u128) as u64
    }

    /// 与 Java Input.editableAttribute 一致。query 只能由正文生成。
    pub(crate) fn editable_attribute(key: &str) -> bool {
        if key.starts_with("rail.request.") {
            return true;
        }
        !key.trim().is_empty()
            && !["persist.", "reference.", "env.", "sdk.", "rail."]
                .iter()
                .any(|prefix| key.starts_with(prefix))
            && !matches!(
                key,
                "query"
                    | "text"
                    | "inputId"
                    | "remaining"
                    | "replyTo"
                    | "agentId"
                    | "sessionId"
                    | "scope"
                    | "deviceId"
                    | "tenantId"
                    | "source"
                    | "generation"
                    | "epoch"
                    | "revision"
                    | "sdkEndpoint"
                    | "turnIdentity"
                    | "requestWire"
                    | "groupId"
                    | "iteration"
                    | "attempt"
                    | "answeringTools"
                    | "awaitingToolAnswer"
                    | "annotateInterrupt"
                    | "committedMatcher"
                    | "committedToolCount"
                    | "summary"
                    | "summaryFirst"
                    | "summaryPrompt"
                    | "environmentPrompt"
            )
    }

    pub(crate) fn routing_attribute(key: &str) -> bool {
        matches!(key, "requestWire" | "sdkEndpoint" | "turnIdentity")
    }

    fn controls(&self) -> impl Iterator<Item = (&String, &String)> {
        self.attributes
            .iter()
            .filter(|(key, _)| key.as_str() != "query" && !Self::editable_attribute(key))
    }

    pub(crate) fn preserves_controls(&self, original: &Self) -> bool {
        self.input_id == original.input_id
            && self.reply_to == original.reply_to
            && self.remaining == original.remaining
            && self.controls().eq(original.controls())
    }

    pub(crate) fn may_preempt(&self) -> bool {
        self.attributes
            .get(Self::PREEMPT_ACTIVE_ROUND)
            .map(String::as_str)
            != Some("false")
    }
}

// Java 使用负的邮箱序号标识只读判定。保留 Rust 的 u64 字段，按相同的位模式往返 long。
mod signed_epoch {
    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(epoch: &u64, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(*epoch as i64)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
        // 已有的 Rust 快照可能包含完整的无符号整数范围，仍需支持读取。
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Epoch {
            Unsigned(u64),
            Signed(i64),
        }
        Ok(match Epoch::deserialize(deserializer)? {
            Epoch::Unsigned(value) => value,
            Epoch::Signed(value) => value as u64,
        })
    }
}

/// 某次准备或生成所见的只读快照。共享历史在本轮内保持不变。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub scope: Scope,
    pub generation: u64,
    /// 业务轮为正，候选判定在 JSON 中为负，Rust 内使用对应的无符号位模式。
    #[serde(with = "signed_epoch")]
    pub epoch: u64,
    pub revision: u64,
    pub definition_version: u64,
    pub catalog_revision: u64,
    /// U 表示用户轮，T 表示工具轮。
    pub source: String,
    pub origin_id: String,
    pub output_target: String,
    pub segment_seq: u64,
    pub history: SnapshotRows,
    pub environment: Attributes,
}

/// 历史行。仅 A 行可含调用或截断标记，T 行必须同时标明调用和投递标识。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub role: String,
    pub content: String,
    pub calls: Vec<Call>,
    pub call_id: Option<String>,
    pub delivery_id: Option<String>,
    pub version: i64,
    pub incomplete: bool,
    pub prepared_text: Option<String>,
    pub progress: bool,
    pub metadata_json: String,
}
impl Message {
    /// 创建无工具信息的用户消息。id 在该会话代内必须唯一。
    pub fn user(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            role: "U".into(),
            content: text.into(),
            calls: Vec::new(),
            call_id: None,
            delivery_id: None,
            version: 0,
            incomplete: false,
            prepared_text: None,
            progress: false,
            metadata_json: "{}".into(),
        }
    }
}
/// 模型或匹配器给出的工具调用计划。
#[derive(Clone, Debug, Hash, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Call {
    pub call_id: String,
    pub name: String,
    pub arguments_json: String,
}

/// 最终答复。silent 允许无正文结束，元数据由生成端传给钩子。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    pub text: String,
    pub calls: Vec<Call>,
    pub silent: bool,
    pub completion_metadata: Attributes,
}
/// 冻结后的输入，input 至少包含一个用户行或一批工具行。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoundInput {
    pub view: View,
    pub input: Vec<Message>,
    pub tools_allowed: bool,
    pub remaining: Duration,
}

/// 匹配结果。工具批命中时必须覆盖整批的消息标识。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Match {
    Hit {
        answer: Answer,
        covered_ids: HashSet<String>,
    },
    Miss,
    Deny(Option<Answer>),
}
/// 从 1 递增的生成帧。最终答复只允许提交一次。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    pub seq: u64,
    pub text_delta: String,
    pub has_tool_delta: bool,
    pub final_answer: Option<Answer>,
}

/// 工具执行类别，控制长短任务之间的抢占。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExecutionClass {
    Long,
    #[default]
    Short,
}
/// 目录中固定到调用的策略。默认只执行一次，不允许部分结果。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Policy {
    pub execution_class: ExecutionClass,
    pub parallel_exempt: bool,
    pub window_eligible: bool,
    pub progress_allowed: bool,
    pub idempotent: bool,
    pub max_retries: u32,
}

/// 已绑定作用域的单次执行。重试保留 operation_key，attempt 从 1 开始。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Execution {
    pub scope: Scope,
    pub group_id: String,
    pub call: Call,
    pub attempt: u32,
    pub operation_key: String,
    pub catalog_revision: u64,
    pub remaining: Duration,
    pub reply_to: Option<String>,
    pub from_matcher: bool,
    pub plan_source: String,
    pub generation: u64,
    pub policy: ExecutionClass,
}

/// 工具的一条版本化事实。只有 AttemptFailed 可重试，ForceFinish 必须提供范围。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub kind: ReportKind,
    pub delivery_id: String,
    pub version: i64,
    pub payload_json: String,
    pub prepared_text: Option<String>,
    pub receipt_id: Option<String>,
    pub finish_scope: Option<FinishScope>,
    pub evidence: SendEvidence,
    pub answerable: bool,
    pub retryable: bool,
}
impl Report {
    /// 创建一条普通可回答的事实。特殊类型需按约定补充范围或回执。
    pub fn new(kind: ReportKind, id: impl Into<String>, payload: impl Into<String>) -> Self {
        Self {
            kind,
            delivery_id: id.into(),
            version: 1,
            payload_json: payload.into(),
            prepared_text: None,
            receipt_id: None,
            finish_scope: None,
            evidence: SendEvidence::None,
            answerable: true,
            retryable: false,
        }
    }
    /// 仅改变展示内容和结束范围，保留投递、版本及发送证据。
    pub fn project(
        &self,
        body: String,
        prepared: Option<String>,
        finish: Option<FinishScope>,
    ) -> Self {
        Self {
            kind: if finish.is_some() {
                ReportKind::ForceFinish
            } else {
                self.kind
            },
            payload_json: body,
            prepared_text: prepared,
            finish_scope: finish,
            retryable: false,
            ..self.clone()
        }
    }
}
/// 取消目标。各命名空间独立，标识不得为空白。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Target {
    Input(String),
    Call(String),
    Delegation(String),
}
impl Target {
    pub(crate) fn id(&self) -> &str {
        match self {
            Self::Input(id) | Self::Call(id) | Self::Delegation(id) => id,
        }
    }
}

/// 单项操作回执。版本含义由被确认的操作确定。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub id: String,
    pub status: String,
    pub reason: String,
    pub version: u64,
    /// 仅输入接收回执记录到达时是否正在回答工具。
    pub answering_tools: Option<bool>,
}
impl Receipt {
    /// 构造回执，id 必须对应原始动作。
    pub fn new(
        id: impl Into<String>,
        status: impl Into<String>,
        reason: impl Into<String>,
        version: u64,
    ) -> Self {
        Self {
            id: id.into(),
            status: status.into(),
            reason: reason.into(),
            version,
            answering_tools: None,
        }
    }
    /// 构造已应用的回执。
    pub fn applied(id: impl Into<String>, version: u64) -> Self {
        Self::new(id, "APPLIED", "", version)
    }
}

/// 在装配 Agent 时选择完成回执的发布时机。不会改变输出交付、合并窗口或 Rail 时机。
#[derive(Debug, Default, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReceiptBoundary {
    /// 用户轮提交后发布，调用方可继续监听同一会话的工具输出。
    #[default]
    Commit,
    /// 关联工具、输出及持久化都结束后发布。DA 使用独立的委派终态。
    AfterFollowUps,
}

/// 同一输入的接收和终止回执，相同 input_id 共享结果。
#[derive(Clone)]
pub struct RequestReceipt {
    pub input_id: String,
    pub(crate) admitted: tokio::sync::watch::Receiver<Option<Receipt>>,
    pub(crate) completed: tokio::sync::watch::Receiver<Option<Receipt>>,
}
impl RequestReceipt {
    /// 等待接收或立即拒绝。放弃等待不会取消请求。
    pub async fn admitted(&self) -> Receipt {
        Self::observe(&self.input_id, self.admitted.clone()).await
    }
    /// 等待装配时选定的完成边界。允许多个观察者独立等待，回答正文始终由 Output 交付。
    pub async fn completed(&self) -> Receipt {
        Self::observe(&self.input_id, self.completed.clone()).await
    }
    pub(crate) async fn observe(
        id: &str,
        mut rx: tokio::sync::watch::Receiver<Option<Receipt>>,
    ) -> Receipt {
        loop {
            if let Some(r) = rx.borrow_and_update().clone() {
                return r;
            }
            if rx.changed().await.is_err() {
                return Receipt::new(id, "FAILED", "closed", 0);
            }
        }
    }
}

/// 一代会话载入的历史和环境。降级快照不能满足正数最低版本要求。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub revision: u64,
    pub history: SnapshotRows,
    pub references: Attributes,
    pub environment: Attributes,
    pub degraded: bool,
}
/// 连续版本的一次提交。修复时只携带仍然缺失的分片。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Write {
    pub scope: Scope,
    pub commit_id: String,
    pub expected_revision: u64,
    pub revision: u64,
    pub segment: Vec<Message>,
    pub parts: Attributes,
}
/// 委派回复。重试使用同一个 receipt_id。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    pub target: String,
    pub receipt_id: String,
    pub kind: String,
    pub reason: String,
    pub payload_json: String,
}

/// 读取上下文的用途。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WindowUse {
    Matcher,
    Model,
}

/// 归档提案的完整身份，不能跨会话、代、轮次或版本复用。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveKey {
    pub scope: Scope,
    pub generation: u64,
    pub epoch: u64,
    pub commit_id: String,
    pub base_revision: u64,
    pub proposal: u64,
    pub definition_version: u64,
}

/// 邮箱外准备的归档草稿。不得在准备回调中发布或持久化。
#[derive(Clone)]
pub struct ArchiveRequest {
    pub key: ArchiveKey,
    pub draft: Write,
    pub origin: View,
    pub remaining: Duration,
    pub live: Live,
}

/// 归档结果须保持身份、行数与顺序，允许改写正文和非保留元数据。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveResult {
    pub key: ArchiveKey,
    pub segment: Vec<Message>,
}

/// 可选异步归档器。会话负责校验结果、原子发布以及持久化，回调不得发起写入。
#[async_trait]
pub trait ArchiveEngine: Send + Sync {
    /// 编辑一段冻结历史。超时、错误或非法结果会回退到完整原稿，轮次过期则放弃提交。
    async fn prepare_archive(&self, request: ArchiveRequest) -> PortResult<ArchiveResult>;

    /// 自管快照的外部引擎可同步发布已批准的完整段并返回新快照，禁止阻塞或重复调度存储。
    /// 默认返回 None，由会话引擎直接追加。发布的历史须保留原前缀且与批准的内容完全一致。
    ///
    /// # Errors
    /// 无法发布时应返回错误。会话不会派发本次计划的工具。
    fn publish_prepared(&self, _approved: &Write, _origin: &View) -> PortResult<Option<Snapshot>> {
        Ok(None)
    }
}

/// 一代会话独占的上下文端口。历史发布由引擎串行完成，存储确认只能报告分片结果。
#[async_trait]
pub trait Context: Send + Sync {
    /// 每代只解析一次。选用异步归档器后不再调用同步 process。
    fn archive_engine(&self) -> Option<Arc<dyn ArchiveEngine>> {
        None
    }

    /// 加载历史。无法读取时返回错误，默认从空快照开始。
    async fn load(&self, _minimum_revision: u64) -> PortResult<Snapshot> {
        Ok(Snapshot::default())
    }
    /// 返回历史的完整后缀及冻结输入。不能更改消息身份或截断用户块。
    async fn get_context_window(
        &self,
        input: &RoundInput,
        _purpose: WindowUse,
    ) -> PortResult<Vec<Message>> {
        Ok(input
            .view
            .history
            .iter()
            .chain(&input.input)
            .cloned()
            .collect())
    }
    /// 仅允许同步编辑 T 内容和各行元数据。非法编辑将被忽略。
    fn process(&self, write: &Write, _origin: &View) -> PortResult<Vec<Message>> {
        Ok(write.segment.clone())
    }
    /// 按分片持久化。默认将内存提交视为成功。
    async fn persist(&self, write: &Write) -> PortResult<Receipts> {
        Ok(write
            .parts
            .keys()
            .map(|k| (k.clone(), Receipt::applied(k, write.revision)))
            .collect())
    }
    /// 查询结果未知的分片。未知状态下不能直接重发写请求。
    async fn lookup(&self, _commit_id: &str) -> PortResult<Receipts> {
        Ok(Receipts::new())
    }
    /// 释放本代资源。
    async fn close(&self) {}
}

/// 一代会话的内存上下文，无外部存储。
#[derive(Default)]
pub struct MemoryContext;
impl Context for MemoryContext {}

/// 受阶段期限约束的只读存活信号。失效后不得再提交外部副作用。
#[derive(Clone)]
pub struct Live(pub(crate) Arc<dyn Fn() -> bool + Send + Sync>);
impl Live {
    /// 当前阶段尚未取消或超时。
    pub fn active(&self) -> bool {
        (self.0)()
    }
}

/// 轮次结束时传给宿主的只读信息。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Completion {
    pub kind: String,
    pub prefix: String,
    pub winner: String,
    pub commit: String,
    pub revision: u64,
}

/// 单次回调的上下文。只携带 rail.request.* 和宿主明确允许的属性，执行副作用前须检查 live。
#[derive(Clone)]
pub struct HookContext<P> {
    pub scope: Scope,
    pub generation: u64,
    pub metadata: Attributes,
    pub live: Live,
    pub payload: P,
}

/// 用户输入的最终回执。
pub struct InvokeEnd {
    pub input: Input,
    pub terminal: Receipt,
}

/// 准备本轮所见的只读视图和剩余预算。
pub struct RoundStart {
    pub view: View,
    pub budget: Duration,
}

/// 模型结束时的实际输入、答复及已输出前缀。
pub struct ModelEnd {
    pub input: RoundInput,
    pub answer: Answer,
    pub prefix: String,
}

/// 轮次结束时的答复及提交信息，包含已打断的通知。
pub struct RoundEnd {
    pub input: RoundInput,
    pub answer: Answer,
    pub completion: Completion,
}

/// 一次模型尝试的失败信息。
pub struct ModelFaultInfo {
    pub input: RoundInput,
    pub attempt: u32,
    pub reason: String,
}

/// 安全降级的原始输入与失败原因。
pub struct FallbackInfo {
    pub view: View,
    pub input: Vec<Message>,
    pub reason: String,
}

/// 可选的分阶段钩子。选定后不再调用同一阶段的旧钩子，失败沿用引擎回退策略。
#[async_trait]
pub trait StageHooks: Send + Sync {
    /// 改写输入正文和可编辑属性，保留身份与预算。
    async fn before_invoke(&self, ctx: HookContext<Input>) -> PortResult<Input> {
        Ok(ctx.payload)
    }
    /// 观察本次调用的终态，不阻塞回执。
    async fn after_invoke(&self, _ctx: HookContext<InvokeEnd>) {}
    /// 准备本轮环境，不能替换视图身份。
    async fn before_round(&self, ctx: HookContext<RoundStart>) -> PortResult<View> {
        Ok(ctx.payload.view)
    }
    /// 模型调用前允许缩短预算及增补环境。
    async fn before_model_call(&self, ctx: HookContext<RoundInput>) -> PortResult<RoundInput> {
        Ok(ctx.payload)
    }
    /// 调整模型答复，不得改写已播报的前缀。
    async fn after_model_call(&self, ctx: HookContext<ModelEnd>) -> PortResult<Answer> {
        Ok(ctx.payload.answer)
    }
    /// 提交前处理答复；打断时仅作通知。
    async fn after_round(&self, ctx: HookContext<RoundEnd>) -> PortResult<Answer> {
        Ok(ctx.payload.answer)
    }
    /// 观察已经启动的模型尝试的失败。
    async fn on_model_exception(&self, _ctx: HookContext<ModelFaultInfo>) {}
    /// 生成不含工具调用的安全答复，默认保留原错误。
    async fn failure(&self, ctx: HookContext<FallbackInfo>) -> PortResult<Answer> {
        Err(PortError::invalid(ctx.payload.reason))
    }
}

/// 会话钩子。默认不改动输入输出，错误通过 PortError 表达。
#[async_trait]
pub trait Hooks: Send + Sync {
    /// 在装配时选择分阶段适配器。默认沿用原回调。
    fn stage_hooks(&self) -> Option<Arc<dyn StageHooks>> {
        None
    }
    /// 额外透传的业务属性。保留的身份、路由与系统字段会使装配失败。
    fn metadata_keys(&self) -> HashSet<String> {
        HashSet::new()
    }

    /// 请求被接受后调用一次，可改写正文和业务属性。query 由正文派生。
    /// 修改身份、路由、预算或保留属性，或回调失败、超时时，整次改写回退到原请求。
    async fn before_invoke(
        &self,
        _scope: &Scope,
        _generation: u64,
        input: Input,
    ) -> PortResult<Input> {
        Ok(input)
    }
    /// 只观察最终回执，不能阻塞回执发布。
    async fn after_invoke(
        &self,
        _scope: &Scope,
        _generation: u64,
        _input: Input,
        _terminal: Receipt,
    ) {
    }
    /// 观察已实际启动的模型尝试失败。
    async fn on_model_exception(&self, _input: RoundInput, _attempt: u32, _reason: String) {}
    /// 调整环境，不得更改轮次身份。
    async fn before_round(&self, view: View, _budget: Duration, _live: Live) -> PortResult<View> {
        Ok(view)
    }
    /// 可增加环境属性或缩短预算，不得替换冻结输入。
    async fn before_model_call(&self, input: RoundInput, _live: Live) -> PortResult<RoundInput> {
        Ok(input)
    }
    /// 在最终帧进入会话前处理答复，prefix 是已获准输出的前缀。
    async fn after_model_call(
        &self,
        _input: RoundInput,
        answer: Answer,
        _prefix: String,
        _live: Live,
    ) -> PortResult<Answer> {
        Ok(answer)
    }
    /// 提交前处理整轮答复。被打断时仅作通知。
    async fn after_round(
        &self,
        _input: RoundInput,
        answer: Answer,
        _completion: Completion,
        _live: Live,
    ) -> PortResult<Answer> {
        Ok(answer)
    }
    /// 返回安全降级答复，禁止创建工具计划。
    async fn failure(
        &self,
        _view: View,
        _input: Vec<Message>,
        reason: String,
    ) -> PortResult<Answer> {
        Err(PortError::invalid(reason))
    }
}
/// 默认钩子。
pub struct NoHooks;
impl Hooks for NoHooks {}

/// 预编译的钩子订阅链。相同优先级按注册顺序执行。
pub struct RailChain<R> {
    rules: Vec<Arc<R>>,
}

impl<R> RailChain<R> {
    /// 仅选择已订阅规则，校验标识和实例，按优先级从高到低排列。
    ///
    /// # Errors
    /// 返回空白标识、重复标识或重复规则实例的错误。
    pub fn compile(
        mut rules: Vec<Arc<R>>,
        subscribed: impl Fn(&R) -> bool,
        id: impl Fn(&R) -> &str,
        priority: impl Fn(&R) -> i32,
    ) -> PortResult<Self> {
        rules.retain(|r| subscribed(r));
        rules.sort_by_key(|r| std::cmp::Reverse(priority(r)));
        let mut names = HashSet::new();
        let mut instances = HashSet::new();
        for rule in &rules {
            let name = id(rule);
            if name.trim().is_empty() || !names.insert(name) || !instances.insert(Arc::as_ptr(rule))
            {
                return Err(PortError::invalid("duplicate or blank rail"));
            }
        }
        Ok(Self { rules })
    }

    /// 串行调用并合并补丁，在等待前后均检查当前轮的权限。
    ///
    /// # Errors
    /// 授权到期或某个调用、合并失败时立即停止，不执行后续规则。
    pub async fn run<T, P>(
        &self,
        mut value: T,
        live: &Live,
        invoke: impl for<'a> Fn(&'a R, &'a T) -> BoxFuture<'a, PortResult<P>>,
        merge: impl Fn(&R, T, P) -> PortResult<T>,
        stop: impl Fn(&T) -> bool,
    ) -> PortResult<T> {
        for rule in &self.rules {
            if !live.active() {
                return Err(PortError::invalid("rail authority expired"));
            }
            if stop(&value) {
                break;
            }
            let patch = invoke(rule, &value).await?;
            if !live.active() {
                return Err(PortError::invalid("rail authority expired"));
            }
            value = merge(rule, value, patch)?;
        }
        Ok(value)
    }
}

/// 接收只读匹配窗口的前置或竞速匹配器。
#[async_trait]
pub trait Matcher: Send + Sync {
    /// 返回命中、未命中或拒绝。失败策略由定义指定。
    async fn match_input(&self, input: RoundInput) -> PortResult<Match>;
}

/// 物理执行句柄。取消是请求，只有停止回执确认后才释放并发额度。
pub struct Handle {
    pub(crate) cancel: Arc<dyn Fn(String) + Send + Sync>,
    pub(crate) stopped: BoxFuture<'static, Receipt>,
}
impl Handle {
    /// 绑定取消入口和停止通知。STOPPED、APPLIED、NOT_STARTED 代表确认停止。
    pub fn new(
        cancel: impl Fn(String) + Send + Sync + 'static,
        stopped: impl std::future::Future<Output = Receipt> + Send + 'static,
    ) -> Self {
        Self {
            cancel: Arc::new(cancel),
            stopped: Box::pin(stopped),
        }
    }
    /// 在当前 Tokio 运行时启动可协作取消的任务，任务退出后才确认停止。
    ///
    /// # Panics
    /// 未进入 Tokio 运行时会触发 panic。
    pub fn spawn<F: std::future::Future<Output = ()> + Send + 'static>(
        run: impl FnOnce(CancellationToken) -> F,
    ) -> Self {
        let token = CancellationToken::new();
        let task = tokio::spawn(run(token.clone()));
        Self::new(move |_| token.cancel(), async move {
            let _ = task.await;
            Receipt::new("task", "STOPPED", "", 0)
        })
    }
    /// 发出取消请求。
    pub fn cancel(&self, reason: impl Into<String>) {
        (self.cancel)(reason.into());
    }
    /// 返回独立的取消回调，供异步宿主在等待物理停止期间继续接收取消。
    pub fn canceller(&self) -> Arc<dyn Fn(String) + Send + Sync> {
        self.cancel.clone()
    }
    /// 等待物理停止回执。
    pub async fn stopped(self) -> Receipt {
        self.stopped.await
    }
}

/// 仅绑定到本次模型尝试的回调。
#[derive(Clone)]
pub struct FrameSink {
    pub(crate) accept: Arc<dyn Fn(Frame) -> Receipt + Send + Sync>,
    pub(crate) fail: Arc<dyn Fn(String, bool) -> Receipt + Send + Sync>,
}
impl FrameSink {
    /// 发送一帧，关闭后返回 CLOSED。
    pub fn accept(&self, frame: Frame) -> Receipt {
        (self.accept)(frame)
    }
    /// 结束本次尝试并报告失败。
    pub fn fail(&self, reason: impl Into<String>, retryable: bool) -> Receipt {
        (self.fail)(reason.into(), retryable)
    }
}

/// 流式模型端口。
pub trait Model: Send + Sync {
    /// 启动模型并立即返回物理句柄，结果只通过 sink 报告。
    fn generate(&self, input: RoundInput, sink: FrameSink) -> Handle;
}

/// 只允许向已绑定调用报告事实。
#[derive(Clone)]
pub struct BoundCall(pub(crate) Arc<dyn Fn(Report) -> Receipt + Send + Sync>);
impl BoundCall {
    /// 将报告接收器绑定到一个调用。接收器应快速返回回执，不能阻塞网络事件的处理。
    pub fn new(receive: impl Fn(Report) -> Receipt + Send + Sync + 'static) -> Self {
        Self(Arc::new(receive))
    }

    /// 报告进度或最终事实，返回入队回执。
    pub fn report(&self, report: Report) -> Receipt {
        (self.0)(report)
    }
}
/// 调用前策略可以改写参数或直接提供未发送的本地结果。
pub enum PreparedCall {
    Execute(Call),
    Local(Report),
}

/// 对尚未向外发送的工具调用进行预处理。
pub struct ToolStart {
    pub execution: Execution,
}

/// 一个工具报告及本次投影的唯一编号。
pub struct ToolEnd {
    pub execution: Execution,
    pub fact: Report,
    pub projection_id: u64,
}

/// 工具尝试失败时的发送证据。
pub struct ToolFaultInfo {
    pub execution: Execution,
    pub evidence: SendEvidence,
    pub reason: String,
}

/// 已获准执行的有序操作。提交前仍须验证阶段存活。
pub struct ToolConfirm {
    pub execution: Execution,
    pub delivery: String,
    pub version: i64,
    pub projection_id: u64,
    pub effects: ToolEffects,
}

/// 只撤销匹配的投影授权，不取消远程工具。
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolRevocation {
    pub execution: Execution,
    pub delivery: String,
    pub version: i64,
    pub projection_id: u64,
}

/// 分阶段工具回调。工具的物理执行仍由原 Tools 端口负责。
#[async_trait]
pub trait StageTools: Send + Sync {
    /// 可改写参数或直接返回本地报告。
    async fn before_tool_call(&self, ctx: HookContext<ToolStart>) -> PortResult<PreparedCall> {
        Ok(PreparedCall::Execute(ctx.payload.execution.call))
    }
    /// 生成投影和有序动作。动作必须等确认后再执行。
    async fn after_tool_call(
        &self,
        ctx: HookContext<ToolEnd>,
    ) -> PortResult<(Report, ToolEffects)> {
        Ok((ctx.payload.fact, ToolEffects::new()))
    }
    /// 接收工具异常通知。
    async fn on_tool_exception(&self, _ctx: HookContext<ToolFaultInfo>) {}
    /// 只提交仍然有效的投影动作。
    fn confirm(&self, _ctx: HookContext<ToolConfirm>) -> PortResult<()> {
        Ok(())
    }
    /// 作废尚未确认的授权，不执行任何业务动作。
    fn revoke(&self, _revocation: ToolRevocation) {}
    /// 在工具组完整退役或提案放弃后释放宿主缓存。
    fn release_group(&self, _group_id: &str) {}
}

/// 提供工具目录、执行及结果投影的宿主端口。
#[async_trait]
pub trait Tools: Send + Sync {
    /// 装配时按工具端口身份解析一次，未提供时沿用原回调。
    fn stage_tools(&self) -> Option<Arc<dyn StageTools>> {
        None
    }

    /// 原子刷新一个租户下的单一来源，工具名跨来源唯一。
    async fn refresh(&self, tenant: &str, source: &str) -> PortResult<HashMap<String, Policy>>;
    /// 启动前处理，禁止替换 call_id。
    async fn before_tool_call(
        &self,
        execution: &Execution,
        _live: Live,
    ) -> PortResult<PreparedCall> {
        Ok(PreparedCall::Execute(execution.call.clone()))
    }
    /// 启动工具，结果通过 bound 提交。返回的句柄负责物理停止。
    fn execute(&self, execution: Execution, bound: BoundCall) -> Handle;
    /// 报告工具执行异常，仅供观察。
    async fn on_tool_exception(
        &self,
        _execution: &Execution,
        _evidence: SendEvidence,
        _reason: &str,
    ) {
    }
    /// 投影展示内容，并返回需在身份验证后确认的有序动作。
    async fn after_tool_call(
        &self,
        _execution: &Execution,
        fact: Report,
        _live: Live,
    ) -> PortResult<(Report, ToolEffects)> {
        Ok((fact, ToolEffects::new()))
    }
    /// 只确认仍有效的投影。
    fn confirm(
        &self,
        _execution: &Execution,
        _delivery: &str,
        _version: i64,
        _actions: ToolEffects,
    ) -> PortResult<()> {
        Ok(())
    }
    /// 已接收最终结果，按接受顺序异步通知。
    async fn accepted(&self, _group: &str, _call_id: &str, _attempt: u32, _version: i64) {}
}

/// 按目标有序交付的文本通道。
#[async_trait]
pub trait Output: Send + Sync {
    /// 发送本段的下一块文本。seq 从 1 开始，回执仅确认本块。
    async fn send(&self, view: &View, seq: u64, text: String) -> PortResult<Receipt>;
    /// 结束已提交的段，cursor 为已授权块数，不重发正文。
    async fn seal(&self, view: &View, _cursor: u64, completion: &str) -> PortResult<Receipt> {
        Ok(Receipt::new(
            &view.origin_id,
            "APPLIED",
            completion,
            view.revision,
        ))
    }
    /// 通知技术故障造成的输出终止。
    async fn end(&self, view: &View, reason: &str) -> PortResult<Receipt> {
        Ok(Receipt::new(
            &view.origin_id,
            "APPLIED",
            reason,
            view.revision,
        ))
    }
}
/// DA 需要的委派回复通道。
#[async_trait]
pub trait Replies: Send + Sync {
    /// 返回与回复标识匹配的回执，未知状态可触发相同标识的重试。
    /// 单工具可呈现的进度在本地接纳工具结果后发送。终态抢先撤销投影时不再发送该进度。
    /// 不带预备文本的状态通知不等待本地结果处理。
    async fn reply(&self, reply: Reply) -> PortResult<Receipt>;
}

/// 可选的诊断回调，参数为会话代次、类别及原始事件。不能阻塞或重入会话。
pub type SessionDiagnostics = Arc<dyn Fn(u64, &str, serde_json::Value) + Send + Sync>;

/// 每次打开新代时调用的上下文工厂。
pub type ContextFactory = Arc<dyn Fn(&Scope, u64) -> Arc<dyn Context> + Send + Sync>;
/// 组装时固定的宿主端口。运行时只在显式打开会话时查找 scope。
#[derive(Clone)]
pub struct Bindings {
    pub hooks: Arc<dyn Hooks>,
    pub context_factory: ContextFactory,
    pub output: Arc<dyn Output>,
    pub model: Arc<dyn Model>,
    pub matchers: HashMap<String, Arc<dyn Matcher>>,
    pub executors: HashMap<String, Arc<dyn Tools>>,
    pub replies: Option<Arc<dyn Replies>>,
}
impl Bindings {
    /// 创建仅有模型和输出的本地内存配置，默认不安装工具或匹配器。
    pub fn new(model: Arc<dyn Model>, output: Arc<dyn Output>) -> Self {
        Self {
            hooks: Arc::new(NoHooks),
            context_factory: Arc::new(|_, _| Arc::new(MemoryContext)),
            output,
            model,
            matchers: HashMap::new(),
            executors: HashMap::new(),
            replies: None,
        }
    }
}
