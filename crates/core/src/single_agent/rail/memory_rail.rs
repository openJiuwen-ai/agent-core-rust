//! 将外部记忆接入 ReActAgent：注册工具与静态提示词，调用前初始化，模型调用前召回，调用后同步。
//!
//! # 生命周期接线（方案 §3 C4）
//!
//! `AgentRail` 的钩子与 `MemoryProvider` 的生命周期方法按下面的表对齐。
//! 两侧都保留旧的 `prefetch` / `sync_turn` 兜底，所以"只实现了老接口"的
//! provider 行为不变。
//!
//! | `AgentRail` | 触发时机 | 调 provider |
//! |---|---|---|
//! | `init` | 注册 rail | `bind(&caps)` —— 进程级装配 |
//! | `before_invoke` | 每次 invoke | 会话切换检测 → `on_session_start` → `on_interaction_start` |
//! | `before_model_call` | 每个模型调用前 | 只消费注入队列（队列空时回落到 `prefetch`） |
//! | `after_model_call` | 每个模型调用后 | `on_turn_end` |
//! | `after_invoke` | 一次交互结束 | `on_interaction_end` |
//! | `uninit` | 反注册 rail | `on_session_close` + `dispose` + `shutdown` |
//! | `tools` / `tool_instances` | 注册时 | `get_tool_schemas` |
//! | `prompt_sections` | 注册时 | `system_prompt_block` + `system_prompt_section_name` |

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex as StdMutex,
};

use async_trait::async_trait;
use serde_json::{json, Map, Value};
use tokio::sync::Mutex;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::memory::external::{
    HostCapabilities, Injection, InteractionInput, InteractionSource, MemoryProvider,
    ProviderCallContext, SystemPromptBlock, TurnInput,
};
use crate::models::message::BaseMessage;
use crate::single_agent::prompt_builder::PromptSection;
use crate::single_agent::rail::{
    AgentCallbackContext, AgentRail, AgentRef, InvokeInputs, ModelCallInputs,
};
use crate::tools::tool_card::{Tool, ToolCard};

const PREFETCH_MARKER: &str = "openjiuwen_memory_prefetch";
const PREFETCH_TIMEOUT_SECS: u64 = 5;
const SYNC_FAILURE_THRESHOLD: u32 = 5;
const SYNC_COOLDOWN_SECS: u64 = 120;

struct SyncState {
    consecutive_failures: u32,
    breaker_until: Option<std::time::Instant>,
}

/// 当前会话的状态。会话切换时整体替换。
struct SessionSlot {
    session_id: String,
    /// `on_session_start` 返回的会话级注入，只在首次注入时带上。
    cached_block: Option<String>,
    data_root: Option<PathBuf>,
    /// 本轮最后一条用户文本，供 `on_interaction_end` 的默认实现使用。
    last_user_text: Option<String>,
}

/// 一个 rail 绑定一组 user/scope/session，并与它注册的工具共享 provider。
///
/// `session_id` 是**构造时的默认值**；运行期以 `InvokeInputs.conversation_id`
/// 为准（`react_agent` 已把 `session.get_session_id()` 填进去），因此一个 rail
/// 可以服务多个会话 —— 这也是旧实现"一个 rail 绑死一个 session"的修法。
pub struct MemoryRail {
    provider: Arc<dyn MemoryProvider>,
    user_id: String,
    scope_id: String,
    session_id: String,
    /// 进程级装配对象；由宿主在构造时给，`init` 时交给 provider。
    caps: HostCapabilities,
    /// `bind` 只做一次。
    bound: AtomicBool,
    initialized: AtomicBool,
    /// 本次 invoke 是否已经把交互注入放进队列。决定 `before_model_call`
    /// 要不要回落到旧的 `prefetch` 路径。
    interaction_staged: AtomicBool,
    session: StdMutex<Option<SessionSlot>>,
    /// 待注入的文本（FIFO）。`before_invoke` 入队，`before_model_call` 出队。
    queue: StdMutex<VecDeque<String>>,
    sync_state: Mutex<SyncState>,
}

