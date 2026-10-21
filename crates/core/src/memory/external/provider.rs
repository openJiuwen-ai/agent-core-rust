//! The port of `openjiuwen/core/memory/external/provider.py` (53 lines) — the
//! `MemoryProvider` interface the external memory backends implement.
//!
//! A provider is a *pluggable memory backend* the harness talks to through a
//! small, uniform surface: a name, an availability probe, tool schemas, a tool
//! dispatcher, a `prefetch`/`sync_turn` turn hook, and a system-prompt block.
//! This batch ports two implementations ([`super::openjiuwen_memory_provider`]
//! and, in Y24, `mem0_provider`); the other four upstream providers are cut
//! (D8, §1.4.4), so the interface is kept for them.
//!
//! # Divergences (documented)
//!
//! 1. The ABC's `**kwargs` are named: every call carries a
//!    [`ProviderCallContext`] holding the three ids the implementations read
//!    (`user_id` / `scope_id` / `session_id`) — upstream splats untyped
//!    `**kwargs` into the same three names.
//! 2. `str | dict[str, str]` for [`MemoryProvider::system_prompt_block`]
//!    becomes the [`SystemPromptBlock`] enum (`Text` default `""`).
//! 3. The ABC has no error channel: every upstream implementation catches its
//!    own exceptions and answers a JSON `{"error": …}` string. The port keeps
//!    that contract *and* gives the async methods a `Result` (§5.3's crate
//!    convention); the `openjiuwen` provider follows upstream and always
//!    answers `Ok` — the `Err` arm is there for a future provider that would
//!    rather surface a failure than encode it.

use std::collections::BTreeMap;
use std::path::PathBuf;

use async_trait::async_trait;
use serde_json::{Map, Value};

use super::capabilities::{HostCapabilities, MemoryModelPolicy};
use super::lifecycle_types::{DestroyReport, Injection, InteractionInput, TurnInput};
use crate::common::exception::BaseError;

/// The `**kwargs` the three calls carry (divergence 1).
///
/// Each id is optional: an absent one means "keep the provider's current
/// value" (upstream's `kwargs.get(key, self._user_id)`).
///
/// # 生命周期扩展（divergence 4）
///
/// 上游 ABC 只承载三个 id，因为它的 provider 都是 HTTP 转发壳 —— 目标服务
/// 自己知道数据在哪、用哪个模型。真引擎（`jiuwen-memory`）需要更多：
///
/// - `data_root`：引擎自己落盘，必须知道写哪。**没有它就无法打开存储**（G1）。
/// - `workspace`：宿主的工作目录，抽取时可作为上下文。
/// - `model`：本会话的模型策略，覆盖 [`HostCapabilities::model`]（G2）。
/// - `timestamp_ms`：宿主侧时间戳，Loom 封箱与记录时间戳要用。
/// - `last_user_text`：本轮最后一条用户文本。只服务于
///   [`MemoryProvider::on_interaction_end`] 的默认实现 —— 旧 provider 靠它
///   拼出 `sync_turn` 的入参。
///
/// 全部有默认值，`ProviderCallContext::new()` 与 `..Default::default()` 都仍然可用。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderCallContext {
    /// `user_id`.
    pub user_id: Option<String>,
    /// `scope_id`.
    pub scope_id: Option<String>,
    /// `session_id` — read by `initialize` and `sync_turn`, not by `prefetch`.
    pub session_id: Option<String>,

    // ── 生命周期扩展 ──
    /// 该会话的落盘根目录。覆盖 [`HostCapabilities::data_root`]。
    pub data_root: Option<PathBuf>,
    /// 会话工作目录（宿主给，可为 None）。
    pub workspace: Option<PathBuf>,
    /// 本会话的模型策略，覆盖 [`HostCapabilities::model`]。
    pub model: Option<MemoryModelPolicy>,
    /// 宿主侧时间戳（毫秒）。
    pub timestamp_ms: u64,
    /// 本轮最后一条用户文本（见类型文档）。
    pub last_user_text: Option<String>,
}

impl ProviderCallContext {
    /// An empty context — every id keeps its current value.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set `user_id`.
    pub fn with_user_id(mut self, user_id: impl Into<String>) -> Self {
        self.user_id = Some(user_id.into());
        self
    }

    /// Set `scope_id`.
    pub fn with_scope_id(mut self, scope_id: impl Into<String>) -> Self {
        self.scope_id = Some(scope_id.into());
        self
    }

    /// Set `session_id`.
    pub fn with_session_id(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = Some(session_id.into());
        self
    }

    /// 设置落盘根目录。
    pub fn with_data_root(mut self, data_root: impl Into<PathBuf>) -> Self {
        self.data_root = Some(data_root.into());
        self
    }

    /// 设置会话工作目录。
    pub fn with_workspace(mut self, workspace: impl Into<PathBuf>) -> Self {
        self.workspace = Some(workspace.into());
        self
    }

    /// 设置会话级模型策略。
    pub fn with_model(mut self, model: MemoryModelPolicy) -> Self {
        self.model = Some(model);
        self
    }

