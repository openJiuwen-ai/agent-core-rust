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

use async_trait::async_trait;
use serde_json::{Map, Value};

use crate::common::exception::BaseError;

use super::runtime::{FlushReport, MemoryRuntime, TurnInput};

/// The `**kwargs` the three calls carry (divergence 1).
///
/// Each id is optional: an absent one means "keep the provider's current
/// value" (upstream's `kwargs.get(key, self._user_id)`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderCallContext {
    /// `user_id`.
    pub user_id: Option<String>,
    /// `scope_id`.
    pub scope_id: Option<String>,
    /// `session_id` — read by `initialize` and `sync_turn`, not by `prefetch`.
    pub session_id: Option<String>,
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
#[async_trait]
pub trait MemoryProvider: Send + Sync {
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

    // ═══════════ 插件化扩展：三个方法，全部带默认体 ═══════════
    //
    // 默认体什么都不做 ⇒ 现有 provider 一行不用改，行为与扩展前一致。

    /// 装配：数据目录与模型。rail 注册时（`init`）调一次；必须幂等。
    ///
    /// [`ProviderCallContext`] 只有三个 id，带不了路径和模型；这些在进程内不变，
    /// 所以单独经这里交一次，而不是每次调用都搬运。
    fn configure(&self, _runtime: &MemoryRuntime) -> Result<(), BaseError> {
        Ok(())
    }

    /// 交一圈对话的内容（助手回复、工具结果）。
    ///
    /// rail 在每次模型回复后（`AfterModelCall`）和整轮结束前（`AfterInvoke`，
    /// 带上本次攒下的工具结果）各调一次。默认不写记忆——写仍只发生在
    /// [`sync_turn`](Self::sync_turn)。
    async fn on_turn_end(
        &self,
        _ctx: &ProviderCallContext,
        _turn: &TurnInput,
    ) -> Result<(), BaseError> {
        Ok(())
    }

    /// 等后台写入落盘。rail 的 `drain()` 调它。
    ///
    /// 比 `shutdown` 可靠：调用方会**等**它返回，而 `uninit` 里的 `shutdown`
    /// 是后台任务，进程先退出时最后一批写入可能丢。
    async fn flush(&self) -> Result<FlushReport, BaseError> {
        Ok(FlushReport::default())
    }
}