impl MemoryRail {
    pub fn new(provider: Arc<dyn MemoryProvider>) -> Self {
        Self::with_identity(provider, "__default__", "__default__", "__default__")
    }

    pub fn with_identity(
        provider: Arc<dyn MemoryProvider>,
        user_id: impl Into<String>,
        scope_id: impl Into<String>,
        session_id: impl Into<String>,
    ) -> Self {
        Self {
            provider,
            user_id: user_id.into(),
            scope_id: scope_id.into(),
            session_id: session_id.into(),
            caps: HostCapabilities::new(),
            bound: AtomicBool::new(false),
            initialized: AtomicBool::new(false),
            interaction_staged: AtomicBool::new(false),
            session: StdMutex::new(None),
            queue: StdMutex::new(VecDeque::new()),
            sync_state: Mutex::new(SyncState {
                consecutive_failures: 0,
                breaker_until: None,
            }),
        }
    }

    /// 设置进程级装配对象。必须在注册 rail 之前调用。
    pub fn with_capabilities(mut self, caps: HostCapabilities) -> Self {
        self.caps = caps;
        self
    }

    pub fn provider(&self) -> &Arc<dyn MemoryProvider> {
        &self.provider
    }

    /// 会话收尾。rail 反注册时由 `uninit` 调；宿主也可以在会话真正结束时主动调。
    pub async fn on_session_end(&self, messages: &[Value]) -> Result<(), BaseError> {
        self.provider.on_session_end(messages).await
    }

    fn context(&self) -> ProviderCallContext {
        ProviderCallContext::new()
            .with_user_id(self.user_id.clone())
            .with_scope_id(self.scope_id.clone())
            .with_session_id(self.session_id.clone())
    }

    /// 以当前会话槽位构造调用上下文；没有槽位时退回构造默认值。
    fn context_for(&self, session_id: &str) -> ProviderCallContext {
        let (data_root, last_user_text) = self
            .session
            .lock()
            .ok()
            .and_then(|slot| {
                slot.as_ref().map(|s| (s.data_root.clone(), s.last_user_text.clone()))
            })
            .unwrap_or((None, None));
        let mut ctx = ProviderCallContext::new()
            .with_user_id(self.user_id.clone())
            .with_scope_id(self.scope_id.clone())
            .with_session_id(session_id)
            .with_timestamp_ms(current_unix_millis());
        if let Some(root) = data_root {
            ctx = ctx.with_data_root(root);
        }
        if let Some(text) = last_user_text {
            ctx = ctx.with_last_user_text(text);
        }
        ctx
    }

    /// 进程级装配：`bind` 一次。失败只记日志，下次 invoke 再试。
    fn ensure_bound(&self) -> bool {
        if self.bound.load(Ordering::Acquire) {
            return true;
        }
        match self.provider.bind(&self.caps) {
            Ok(()) => {
                self.bound.store(true, Ordering::Release);
                true
            }
            Err(error) => {
                log::warn!(
                    "[MEMORY_RAIL_BIND_FAILED] provider={} error={}",
                    self.provider.name(),
                    error.message()
                );
                false
            }
        }
    }

    async fn ensure_initialized(&self) {
        if self.initialized.load(Ordering::Acquire) || !self.provider.is_available() {
            return;
        }
        if self.provider.initialize(&self.context()).await.is_ok() {
            self.initialized.store(true, Ordering::Release);
        }
    }

    /// 会话切换检测：`conversation_id` 与槽位不一致时，先关旧会话再开新会话。
    async fn ensure_session(&self, session_id: &str) {
        let current = self
            .session
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().map(|s| s.session_id.clone()));
        if current.as_deref() == Some(session_id) {
            return;
        }