    /// 设置宿主侧时间戳（毫秒）。
    pub fn with_timestamp_ms(mut self, timestamp_ms: u64) -> Self {
        self.timestamp_ms = timestamp_ms;
        self
    }

    /// 记录本轮最后一条用户文本。
    pub fn with_last_user_text(mut self, text: impl Into<String>) -> Self {
        self.last_user_text = Some(text.into());
        self
    }
}

/// `str | dict[str, str]` — provider guidance as plain text or as a table of
/// localized variants (divergence 2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SystemPromptBlock {
    /// A single block of text; the ABC's default is the empty string.
    Text(String),
    /// Localized variants keyed by language code (`"cn"`, `"en"`).
    Localized(BTreeMap<String, String>),
}

impl Default for SystemPromptBlock {
    fn default() -> Self {
        Self::Text(String::new())
    }
}

impl SystemPromptBlock {
    /// Build a [`SystemPromptBlock::Localized`] from `(code, text)` pairs.
    pub fn localized<I, K, V>(entries: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        Self::Localized(
            entries
                .into_iter()
                .map(|(code, text)| (code.into(), text.into()))
                .collect(),
        )
    }

    /// The block as text, if it is one.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Localized(_) => None,
        }
    }
}

/// Python `MemoryProvider` (`provider.py:11`).
///
/// Only [`name`](Self::name), [`initialize`](Self::initialize),
/// [`get_tool_schemas`](Self::get_tool_schemas) and
/// [`handle_tool_call`](Self::handle_tool_call) are required; the rest have
/// upstream's default bodies.
///
/// # 生命周期扩展（divergence 4）
///
/// 上游 ABC 只有 `initialize` 一个"开始"信号、`shutdown` 一个"结束"信号，
/// 粒度对 HTTP 转发壳够用，对真引擎不够 —— 它需要区分**进程级**装配
/// （开存储、起后台线程）与**会话级**开局，也需要在每条用户消息、每个模型轮次
/// 上做事（召回注入、记录助手回复）。
///
/// 本 trait 因此新增 8 项，**全部带默认体**，且默认体一律委托到既有方法：
///
/// | 新增 | 默认体行为 | 对应引擎钩子 |
/// |---|---|---|
/// | [`bind`](Self::bind) | 空 | `on_runtime_start` |
/// | [`on_session_start`](Self::on_session_start) | `initialize` + 不注入 | `on_session_start` |
/// | [`on_interaction_start`](Self::on_interaction_start) | `prefetch(user_text)` | `on_interaction_start` |
/// | [`on_turn_start`](Self::on_turn_start) | 不注入 | `on_turn_start` |
/// | [`on_turn_end`](Self::on_turn_end) | 空 | `on_turn_end` |
/// | [`on_interaction_end`](Self::on_interaction_end) | `sync_turn(last_user, assistant)` | `on_interaction_end` |
/// | [`dispose`](Self::dispose) | 空 | `on_runtime_end` |
/// | [`system_prompt_section_name`](Self::system_prompt_section_name) | `"external_memory"` | —— |
///
/// 现有四个 provider（`OpenJiuwenMemoryProvider` / `Mem0MemoryProvider` /
/// `InMemoryMemoryProvider` / `HttpMemoryProvider`）**一行都不用改**：
/// 它们的 `initialize` / `prefetch` / `sync_turn` 会被默认体原样调用，
/// 行为与改动前逐字一致（含"任一为空就不写"的守卫）。
#[async_trait]
pub trait MemoryProvider: Send + Sync {
    // ═══════════════ 新增：进程级装配 ═══════════════

    /// 进程级装配。注册 rail 之前调一次；重复调用必须幂等。
    ///
    /// 与 [`initialize`](Self::initialize) 的分工：
    ///
    /// - `bind` = 装配（存储后端、模型调用器、配置快照）—— **进程级，一次**；
    /// - `initialize` = 开局（user / scope / session）—— **会话级，每会话一次**。
    ///
    /// 默认空实现 ⇒ 现有 provider 不用改。
    fn bind(&self, _caps: &HostCapabilities) -> Result<(), BaseError> {
        Ok(())
    }

    /// 进程级收尾。宿主退出前调一次；**必须幂等**。
    ///
    /// 与 [`shutdown`](Self::shutdown) 的区别：`shutdown` 在 rail `uninit` 时调
    /// （每个 rail 一次，可能多次）；`dispose` 是进程退出时调（只一次）。
    /// 默认空实现。
    ///
    /// 为什么必须显式：端侧为省体积会开 `panic="abort"`，异常退出时 `Drop`
    /// 不执行，有界刷盘只能靠这个调用。
    fn dispose(&self) -> Result<DestroyReport, BaseError> {
        Ok(DestroyReport::default())
    }

    // ═══════════════ 新增：会话级 ═══════════════