        // 关旧会话：失败只 warn（记忆是增强能力，不打断对话）。
        if let Some(previous) = current {
            let ctx = self.context_for(&previous);
            if let Err(error) = self.provider.on_session_close(&ctx).await {
                log::warn!(
                    "[MEMORY_RAIL_SESSION_CLOSE_FAILED] session={} error={}",
                    previous,
                    error.message()
                );
            }
        }

        // 开新会话。
        let ctx = self.context_for(session_id);
        let cached_block = match self.provider.on_session_start(&ctx).await {
            Ok(injection) if !injection.is_empty() => Some(injection.text),
            Ok(_) => None,
            Err(error) => {
                log::warn!(
                    "[MEMORY_RAIL_SESSION_START_FAILED] session={} error={}",
                    session_id,
                    error.message()
                );
                None
            }
        };
        if let Ok(mut slot) = self.session.lock() {
            *slot = Some(SessionSlot {
                session_id: session_id.to_string(),
                cached_block,
                data_root: ctx.data_root.clone(),
                last_user_text: None,
            });
        }
        // 会话变了，旧队列不该跨会话泄漏。
        if let Ok(mut queue) = self.queue.lock() {
            queue.clear();
        }
    }

    /// 记下本轮用户文本，供 `on_interaction_end` 的默认实现使用。
    fn note_user_text(&self, session_id: &str, text: &str) {
        if let Ok(mut slot) = self.session.lock() {
            if let Some(s) = slot.as_mut() {
                if s.session_id == session_id {
                    s.last_user_text = Some(text.to_string());
                }
            }
        }
    }

    fn drain_queue(&self) -> Vec<String> {
        self.queue
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default()
    }

    fn stage(&self, text: String) {
        if text.trim().is_empty() {
            return;
        }
        if let Ok(mut queue) = self.queue.lock() {
            queue.push_back(text);
        }
    }

    async fn prefetch_into_model_inputs(&self, ctx: &mut AgentCallbackContext<'_>) {
        let Ok(mut inputs) = serde_json::from_value::<ModelCallInputs>(ctx.inputs.clone()) else {
            return;
        };
        inputs.messages.retain(|message| {
            message
                .get("metadata")
                .and_then(|metadata| metadata.get(PREFETCH_MARKER))
                .is_none()
        });
        let query = last_user_text(&inputs.messages);
        if query.is_empty() {
            ctx.inputs = serde_json::to_value(inputs).unwrap_or(Value::Null);
            return;
        }
        let raw_context = match tokio::time::timeout(
            std::time::Duration::from_secs(PREFETCH_TIMEOUT_SECS),
            self.provider.prefetch(&query, &self.context()),
        )
        .await
        {
            Ok(Ok(value)) => value,
            _ => {
                ctx.inputs = serde_json::to_value(inputs).unwrap_or(Value::Null);
                return;
            }
        };
        if !raw_context.trim().is_empty() {
            let message = BaseMessage {
                role: "system".into(),
                content: Value::String(format!(
                    "<memory-context>\n[System note: recalled memory context from long-term memory, NOT new user input.]\n\n{}\n</memory-context>",
                    raw_context
                )),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: Some(json!({PREFETCH_MARKER: true, "provider": self.provider.name()})),
            };
            inputs
                .messages
                .insert(0, serde_json::to_value(message).unwrap_or(Value::Null));
        }
        ctx.inputs = serde_json::to_value(inputs).unwrap_or(Value::Null);
    }

    /// 把队列里的注入文本插进模型输入（每条单独一个 system message）。
    fn inject_staged(&self, ctx: &mut AgentCallbackContext<'_>) {
        let staged = self.drain_queue();
        if staged.is_empty() {
            return;
        }
        let Ok(mut inputs) = serde_json::from_value::<ModelCallInputs>(ctx.inputs.clone()) else {
            return;
        };
        inputs.messages.retain(|message| {
            message
                .get("metadata")
                .and_then(|metadata| metadata.get(PREFETCH_MARKER))
                .is_none()
        });
        for (index, text) in staged.into_iter().enumerate() {
            let message = BaseMessage {
                role: "system".into(),
                content: Value::String(format!(
                    "<memory-context>\n[System note: recalled memory context from long-term memory, NOT new user input.]\n\n{}\n</memory-context>",
                    text
                )),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: Some(json!({
                    PREFETCH_MARKER: true,
                    "provider": self.provider.name(),
                    "index": index,
                })),
            };
            inputs
                .messages
                .insert(0, serde_json::to_value(message).unwrap_or(Value::Null));
        }
        ctx.inputs = serde_json::to_value(inputs).unwrap_or(Value::Null);
    }

    async fn sync_after_invoke(&self, ctx: &AgentCallbackContext<'_>) {
        let Ok(inputs) = serde_json::from_value::<InvokeInputs>(ctx.inputs.clone()) else {
            return;
        };
        let Some(result) = inputs.result else {
            return;
        };
        let query = inputs
            .query
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_default();
        let assistant = extract_output(&result);
        if query.is_empty() || assistant.is_empty() {
            return;
        }
        let session_id = inputs
            .conversation_id
            .clone()
            .unwrap_or_else(|| self.session_id.clone());
        let call_ctx = self.context_for(&session_id);
        let mut state = self.sync_state.lock().await;
        if state
            .breaker_until
            .is_some_and(|until| until > std::time::Instant::now())
        {
            return;
        }
        if state.breaker_until.is_some() {
            state.breaker_until = None;
            state.consecutive_failures = 0;
        }
        let turn = TurnInput {
            assistant_text: Some(assistant),
            tool_results: Vec::new(),
            stop_reason: None,
        };
        let outcome = tokio::time::timeout(
            std::time::Duration::from_secs(PREFETCH_TIMEOUT_SECS),
            self.provider.on_interaction_end(&call_ctx, &turn),
        )
        .await;
        if matches!(outcome, Ok(Ok(()))) {
            state.consecutive_failures = 0;
            state.breaker_until = None;
        } else {
            state.consecutive_failures += 1;
            if state.consecutive_failures >= SYNC_FAILURE_THRESHOLD {
                state.breaker_until = Some(
                    std::time::Instant::now() + std::time::Duration::from_secs(SYNC_COOLDOWN_SECS),
                );
            }
        }
    }

    /// 模型轮次结束：把助手回复交给 provider 作为抽取上下文。
    async fn turn_end_after_model_call(&self, ctx: &AgentCallbackContext<'_>) {
        let Ok(inputs) = serde_json::from_value::<ModelCallInputs>(ctx.inputs.clone()) else {
            return;
        };
        let assistant = inputs
            .response
            .as_ref()
            .map(extract_output)
            .filter(|text| !text.is_empty());
        if assistant.is_none() {
            return;
        }
        let session_id = self.current_session_id();
        let call_ctx = self.context_for(&session_id);
        let turn = TurnInput {
            assistant_text: assistant,
            tool_results: Vec::new(),
            stop_reason: None,
        };
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(PREFETCH_TIMEOUT_SECS),
            self.provider.on_turn_end(&call_ctx, &turn),
        )
        .await;
    }

    fn current_session_id(&self) -> String {
        self.session
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().map(|s| s.session_id.clone()))
            .unwrap_or_else(|| self.session_id.clone())
    }

    /// 交互开始：召回并暂存注入文本。
    async fn stage_interaction_start(&self, ctx: &AgentCallbackContext<'_>) {
        let Ok(inputs) = serde_json::from_value::<InvokeInputs>(ctx.inputs.clone()) else {
            return;
        };
        let Some(query) = inputs.query.filter(|value| !value.trim().is_empty()) else {
            return;
        };
        let session_id = inputs
            .conversation_id
            .clone()
            .unwrap_or_else(|| self.session_id.clone());
        self.note_user_text(&session_id, &query);
        let call_ctx = self.context_for(&session_id);

        // 会话级注入只在首次交互时带上。
        let cached = self
            .session
            .lock()
            .ok()
            .and_then(|mut slot| slot.as_mut().and_then(|s| s.cached_block.take()));

        let input = InteractionInput {
            user_text: query,
            source: InteractionSource::Prompt,
            images: Vec::new(),
            turn_index: 0,
        };
        let injection = match tokio::time::timeout(
            std::time::Duration::from_secs(PREFETCH_TIMEOUT_SECS),
            self.provider.on_interaction_start(&call_ctx, &input),
        )
        .await
        {
            Ok(Ok(injection)) => injection,
            _ => Injection::default(),
        };

        let merged = combine_segments(cached, injection);
        match merged {
            Some(text) => {
                self.stage(text);
                self.interaction_staged.store(true, Ordering::Release);
            }
            None => self.interaction_staged.store(false, Ordering::Release),
        }
    }
}

/// 交互注入在前、会话注入在后，一段空行分隔。
fn combine_segments(session: Option<String>, interaction: Injection) -> Option<String> {
    let interaction = (!interaction.is_empty()).then_some(interaction.text);
    let session = session.filter(|text| !text.trim().is_empty());
    match (interaction, session) {
        (None, None) => None,
        (Some(i), None) => Some(i),
        (None, Some(s)) => Some(s),
        (Some(i), Some(s)) => Some(format!("{i}\n\n{s}")),
    }
}

fn current_unix_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

struct MemoryTool {
    card: ToolCard,
    provider: Arc<dyn MemoryProvider>,
    name: String,
}

#[async_trait]
impl Tool for MemoryTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke_inner(&self, inputs: Value) -> Result<Value, BaseError> {
        let args = inputs.as_object().cloned().unwrap_or_else(Map::new);
        let result = self
            .provider
            .handle_tool_call(&self.name, &args)
            .await
            .map_err(|error| build_error(StatusCode::AgentToolExecutionError, error.message()))?;
        serde_json::from_str(&result).or_else(|_| Ok(json!({"result": result})))
    }
}

#[async_trait]
impl AgentRail for MemoryRail {
    fn priority(&self) -> i32 {
        75
    }

    fn init(&mut self, _agent: &dyn AgentRef) {
        // 进程级装配的落点：注册 rail 时把宿主能力交给 provider。
        self.ensure_bound();
    }