    /// 会话开始。返回会话级注入文本（如长期偏好），宿主缓存后整会话复用。
    ///
    /// 默认实现退化为 [`initialize`](Self::initialize)，不注入 ——
    /// 这让"只实现了老接口"的 provider 行为不变。
    async fn on_session_start(&self, ctx: &ProviderCallContext) -> Result<Injection, BaseError> {
        self.initialize(ctx).await?;
        Ok(Injection::default())
    }

    /// 会话结束。触发整理（若引擎编入了该能力）。
    ///
    /// 默认实现委托给 [`on_session_end`](Self::on_session_end)（传空消息列表），
    /// 保持旧语义。
    ///
    /// **必须容忍被调用多次** —— 宿主异常路径可能补发。
    async fn on_session_close(&self, _ctx: &ProviderCallContext) -> Result<(), BaseError> {
        Ok(())
    }

    // ═══════════════ 新增：交互级 ═══════════════

    /// 一条用户消息到达。返回本轮要注入的文本。
    ///
    /// **每一条用户消息调一次**（含 steer / follow_up），所以调用次数 ≥
    /// [`on_interaction_end`](Self::on_interaction_end) 的次数。
    ///
    /// 默认实现退化为 [`prefetch`](Self::prefetch)。
    async fn on_interaction_start(
        &self,
        ctx: &ProviderCallContext,
        input: &InteractionInput,
    ) -> Result<Injection, BaseError> {
        let text = self.prefetch(&input.user_text, ctx).await?;
        Ok(Injection::text_only(text))
    }

    /// 一次问答结束。触发本轮的异步写回。
    ///
    /// 默认实现退化为 [`sync_turn`](Self::sync_turn)，并保留既有守卫：
    /// 用户文本或助手文本任一为空就**不写**。
    async fn on_interaction_end(
        &self,
        ctx: &ProviderCallContext,
        turn: &TurnInput,
    ) -> Result<(), BaseError> {
        let user = ctx.last_user_text.as_deref().unwrap_or_default();
        let assistant = turn.assistant_text.as_deref().unwrap_or_default();
        if user.trim().is_empty() || assistant.trim().is_empty() {
            return Ok(());
        }
        self.sync_turn(user, assistant, ctx).await
    }

    // ═══════════════ 新增：模型轮次级 ═══════════════

    /// 模型轮次即将开始。多数场景不需要注入；默认返回空。
    async fn on_turn_start(&self, _ctx: &ProviderCallContext) -> Result<Injection, BaseError> {
        Ok(Injection::default())
    }

    /// 模型轮次结束。助手回复作为抽取上下文被记下。
    ///
    /// 默认空实现 —— 记录助手回复不需要同步落库。
    async fn on_turn_end(
        &self,
        _ctx: &ProviderCallContext,
        _turn: &TurnInput,
    ) -> Result<(), BaseError> {
        Ok(())
    }

    // ═══════════════ 新增：提示词段名 ═══════════════

    /// 静态提示词段的段名。默认 `"external_memory"`（与改动前一致）。
    ///
    /// 多个 provider 共存时段名会撞，因此让它可覆盖。
    fn system_prompt_section_name(&self) -> &str {
        "external_memory"
    }

    // ═══════════════ 原有 11 个方法，签名不变 ═══════════════

    /// `name` (property).
    fn name(&self) -> &str;

    /// `is_available()` — "configured and ready. No network calls."
    fn is_available(&self) -> bool;

    /// `async initialize(**kwargs)`.
    async fn initialize(&self, ctx: &ProviderCallContext) -> Result<(), BaseError>;

    /// `get_tool_schemas()` — the OpenAI-style tool descriptors.
    fn get_tool_schemas(&self) -> Vec<Value>;

    /// `async handle_tool_call(tool_name, args) -> str` — the answer is a JSON
    /// document (upstream encodes failures inside it).
    async fn handle_tool_call(
        &self,
        tool_name: &str,
        args: &Map<String, Value>,
    ) -> Result<String, BaseError>;

    /// `async prefetch(query, **kwargs) -> str` — text to prepend to a turn.
    async fn prefetch(&self, query: &str, ctx: &ProviderCallContext) -> Result<String, BaseError>;

    /// `async sync_turn(user_msg, assistant_msg, **kwargs)`.
    async fn sync_turn(
        &self,
        user_msg: &str,
        assistant_msg: &str,
        ctx: &ProviderCallContext,
    ) -> Result<(), BaseError>;

    /// `system_prompt_block()` — the ABC's default is `""`.
    fn system_prompt_block(&self) -> SystemPromptBlock {
        SystemPromptBlock::Text(String::new())
    }

    /// `async shutdown()` — the ABC's default does nothing.
    async fn shutdown(&self) -> Result<(), BaseError> {
        Ok(())
    }

    /// `async on_session_end(messages)` — the ABC's default does nothing.
    async fn on_session_end(&self, _messages: &[Value]) -> Result<(), BaseError> {
        Ok(())
    }

    /// `is_initialized` (property) — the ABC's default is `False`.
    fn is_initialized(&self) -> bool {
        false
    }
}