    fn tools(&self) -> Vec<ToolCard> {
        self.provider
            .get_tool_schemas()
            .iter()
            .filter_map(schema_to_card)
            .collect()
    }

    fn tool_instances(&self) -> Vec<Arc<dyn Tool>> {
        self.provider
            .get_tool_schemas()
            .iter()
            .filter_map(|schema| {
                let name = schema.get("name").and_then(Value::as_str)?.to_string();
                let card = schema_to_card(schema)?;
                Some(Arc::new(MemoryTool {
                    card,
                    provider: Arc::clone(&self.provider),
                    name,
                }) as Arc<dyn Tool>)
            })
            .collect()
    }

    fn prompt_sections(&self) -> Vec<PromptSection> {
        let section_name = self.provider.system_prompt_section_name();
        match self.provider.system_prompt_block() {
            SystemPromptBlock::Text(block) if !block.trim().is_empty() => {
                vec![PromptSection::single("cn", section_name, block, 75)]
            }
            SystemPromptBlock::Localized(entries) => entries
                .into_iter()
                .map(|(language, block)| PromptSection::single(&language, section_name, block, 75))
                .collect(),
            SystemPromptBlock::Text(_) => Vec::new(),
        }
    }

    async fn before_invoke(&self, ctx: &AgentCallbackContext<'_>) {
        // ① 进程级装配（幂等，失败下轮再试）
        self.ensure_bound();
        // ② 旧路径的懒初始化：只实现了老接口的 provider 靠它
        self.ensure_initialized().await;

        // ③ 会话切换检测 + 会话开始
        let session_id = serde_json::from_value::<InvokeInputs>(ctx.inputs.clone())
            .ok()
            .and_then(|inputs| inputs.conversation_id)
            .unwrap_or_else(|| self.session_id.clone());
        self.ensure_session(&session_id).await;

        // ④ 交互开始：召回并暂存注入文本
        self.stage_interaction_start(ctx).await;
    }

    async fn before_model_call(&self, ctx: &AgentCallbackContext<'_>) {
        if !self.initialized.load(Ordering::Acquire) {
            return;
        }
        let mut local = AgentCallbackContext::new();
        local.inputs = ctx.inputs.clone();
        if self.interaction_staged.load(Ordering::Acquire) {
            // 新路径：消费 `on_interaction_start` 的注入
            self.inject_staged(&mut local);
            self.interaction_staged.store(false, Ordering::Release);
        } else {
            // 旧路径兜底：直接 prefetch（保持改动前行为）
            self.prefetch_into_model_inputs(&mut local).await;
        }
        crate::single_agent::rail_writeback::stash_inputs(local.inputs);
    }

    async fn after_model_call(&self, ctx: &AgentCallbackContext<'_>) {
        if self.initialized.load(Ordering::Acquire) {
            self.turn_end_after_model_call(ctx).await;
        }
    }

    async fn after_invoke(&self, ctx: &AgentCallbackContext<'_>) {
        if self.initialized.load(Ordering::Acquire) {
            self.sync_after_invoke(ctx).await;
        }
    }

    fn uninit(&mut self, _agent: &dyn AgentRef) {
        self.initialized.store(false, Ordering::Release);
        self.bound.store(false, Ordering::Release);
        self.interaction_staged.store(false, Ordering::Release);
        if let Ok(mut queue) = self.queue.lock() {
            queue.clear();
        }
        if let Ok(mut slot) = self.session.lock() {
            *slot = None;
        }

        let provider = Arc::clone(&self.provider);
        let ctx = self.context();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                // 会话收尾 → 进程级收尾 → 旧的 shutdown（保持兼容）
                let _ = provider.on_session_close(&ctx).await;
                if let Ok(report) = provider.dispose() {
                    if report.dropped_records > 0 {
                        log::warn!(
                            "[MEMORY_RAIL_DISPOSE_DROPPED] provider={} dropped={} flushed={} elapsed_ms={}",
                            provider.name(),
                            report.dropped_records,
                            report.flushed_records,
                            report.elapsed_ms
                        );
                    }
                }
                let _ = provider.shutdown().await;
            });
        }
    }
}

fn schema_to_card(schema: &Value) -> Option<ToolCard> {
    let name = schema.get("name").and_then(Value::as_str)?;
    if name.trim().is_empty() {
        return None;
    }
    let description = schema
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("");
    let parameters = schema
        .get("parameters")
        .cloned()
        .unwrap_or_else(|| json!({"type": "object"}));
    Some(
        ToolCard::new(&format!("external_memory_{name}"), name, description)
            .with_params(parameters),
    )
}

fn last_user_text(messages: &[Value]) -> String {
    messages
        .iter()
        .rev()
        .find(|message| message.get("role").and_then(Value::as_str) == Some("user"))
        .and_then(|message| message.get("content"))
        .and_then(content_to_text)
        .unwrap_or_default()
}

fn content_to_text(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return Some(text.to_string());
    }
    value.as_array().map(|parts| {
        parts
            .iter()
            .filter_map(|part| {
                (part.get("type").and_then(Value::as_str) == Some("text")).then(|| {
                    part.get("text")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
            })
            .collect::<Vec<_>>()
            .join(" ")
    })
}

fn extract_output(result: &Value) -> String {
    if let Some(text) = result.as_str() {
        return text.to_string();
    }
    for key in ["output", "message", "text", "content", "response"] {
        if let Some(value) = result.get(key) {
            if let Some(text) = value.as_str().filter(|text| !text.trim().is_empty()) {
                return text.to_string();
            }
            if let Some(text) = value
                .get("content")
                .and_then(Value::as_str)
                .filter(|text| !text.trim().is_empty())
            {
                return text.to_string();
            }
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::external::InMemoryMemoryProvider;
    use crate::models::tool_call::ToolCall;
    use crate::single_agent::ability::AbilityManager;
    use crate::single_agent::agent_card::AgentCard;
    use crate::single_agent::base::BaseAgent;
    use crate::single_agent::rail::{AgentCallbackContext, InvokeInputs, ModelCallInputs};
    use crate::single_agent::react_agent::ReActAgent;

    #[tokio::test]
    async fn provider_tools_prefetch_and_sync_follow_external_lifecycle() {
        let provider = Arc::new(InMemoryMemoryProvider::new());
        let rail = MemoryRail::with_identity(provider.clone(), "user-1", "scope-1", "session-1");
        let mut ctx = AgentCallbackContext::new();

        rail.before_invoke(&ctx).await;
        let tools = rail.tools();
        assert!(tools
            .iter()
            .any(|tool| tool.name() == "external_memory_search"));
        assert!(tools
            .iter()
            .any(|tool| tool.name() == "external_memory_remember"));

        let remember = rail
            .tool_instances()
            .into_iter()
            .find(|tool| tool.card().name() == "external_memory_remember")
            .expect("remember tool registered");
        let result = remember
            .invoke(json!({"content": "user prefers Rust examples"}))
            .await
            .expect("remember tool succeeds");
        assert_eq!(result["result"], "Fact stored.");

        ctx.inputs = serde_json::to_value(ModelCallInputs {
            messages: vec![
                json!({"role": "user", "content": "What examples does the user prefer?"}),
            ],
            tools: None,
            model_context: None,
            response: None,
        })
        .unwrap();
        rail.before_model_call(&ctx).await;
        crate::single_agent::rail_writeback::apply_pending_inputs(&mut ctx);
        assert!(ctx.inputs["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|message| {
                message["metadata"][PREFETCH_MARKER] == true
                    && message["content"]
                        .as_str()
                        .unwrap()
                        .contains("Rust examples")
            }));

        ctx.inputs = serde_json::to_value(InvokeInputs {
            query: Some("user prefers Rust examples".into()),
            query_payload: None,
            conversation_id: Some("session-1".into()),
            result: Some(json!({"output": "I will use Rust examples."})),
        })
        .unwrap();
        rail.after_invoke(&ctx).await;

        assert!(provider
            .prefetch("Rust examples", &ProviderCallContext::new())
            .await
            .unwrap()
            .contains("Rust examples"));
    }

    #[tokio::test]
    async fn react_agent_registers_and_executes_memory_tool() {
        let provider = Arc::new(InMemoryMemoryProvider::new());
        let rail = MemoryRail::with_identity(provider, "user-1", "scope-1", "session-1");
        let mut agent = ReActAgent::new(AgentCard::new("memory-agent", "Memory Agent", ""));

        BaseAgent::register_rail(&mut agent, Box::new(rail))
            .await
            .expect("memory rail registration");
        assert!(agent
            .ability_manager()
            .list_tool_info()
            .iter()
            .any(|tool| tool.name == "external_memory_search"));
        assert!(agent.prompt_builder().build().contains("External Memory"));

        let entry = agent
            .ability_manager()
            .execute_single_tool_call(
                &ToolCall::new(
                    "memory-call",
                    "external_memory_remember",
                    r#"{"content":"remember this fact"}"#,
                ),
                None,
                None,
            )
            .await
            .expect("registered memory tool executes");
        assert_eq!(entry.result["result"], "Fact stored.");
    }
}
