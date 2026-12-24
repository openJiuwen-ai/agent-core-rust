use super::execution::{IterationLimitAction, ReActExecutionOptions, ToolFacts, TOOL_FACTS};
use async_trait::async_trait;
use futures::Stream;
use std::collections::HashMap;
use std::pin::Pin;
use std::sync::Arc;

use crate::agent_base::ability::{
    is_abort_rail_error, is_cancelled_error, tool_error_stage, AbilityManager, BaseAbilityManager,
    ToolExecutionOutcome, ToolRegistrationState, EXTRA_TOOL_DISPATCHED_KEY, EXTRA_TOOL_STAGE_KEY,
    RAIL_ERROR_KIND_CANCELLED, RAIL_ERROR_KIND_KEY, TOOL_STAGE_DISPATCH_UNKNOWN,
    TOOL_STAGE_RESULT_CONVERSION,
};
use crate::agent_base::agent_callback_manager::{AgentCallback, AgentCallbackManager};
use crate::agent_base::agent_card::AgentCard;
use crate::agent_base::base_agent::BaseAgent;
use crate::agent_base::prompt_builder::{PromptSection, SystemPromptBuilder};
use crate::agent_base::rail::{
    step_shortcut, AgentCallbackContext, AgentCallbackEvent, AgentCallbackFirer, AgentRail,
    InvocationContext, InvokeInputs, ModelCallInputs,
};
use crate::agent_base::react_config::ReActConfig;
use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::context::context_engine::ContextEngine;
use crate::context::model_context::{ModelContext, ModelContextMutationLog};
use crate::models::chunk::AssistantMessageChunk;
use crate::models::message::{AssistantMessage, BaseMessage, ToolMessage};
use crate::models::model::Model;
use crate::models::model_request_config::ModelClientConfig;
use crate::models::ToolCall;
use crate::session::session::{create_agent_session, Session};
use crate::session::stream::OutputSchema;
#[cfg(feature = "skills")]
use crate::skills::{GitHubTree, SkillUtil};
use crate::tools::tool_info::ToolInfo;

/// `ctx.extra` key marking that the current model step was answered by a rail
/// instead of the real LLM.
///
/// Observation-only: `AfterModelCall` rails read it to tell "the model really
/// ran" from "a `BeforeModelCall` rail supplied this response". `ctx` is reused
/// for a whole invoke and `extra` is never cleared per round, so a real call
/// must remove it (see `railed_model_call`) or later rounds would be misread.
const SKIPPED_BY_RAIL_KEY: &str = "llm.skipped_by_rail";

#[derive(Default)]
struct RailResourceLayer {
    tool_cards: Vec<crate::tools::tool_card::ToolCard>,
    tool_instances: Vec<Arc<dyn crate::tools::tool_card::Tool>>,
    prompt_sections: Vec<PromptSection>,
}

#[derive(Default)]
struct RailResourceRegistry {
    order: Vec<usize>,
    layers: HashMap<usize, RailResourceLayer>,
    tool_baselines: HashMap<String, ToolRegistrationState>,
    prompt_baselines: HashMap<String, Option<PromptSection>>,
}

/// C-03: derive the independent compression/summary client config from the main
/// client. All connection fields are preserved; only the client-level retry
/// budget is pinned to zero so the B3a loop is the single, observable retry
/// channel (no layered client × B3a amplification).
fn summary_client_config(base: &ModelClientConfig) -> ModelClientConfig {
    let mut client = base.clone();
    client.max_retries = 0;
    client
}

// Checkpoints are browser-visible. Preserve only known diagnostic categories,
// never arbitrary provider text, response bodies, or credential-bearing URLs.
fn durable_model_error_message(error: &BaseError) -> String {
    let detail = match error
        .params()
        .get("http_status")
        .and_then(serde_json::Value::as_u64)
    {
        Some(status) => format!(": HTTP {status}"),
        None => match error.message() {
            // 传输层失败的文字是写死的，但超时与拒连是两种残局：超时说明请求
            // 预算不够，拒连说明端点不可达。分类是模型客户端自定的固定串，带上
            // 才能在现场分清。
            "LLM transport failed" => match error
                .params()
                .get("transport_kind")
                .and_then(serde_json::Value::as_str)
            {
                Some(kind) => format!(": connection or timeout error ({kind})"),
                None => ": connection or timeout error".into(),
            },
            "No choices in LLM response" => ": response contains no choices".into(),
            "No message in LLM response choice" => ": response contains no message".into(),
            message if message.starts_with("Failed to parse LLM response:") => {
                ": invalid JSON response".into()
            }
            // 预算裁剪与流投递的失败文案是我们自己写死的固定串（不含 provider
            // 文本），丢掉就只剩 `model request failed (120004)`，分不清是上下文
            // 超预算、无法裁剪，还是流写不进去。
            message @ ("invalid request token budget"
            | "protected context and output reserve exceed token budget"
            | "cannot compact incomplete tool exchange"
            | "durable text reset failed"
            | "durable text delivery failed") => format!(": {message}"),
            _ => String::new(),
        },
    };
    let reason = match error
        .params()
        .get("provider_reason")
        .and_then(serde_json::Value::as_str)
    {
        Some("tool_generation_failed") => ": provider could not generate valid tool calls",
        Some("unsupported_parameter") => ": model does not support a request parameter",
        Some("invalid_tool_schema") => ": provider rejected a tool schema",
        Some("invalid_tool_history") => ": provider rejected tool-call history",
        Some("model_not_found") => ": configured model was not found",
        Some("context_length_exceeded") => ": model context limit exceeded",
        Some("content_policy_violation") => ": provider content policy rejected the request",
        _ => "",
    };
    format!("model request failed ({}){detail}{reason}", error.code())
}

/// W4-B (A0003 C2): a `ModelCallFailed` is retriable **by default**. The old
/// whitelist (`unwrap_or(false)`) turned every unannotated construction into a
/// zero-retry death sentence; from here on only an explicit
/// `retriable=false` keeps a model-call failure terminal. Other status codes
/// keep the historical default (`false`) so the flip stays scoped.
fn model_error_is_retriable(error: &BaseError) -> bool {
    error
        .params()
        .get("retriable")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or_else(|| error.status() == StatusCode::ModelCallFailed)
}

/// ReActAgent - Reasoning + Acting paradigm agent implementation.
///
/// ReAct loop: Reasoning -> Acting -> Observation -> Repeat
///
/// Input format: {"query": "...", "conversation_id": "..."}
/// Output format: {"output": "...", "result_type": "answer|error"}
pub struct ReActAgent {
    card: AgentCard,
    config: ReActConfig,
    ability_manager: BaseAbilityManager,
    prompt_builder: SystemPromptBuilder,
    llm: Option<Model>,
    llm_overridden: bool,
    context_engine: ContextEngine,
    /// Callback/rail registry. Absorbs java `BaseAgent.agentCallbackManager`
    /// (rails + standalone callbacks), dispatching in-process via
    /// [`AgentCallbackManager::execute`] (rust has no `Runner.callbackFramework()`
    /// global registry). Replaces the prior `rails: Vec<Box<dyn AgentRail>>` +
    /// hand-rolled `fire_tool_event` dispatch.
    callback_manager: AgentCallbackManager,
    /// Lazy-initialized skill registry. `None` until `lazy_init_skill` runs with
    /// a non-empty `sys_operation_id` (mirrors java `BaseAgent.skillUtil`).
    /// Compiled only with the `skills` feature (L2 / `full`).
    #[cfg(feature = "skills")]
    skill_util: Option<SkillUtil>,
    /// Rail-owned resources are stacked by registration order so unregistering
    /// one rail restores the next owner instead of deleting a same-name item.
    rail_resources: RailResourceRegistry,
    /// Process-local invocation extensions rebuilt through hooks after recovery.
    durable_invocation: Option<InvocationContext>,
    /// Optional custom tool dispatcher (python `self._ability_manager` when a
    /// subclass replaces it — e.g. `SupervisorAgent`'s `P2PAbilityManager`).
    ///
    /// Python's loop always reads `self._ability_manager`, so a subclass can
    /// swap the dispatcher by assigning the field. Rust's loop reads the
    /// concrete `ability_manager` field, so this is the injection point that
    /// expresses the same swap: when `Some`, the ReAct loop asks *it* for
    /// `list_tool_info` / `execute`; when `None` (every existing agent), the
    /// loop uses `ability_manager` exactly as before. Registration mutators
    /// (`add` / `add_tool`) keep going to `ability_manager` — the injected
    /// dispatcher is expected to delegate the non-agent path back to it (see
    /// `multi_agent`'s `P2PAbilityManager`).
    tool_dispatch: Option<Box<dyn AbilityManager>>,
    execution: Option<ReActExecutionOptions>,
}

#[derive(Clone, Copy)]
enum ReActMode {
    Invoke,
    Stream,
}

// 原入口沿用 Rust 的回调和历史契约，共享会话入口由宿主管理调用生命周期。
#[derive(Clone, Copy, PartialEq, Eq)]
enum TurnLifecycle {
    Legacy,
    SharedSession,
}

// 旧模型和回调的错误详情是宿主数据，只有显式扩展模式才解释取消标记。
#[derive(Clone, Copy)]
enum CancellationPolicy {
    TokenOnly,
    TokenOrMarker,
}

impl CancellationPolicy {
    fn recognizes(self, error: &BaseError) -> bool {
        matches!(self, Self::TokenOrMarker) && is_cancelled_error(error)
    }
}

// 原生入口独占本轮上下文。只有共享会话的回调能持有可写句柄。
// 完整工具轮次还需继续运行，保存时复制快照。最后一轮可以直接移交本地上下文。
#[derive(Clone)]
enum TurnContext<'a> {
    Local(Box<ModelContext>),
    Shared(&'a tokio::sync::Mutex<ModelContext>),
}

impl TurnContext<'_> {
    // 同步读取或修改，避免在调用模型、工具或其他回调时持锁。
    async fn access<T>(&mut self, f: impl FnOnce(&mut ModelContext) -> T) -> T {
        match self {
            Self::Local(context) => f(context),
            Self::Shared(shared) => f(&mut *shared.lock().await),
        }
    }

    async fn add_message(&mut self, message: BaseMessage) {
        match self {
            Self::Local(context) => context.add_message(message).await,
            Self::Shared(shared) => shared.lock().await.add_message(message).await,
        }
    }

    // 清理中断轮次和生成快照必须在同一次加锁内完成，避免回调插入未配对的消息。
    async fn into_snapshot(self, prepare: impl FnOnce(&mut ModelContext)) -> ModelContext {
        match self {
            Self::Local(mut local) => {
                prepare(&mut local);
                *local
            }
            Self::Shared(shared) => {
                let mut guard = shared.lock().await;
                prepare(&mut guard);
                guard.clone()
            }
        }
    }
}

enum FailedStep {
    Model,
    Tools,
}

enum TurnCheckpoint {
    Answer(TurnLifecycle),
    ToolRound(TurnLifecycle),
    Stopped,
    Interrupted(&'static str, Option<Arc<ToolFacts>>),
}

impl crate::agent_base::rail::AgentRef for ReActAgent {}

impl ReActAgent {
    pub fn new(card: AgentCard) -> Self {
        let config = ReActConfig::default();
        let mut context_engine = ContextEngine::new(config.context_engine_config.clone());
        context_engine.set_processor_specs(config.context_processors.clone());

        let mut agent = Self {
            card: card.clone(),
            config,
            ability_manager: BaseAbilityManager::new(),
            prompt_builder: SystemPromptBuilder::new(),
            llm: None,
            llm_overridden: false,
            context_engine,
            callback_manager: AgentCallbackManager::new(card.id()),
            #[cfg(feature = "skills")]
            skill_util: None,
            rail_resources: RailResourceRegistry::default(),
            durable_invocation: None,
            tool_dispatch: None,
            execution: None,
        };
        // java `BaseAgent` ctor calls `lazyInitSkill()`; with the default config
        // `sys_operation_id` is `None`, so this is a no-op here (parity).
        #[cfg(feature = "skills")]
        agent.lazy_init_skill();
        agent
    }

    pub fn with_config(card: AgentCard, config: ReActConfig) -> Self {
        let mut context_engine = ContextEngine::new(config.context_engine_config.clone());
        context_engine.set_processor_specs(config.context_processors.clone());

        let mut agent = Self {
            card: card.clone(),
            config,
            ability_manager: BaseAbilityManager::new(),
            prompt_builder: SystemPromptBuilder::new(),
            llm: None,
            llm_overridden: false,
            context_engine,
            callback_manager: AgentCallbackManager::new(card.id()),
            #[cfg(feature = "skills")]
            skill_util: None,
            rail_resources: RailResourceRegistry::default(),
            durable_invocation: None,
            tool_dispatch: None,
            execution: None,
        };
        // 字面量配置构造保留空提示词构建器，宿主调用 configure 时才应用模板。
        #[cfg(feature = "skills")]
        agent.lazy_init_skill();
        agent
    }

    /// Opt into explicit tool failures, retry callbacks and iteration limit handling.
    ///
    /// Pass `None` to restore serial execution and the original single-event
    /// callback contract. Options survive calls to [`Self::configure`].
    pub fn configure_execution(&mut self, options: Option<ReActExecutionOptions>) -> &mut Self {
        self.execution = options;
        self
    }

    /// Install a custom tool dispatcher (python: a subclass assigning
    /// `self._ability_manager`). The ReAct loop then asks it for
    /// `list_tool_info` / `execute` instead of the concrete
    /// `ability_manager`; see the `tool_dispatch` field docs for the contract.
    /// `None` (the default, and every pre-existing agent) keeps the old path.
    pub fn set_tool_dispatch(&mut self, dispatch: Box<dyn AbilityManager>) -> &mut Self {
        self.tool_dispatch = Some(dispatch);
        self
    }

    /// The installed custom dispatcher, if any.
    pub fn tool_dispatch(&self) -> Option<&dyn AbilityManager> {
        self.tool_dispatch.as_deref()
    }

    /// The installed custom dispatcher, mutably — lets a host keep registering
    /// abilities on a manager it moved into the loop (the `as_any_mut`
    /// downcast is the caller's job).
    pub fn tool_dispatch_mut(&mut self) -> Option<&mut (dyn AbilityManager + 'static)> {
        match self.tool_dispatch.as_mut() {
            Some(dispatch) => Some(&mut **dispatch),
            None => None,
        }
    }

    /// 替换配置并更新提示词、上下文引擎和技能注册表。
    /// 启用执行选项后，客户端或请求配置变化时将在下次调用重建自动创建的模型。
    /// 显式注入的模型仅在顶层服务商、密钥或地址变化时清除。
    pub fn configure(&mut self, config: ReActConfig) -> &mut Self {
        let old_config = std::mem::replace(&mut self.config, config);

        let provider_changed = old_config.model_provider != self.config.model_provider
            || old_config.api_key != self.config.api_key
            || old_config.api_base != self.config.api_base;
        // ensure_llm 同时捕获连接参数和请求默认值。显式注入的模型由调用方管理。
        let model_changed = old_config.model_client_config != self.config.model_client_config
            || old_config.model_config_obj != self.config.model_config_obj;
        if provider_changed || (self.execution.is_some() && !self.llm_overridden && model_changed) {
            self.set_llm(None);
        }

        // Rebuild context engine if its config changed.
        if old_config.context_engine_config != self.config.context_engine_config {
            self.context_engine = ContextEngine::new(self.config.context_engine_config.clone());
        }
        // (Re)apply processor specs so a configure() with new processors takes
        // effect on subsequently-created contexts.
        self.context_engine
            .set_processor_specs(self.config.context_processors.clone());

        // Reset skill registry if sys_operation_id changed.
        #[cfg(feature = "skills")]
        if old_config.sys_operation_id != self.config.sys_operation_id {
            self.lazy_init_skill();
        }

        self.rebuild_prompt_builder_from_config();

        self
    }

    /// Rebuild the prompt builder from the current config. Mirrors java
    /// `rebuildPromptBuilderFromConfig()`: collects the `system` role messages
    /// from `prompt_template` into an identity section, and constructs the
    /// builder with the config's `prompt_mode` (java 2-arg ctor
    /// `new SystemPromptBuilder(DEFAULT_LANGUAGE, promptMode)`).
    fn rebuild_prompt_builder_from_config(&mut self) {
        let system_content = self
            .config
            .prompt_template
            .iter()
            .filter_map(|msg| {
                if msg.get("role").and_then(|r| r.as_str()) == Some("system") {
                    msg.get("content").and_then(|c| c.as_str())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("\n\n");

        self.prompt_builder = SystemPromptBuilder::with_language_mode(
            crate::agent_base::prompt_builder::DEFAULT_LANGUAGE,
            &self.config.prompt_mode,
        );
        self.prompt_builder.add_section(PromptSection::single(
            "cn",
            "identity",
            system_content,
            10,
        ));
    }

    /// Lazy-init the skill registry from the config's `sys_operation_id`.
    /// Mirrors java `BaseAgent.lazyInitSkill()`: creates a `SkillUtil` on first
    /// sight of a non-empty sys op id, or updates the existing one's id.
    /// No-op when `sys_operation_id` is `None`.
    #[cfg(feature = "skills")]
    fn lazy_init_skill(&mut self) {
        let Some(sysop) = self.config.sys_operation_id.as_ref() else {
            return;
        };
        if sysop.is_empty() {
            return;
        }
        if let Some(util) = self.skill_util.as_mut() {
            util.set_sys_operation_id(sysop);
        } else {
            self.skill_util = Some(SkillUtil::new(sysop));
        }
    }

    /// 借用本 Agent 已加载的会话上下文，供宿主在两轮执行之间查询和编辑。
    ///
    /// 使用真实存储会话 ID。未加载或已清理时返回 `None`，不创建上下文。
    /// 编辑后应调用 [`Self::save_session_context`]，避免下一轮恢复时被旧检查点覆盖。
    pub fn session_context_mut(&mut self, session_id: &str) -> Option<&mut ModelContext> {
        self.context_engine.get_context_mut(session_id)
    }

    /// 将本 Agent 已加载的会话上下文写入该 Session 的检查点。未加载时不做操作。
    ///
    /// # Errors
    /// 检查点保存失败时返回原有会话错误，便于宿主决定是否重试。
    pub async fn save_session_context(&self, session: &Session) -> Result<(), BaseError> {
        self.context_engine.save_contexts(session).await
    }

    /// Forget the in-process conversation state for a session.
    pub fn clear_session_context(&mut self, session_id: &str) {
        self.context_engine.clear_context(session_id);
    }

    /// 保存 Host 已执行的完整工具轮次，不执行工具或调用模型。
    ///
    /// 消息必须为 user、assistant(tool_calls)、逐项 tool 回执、最终 assistant。
    /// request_id 在当前保留历史内幂等；Host 仍负责设备操作自身的幂等与授权。
    /// 使用本 Agent 相同的 Session/checkpointer，后续正常 invoke/stream 可恢复该轮。
    /// 返回 true 表示新增，false 表示同内容重复提交。
    /// # Errors
    /// 请求标识、消息配对无效、同标识内容冲突或检查点读取/保存失败。
    pub async fn commit_external_turn(
        &mut self,
        session: &Session,
        request_id: &str,
        mut messages: Vec<BaseMessage>,
    ) -> Result<bool, BaseError> {
        let invalid = |s: &str| build_error(StatusCode::SessionError, s);
        if request_id.trim().is_empty() || messages.len() < 4 {
            return Err(invalid(
                "external turn requires request_id and a complete tool turn",
            ));
        }
        if messages[0].role != "user"
            || messages[0]
                .content
                .as_str()
                .is_none_or(|s| s.trim().is_empty())
            || messages[1].role != "assistant"
            || messages.last().unwrap().role != "assistant"
            || messages
                .last()
                .unwrap()
                .content
                .as_str()
                .is_none_or(|s| s.trim().is_empty())
        {
            return Err(invalid("external turn roles/content are invalid"));
        }
        if messages[0]
            .tool_calls
            .as_ref()
            .is_some_and(|v| !v.is_empty())
            || messages
                .last()
                .unwrap()
                .tool_calls
                .as_ref()
                .is_some_and(|v| !v.is_empty())
        {
            return Err(invalid(
                "external turn user/final message cannot contain tool calls",
            ));
        }
        if messages[0].tool_call_id.is_some()
            || messages[1].tool_call_id.is_some()
            || messages.last().unwrap().tool_call_id.is_some()
        {
            return Err(invalid("only tool receipts may carry tool_call_id"));
        }
        let calls = messages[1].tool_calls.as_deref().unwrap_or_default();
        if calls.is_empty() || messages.len() != calls.len() + 3 {
            return Err(invalid("tool call/receipt count mismatch"));
        }
        let mut ids = std::collections::HashSet::new();
        for (call, receipt) in calls.iter().zip(&messages[2..messages.len() - 1]) {
            let id = call
                .id
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| invalid("tool call id is required"))?;
            let arguments: serde_json::Value = serde_json::from_str(&call.arguments)
                .map_err(|_| invalid("invalid tool arguments"))?;
            if !ids.insert(id)
                || call.name.trim().is_empty()
                || call.type_ != "function"
                || !arguments.is_object()
                || receipt.role != "tool"
                || receipt.tool_call_id.as_deref() != Some(id)
                || receipt
                    .name
                    .as_deref()
                    .is_some_and(|name| name != call.name)
                || receipt.tool_calls.as_ref().is_some_and(|v| !v.is_empty())
            {
                return Err(invalid("invalid tool call/receipt pairing"));
            }
        }
        for message in &mut messages {
            let mut metadata = message
                .metadata
                .take()
                .unwrap_or_else(|| serde_json::json!({}));
            let object = metadata
                .as_object_mut()
                .ok_or_else(|| invalid("message metadata must be an object"))?;
            object.insert("_ojw_external_turn".into(), serde_json::json!(request_id));
            message.metadata = Some(metadata);
        }
        let mut context = self.context_engine.recover_context(session).await?;
        let prior: Vec<_> = context
            .get_messages()
            .iter()
            .filter(|m| {
                m.metadata
                    .as_ref()
                    .and_then(|v| v.get("_ojw_external_turn"))
                    .and_then(|v| v.as_str())
                    == Some(request_id)
            })
            .cloned()
            .collect();
        if !prior.is_empty() {
            if prior == messages {
                return Ok(false);
            }
            return Err(invalid(
                "external request_id already committed with different content",
            ));
        }
        let previous = context.clone();
        context.add_messages(messages).await;
        self.context_engine
            .update_context(session.get_session_id(), context);
        if let Err(error) = self.context_engine.save_contexts(session).await {
            // 不把失败写入当作已提交；底层存储可能发生不确定写入，Host 不可因此重放设备操作。
            self.context_engine
                .update_context(session.get_session_id(), previous);
            return Err(error);
        }
        Ok(true)
    }

    /// Return the active LLM instance, or `None` when it has not been
    /// initialized. Mirrors java `peekLlm()`. Does NOT lazy-create (use
    /// [`Self::ensure_llm`] for the lazy-create path).
    pub fn peek_llm(&self) -> Option<&Model> {
        self.llm.as_ref()
    }

    /// Override the active LLM instance for subsequent model calls. Mirrors java
    /// `setLlm(Model)`: a `None` clears the override and lets the agent lazily
    /// rebuild from configuration on the next [`Self::ensure_llm`].
    pub fn set_llm(&mut self, llm: Option<Model>) {
        self.llm_overridden = llm.is_some();
        self.llm = llm;
    }

    /// Ensure the LLM is created (lazy-init from config), then drop the mutable
    /// borrow. Used by the railed model-call path, which must borrow `llm` AND
    /// `callback_manager` (as the firer) simultaneously as disjoint immutable
    /// field borrows - impossible while a `&mut self`-returning `get_llm()`
    /// borrow is outstanding. `ensure_llm` returns `()` so the mutable borrow
    /// ends here; callers then borrow `self.llm.as_ref()` + `&self.callback_manager`
    /// as two shared disjoint field borrows (split borrowing).
    fn ensure_llm(&mut self) -> Result<(), BaseError> {
        if self.llm.is_none() {
            let client_config = self.config.model_client_config.as_ref().ok_or_else(|| {
                build_error(
                    StatusCode::ModelServiceConfigError,
                    "model_client_config is required",
                )
            })?;
            let model_config = self.config.model_config_obj.clone().unwrap_or_default();
            self.llm = Some(Model::new(client_config.clone(), Some(model_config))?);
        }
        Ok(())
    }

    /// 回调载荷只暴露调用方的业务标识，原生记忆 rail 在业务标识缺失时仍可沿用会话键。
    fn bind_conversation_id(
        invocation: &mut InvocationContext,
        session: &Session,
    ) -> Option<String> {
        let public_id = invocation.conversation_id.clone().or_else(|| {
            invocation
                .query_payload
                .as_ref()?
                .get("conversation_id")?
                .as_str()
                .map(str::to_owned)
        });
        invocation.conversation_id = public_id
            .clone()
            .or_else(|| Some(session.get_session_id().to_owned()));
        public_id
    }

    /// 只使用本轮显式输入的字符串和记忆变量，避免把内部存储键带入提示词。
    fn system_prompt_for_turn(
        &self,
        ctx: &AgentCallbackContext<'_>,
        conversation_id: Option<&str>,
    ) -> String {
        let has_template = self
            .prompt_builder
            .get_section("identity")
            .is_some_and(|s| s.content.values().any(|text| text.contains("{{")));
        if !has_template {
            return self.prompt_builder.build();
        }
        fn extend_strings(
            fields: &mut serde_json::Map<String, serde_json::Value>,
            values: &serde_json::Map<String, serde_json::Value>,
        ) {
            for (key, value) in values {
                if value.is_string() {
                    fields.insert(key.clone(), value.clone());
                }
            }
        }
        let mut fields = serde_json::Map::new();
        if let Some(serde_json::Value::Object(input)) = &ctx.invocation.query_payload {
            extend_strings(&mut fields, input);
        } else if let Some(query) = &ctx.invocation.query {
            fields.insert("query".into(), query.clone().into());
        }
        if let Some(id) = conversation_id {
            fields.insert("conversation_id".into(), id.into());
        }
        if let Some(serde_json::Value::Object(variables)) = ctx.extra.get("memory_variables") {
            extend_strings(&mut fields, variables);
        }
        self.prompt_builder
            .build_for_turn(Some(&serde_json::Value::Object(fields)))
    }

    /// 与 rail 重建请求共用同一份本轮系统提示词，避免清理上下文后丢失变量值。
    fn build_messages_with(system_prompt: &str, context: &ModelContext) -> Vec<BaseMessage> {
        let mut messages = Vec::new();

        if !system_prompt.is_empty() {
            messages.push(BaseMessage {
                role: "system".to_string(),
                content: serde_json::Value::String(system_prompt.to_owned()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            });
        }

        for msg in context.get_messages() {
            messages.push(msg.clone());
        }

        messages
    }

    async fn begin_shared_context_tracking(
        shared_context: Option<&Arc<tokio::sync::Mutex<ModelContext>>>,
        inputs: &serde_json::Value,
    ) -> Option<serde_json::Value> {
        let shared = shared_context?;
        shared.lock().await.begin_mutation_tracking();
        // 仅当 Rail 能同时修改上下文与输入时，合并逻辑才需要原始消息。
        inputs.get("messages").cloned()
    }

    async fn finish_shared_context_tracking(
        shared_context: Option<&Arc<tokio::sync::Mutex<ModelContext>>>,
        system_prompt: Option<&str>,
    ) -> (ModelContextMutationLog, Option<Vec<BaseMessage>>) {
        let Some(shared) = shared_context else {
            return (ModelContextMutationLog::default(), None);
        };
        let mut guard = shared.lock().await;
        let log = guard.take_mutation_tracking();
        let rebuilt = if log.mutated {
            Some(match system_prompt {
                Some(prompt) => Self::build_messages_with(prompt, &guard),
                None => guard.get_messages().to_vec(),
            })
        } else {
            None
        };
        (log, rebuilt)
    }

    fn resolve_model_inputs_after_before_call(
        ctx: &mut AgentCallbackContext<'_>,
        fallback_messages: &[BaseMessage],
        fallback_tools: Option<&[ToolInfo]>,
        initial_inputs_messages: Option<&serde_json::Value>,
        mutation_log: ModelContextMutationLog,
        rebuilt_messages: Option<Vec<BaseMessage>>,
    ) -> Result<(Vec<BaseMessage>, Option<Vec<ToolInfo>>), BaseError> {
        let (mut effective_messages, tools) =
            Self::effective_model_inputs(ctx, fallback_messages, fallback_tools)?;
        if !mutation_log.mutated {
            return Ok((effective_messages, tools));
        }

        let inputs_messages_changed = ctx.inputs.get("messages") != initial_inputs_messages;
        let final_messages = if !inputs_messages_changed || mutation_log.cleared_or_replaced {
            rebuilt_messages.unwrap_or(effective_messages)
        } else {
            // 输入和上下文都被改写时，每个显式新增项最多抵消一条相同的追加。
            // 窗口淘汰只移除仍存在的旧消息，保留回调插入或替换的临时输入。
            let mut original = HashMap::new();
            if let Some(items) = initial_inputs_messages.and_then(|v| v.as_array()) {
                for value in items {
                    *original.entry(value).or_insert(0usize) += 1;
                }
            }
            let mut trimmed = HashMap::new();
            for message in mutation_log.trimmed {
                *trimmed
                    .entry(serde_json::to_value(message).unwrap_or_default())
                    .or_insert(0usize) += 1;
            }
            let mut added = HashMap::new();
            effective_messages.retain(|message| {
                let value = serde_json::to_value(message).unwrap_or_default();
                if let Some(count) = original.get_mut(&value).filter(|n| **n > 0) {
                    *count -= 1;
                    if let Some(left) = trimmed.get_mut(&value).filter(|n| **n > 0) {
                        *left -= 1;
                        return false;
                    }
                } else {
                    *added.entry(value).or_insert(0usize) += 1;
                }
                true
            });
            for message in mutation_log.appended {
                let value = serde_json::to_value(&message).unwrap_or_default();
                if let Some(count) = added.get_mut(&value).filter(|n| **n > 0) {
                    *count -= 1;
                } else {
                    effective_messages.push(message);
                }
            }
            effective_messages
        };

        if let Some(obj) = ctx.inputs.as_object_mut() {
            obj.insert(
                "messages".to_string(),
                serde_json::Value::Array(
                    final_messages
                        .iter()
                        .map(|m| serde_json::to_value(m).unwrap_or(serde_json::Value::Null))
                        .collect(),
                ),
            );
        }

        Ok((final_messages, tools))
    }

    // ---- Rail-wrapped model calls (singleagent 2b) -------------------------
    //
    // Port of java `callModel` / `railedModelCall` / `railedModelStreamCall`.
    // `RailExecutor::execute`'s `body_factory: impl Fn() -> Fut` bound (not
    // `FnMut`) prevents the body from mutably borrowing `ctx` to stash the
    // response (a lending-future constraint in stable Rust) - the same issue
    // duplexagent `react_loop.rs::railed_call_model` resolved by inlining the
    // before/body/after sequence. ReActAgent's firer IS bound (the callback
    // manager impls `AgentCallbackFirer`), so these inline the FULL retry /
    // on_exception semantics, not just the no-firer shortcut duplexagent takes.

    /// Stash a `ModelCallInputs` (messages + tools) onto `ctx.inputs` - the
    /// rail payload for BEFORE/AFTER_MODEL_CALL. Mirror java `callModel`'s
    /// `ctx.setInputs(ModelCallInputs.builder()...)`.
    fn prepare_model_call_inputs(
        ctx: &mut AgentCallbackContext<'_>,
        messages: &[BaseMessage],
        tools: &[ToolInfo],
    ) {
        let inputs = ModelCallInputs {
            messages: messages
                .iter()
                .map(|m| serde_json::to_value(m).unwrap_or(serde_json::Value::Null))
                .collect(),
            tools: if tools.is_empty() {
                None
            } else {
                Some(
                    tools
                        .iter()
                        .map(|t| serde_json::to_value(t).unwrap_or(serde_json::Value::Null))
                        .collect(),
                )
            },
            model_context: None,
            response: None,
        };
        ctx.inputs = serde_json::to_value(&inputs).unwrap_or(serde_json::Value::Null);
    }

    /// Stash the model response onto the `ModelCallInputs` in `ctx.inputs`
    /// (java `inputs.setResponse(aiMessage)`) so an AFTER_MODEL_CALL rail can
    /// read it. Round-trips through serde since `ctx.inputs` is a `Value`.
    fn stash_model_response(ctx: &mut AgentCallbackContext<'_>, response: &AssistantMessage) {
        if let Ok(mut inputs) = serde_json::from_value::<ModelCallInputs>(ctx.inputs.clone()) {
            inputs.response = serde_json::to_value(response).ok();
            ctx.inputs = serde_json::to_value(&inputs).unwrap_or(serde_json::Value::Null);
        }
    }

    /// Fire AFTER_MODEL_CALL (mirrors `RailExecutor::fire_after_safely`).
    async fn fire_after_model(
        ctx: &mut AgentCallbackContext<'_>,
        firer: Option<&dyn AgentCallbackFirer>,
    ) -> Result<(), BaseError> {
        ctx.fire_checked(AgentCallbackEvent::AfterModelCall, firer)
            .await
    }

    fn effective_model_inputs(
        ctx: &AgentCallbackContext<'_>,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<(Vec<BaseMessage>, Option<Vec<ToolInfo>>), BaseError> {
        if ctx.inputs.get("messages").is_none() {
            return Ok((messages.to_vec(), tools.map(|t| t.to_vec())));
        }
        let decode_error = |_| {
            build_error(
                StatusCode::AgentToolExecutionError,
                "Invalid model rail payload",
            )
        };
        let inputs: ModelCallInputs =
            serde_json::from_value(ctx.inputs.clone()).map_err(decode_error)?;
        let messages = inputs
            .messages
            .into_iter()
            .map(serde_json::from_value)
            .collect::<Result<Vec<_>, _>>()
            .map_err(decode_error)?;
        let tools = inputs
            .tools
            .map(|v| {
                v.into_iter()
                    .map(serde_json::from_value)
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()
            .map_err(decode_error)?;
        Ok((messages, tools))
    }

    fn effective_model_response(
        ctx: &AgentCallbackContext<'_>,
        original: AssistantMessage,
    ) -> Result<AssistantMessage, BaseError> {
        match ctx.inputs.get("response").filter(|v| !v.is_null()) {
            // 归一化与 `step_shortcut::supplied_model_response` 一致：rail 手写的
            // JSON 会原样存回 `ctx.inputs`，在这里再读一次时仍需补齐 role 与
            // 空 tool_call.id，否则补齐结果会在 stash 之后丢失。
            Some(value) => serde_json::from_value(value.clone())
                .map(step_shortcut::normalize_model_response)
                .map_err(|_| {
                    build_error(
                        StatusCode::AgentToolExecutionError,
                        "Invalid model rail response",
                    )
                }),
            None => Ok(original),
        }
    }

    /// Railed non-streaming model call - port of java `railedModelCall`.
    /// Inlines `RailExecutor.execute(BEFORE/AFTER/ON_EXCEPTION, body)` with the
    /// full retry loop (the firer is bound). Returns `Ok(None)` when a
    /// force-finish was requested before the body (Skipped), `Ok(Some(msg))` on
    /// success, `Err` when the body fails and no retry is requested.
    async fn railed_model_call(
        ctx: &mut AgentCallbackContext<'_>,
        llm: &Model,
        firer: Option<&dyn AgentCallbackFirer>,
        model_name: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        budget: Option<&crate::react_agent::runtime::budget::RequestBudget>,
    ) -> Result<Option<AssistantMessage>, BaseError> {
        Self::railed_model_call_inner(
            ctx,
            llm,
            firer,
            model_name,
            messages,
            tools,
            budget,
            None,
            CancellationPolicy::TokenOnly,
        )
        .await
    }

    async fn railed_model_call_inner(
        ctx: &mut AgentCallbackContext<'_>,
        llm: &Model,
        firer: Option<&dyn AgentCallbackFirer>,
        model_name: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        budget: Option<&crate::react_agent::runtime::budget::RequestBudget>,
        system_prompt: Option<&str>,
        cancellation: CancellationPolicy,
    ) -> Result<Option<AssistantMessage>, BaseError> {
        let shared_context = ctx.invocation.model_context.upgrade();
        let mut attempt: u32 = 0;
        loop {
            // Per-attempt reset (parity with RailExecutor::execute).
            let _ = ctx.consume_retry_request();
            ctx.retry_attempt = attempt;
            ctx.exception = None;

            let initial_inputs_messages =
                Self::begin_shared_context_tracking(shared_context.as_ref(), &ctx.inputs).await;
            let before_res = ctx
                .fire_checked(AgentCallbackEvent::BeforeModelCall, firer)
                .await;
            let (mutation_log, rebuilt_messages) =
                Self::finish_shared_context_tracking(shared_context.as_ref(), system_prompt).await;
            before_res?;
            // Drain a model-call rail's write-back force-finish (foreign rails
            // cannot mutate `ctx` directly — see
            // [`rail_writeback::stash_model_call_force_finish`]).
            crate::agent_base::rail_writeback::apply_model_call_force_finish(ctx);
            if ctx.has_force_finish_request() {
                Self::fire_after_model(ctx, firer).await?;
                return Ok(None); // Skipped (force-finish before body).
            }
            // A rail that wrote `inputs.response` has already answered this
            // step: return that answer and never reach `llm.invoke` below. The
            // early return is the skip mechanism — not a flag the body checks.
            if let Some(supplied) = step_shortcut::supplied_model_response(ctx)? {
                ctx.extra
                    .insert(SKIPPED_BY_RAIL_KEY.into(), serde_json::json!(true));
                // Let AfterModelCall rails read the response, and let them
                // rewrite it (`effective_model_response` re-reads it below).
                Self::stash_model_response(ctx, &supplied);
                Self::fire_after_model(ctx, firer).await?;
                // `Some`, not `None`: `None` means "the whole invoke stopped"
                // on the force-finish path; `Some` is "this round has a reply",
                // so the loop continues — tool calls still run, the next round
                // still happens.
                return Self::effective_model_response(ctx, supplied).map(Some);
            }
            // Clear a marker left by an earlier skipped round before the real
            // call: `ctx` outlives the round and `extra` is not reset.
            ctx.extra.remove(SKIPPED_BY_RAIL_KEY);
            let (mut messages, tools) = Self::resolve_model_inputs_after_before_call(
                ctx,
                messages,
                tools,
                initial_inputs_messages.as_ref(),
                mutation_log,
                rebuilt_messages,
            )?;
            if let Some(budget) = budget {
                let removed = budget
                    .fit(
                        &mut messages,
                        tools.as_deref().unwrap_or_default(),
                        model_name,
                    )
                    .map_err(|e| build_error(StatusCode::AgentPromptParamError, e.message))?;
                ctx.extra.insert(
                    "coding.compacted_messages".into(),
                    serde_json::to_value(
                        messages
                            .iter()
                            .filter(|message| {
                                message
                                    .metadata
                                    .as_ref()
                                    .and_then(|metadata| metadata.get("rail_transient"))
                                    .and_then(serde_json::Value::as_bool)
                                    != Some(true)
                            })
                            .collect::<Vec<_>>(),
                    )
                    .unwrap(),
                );
                ctx.extra
                    .insert("coding.removed_messages".into(), serde_json::json!(removed));
            }
            let request_config = budget.map(|b| {
                let mut config = llm.request_config().clone();
                config.max_tokens = Some(
                    config
                        .max_tokens
                        .unwrap_or(b.output_tokens)
                        .min(b.output_tokens),
                );
                config
            });
            let result = if budget.is_some() {
                llm.invoke_with_config(
                    model_name,
                    &messages,
                    tools.as_deref(),
                    request_config.as_ref(),
                )
                .await
            } else {
                llm.invoke(model_name, &messages, tools.as_deref()).await
            };
            match result {
                Ok(ai_message) => {
                    Self::stash_model_response(ctx, &ai_message);
                    Self::fire_after_model(ctx, firer).await?;
                    return Self::effective_model_response(ctx, ai_message).map(Some);
                }
                Err(e) if cancellation.recognizes(&e) => return Err(e),
                Err(e) => {
                    ctx.exception = Some(e.message().to_string());
                    ctx.fire_checked(AgentCallbackEvent::OnModelException, firer)
                        .await?;
                    // A rail-supplied fallback reply has already answered this
                    // step: swallow the error and continue on the success path.
                    // It outranks `request_retry` — a fallback is a terminal
                    // decision, a retry is "try again" (decision D4). A rail
                    // that wants "retry twice, then fall back" writes the
                    // response only once `retry_attempt` reaches its limit.
                    if let Some(supplied) = step_shortcut::supplied_model_response(ctx)? {
                        ctx.extra
                            .insert("model.exception.handled".into(), serde_json::json!(true));
                        Self::stash_model_response(ctx, &supplied);
                        Self::fire_after_model(ctx, firer).await?;
                        let message = Self::effective_model_response(ctx, supplied)?;
                        // Recovered: don't leak the exception to AfterInvoke.
                        ctx.exception = None;
                        return Ok(Some(message));
                    }
                    match ctx.consume_retry_request() {
                        None => {
                            Self::fire_after_model(ctx, firer).await?;
                            return Err(e);
                        }
                        Some(req) => {
                            if req.delay_seconds > 0.0 {
                                tokio::time::sleep(std::time::Duration::from_secs_f64(
                                    req.delay_seconds,
                                ))
                                .await;
                            }
                            attempt += 1;
                            // after fires at the end of THIS attempt (parity
                            // with java's finally running per iteration).
                            Self::fire_after_model(ctx, firer).await?;
                            continue;
                        }
                    }
                }
            }
        }
    }

    // 原流式入口和持久化循环只向 AfterModelCall 暴露原有字段。
    fn assistant_from_accumulated(
        accumulated: AssistantMessageChunk,
        lifecycle: TurnLifecycle,
    ) -> AssistantMessage {
        let mut message = AssistantMessage {
            content: accumulated
                .content
                .map(serde_json::Value::String)
                .unwrap_or(serde_json::Value::String(String::new())),
            tool_calls: accumulated.tool_calls,
            usage_metadata: accumulated.usage_metadata,
            finish_reason: accumulated.finish_reason,
            reasoning_content: accumulated.reasoning_content,
            ..AssistantMessage::new("")
        };
        if lifecycle == TurnLifecycle::SharedSession {
            message.prompt_token_ids = accumulated.prompt_token_ids;
            message.completion_token_ids = accumulated.completion_token_ids;
            message.logprobs = accumulated.logprobs;
            message.name = accumulated.name;
            message.metadata = accumulated.metadata;
            message.parser_content = accumulated.parser_content;
        }
        message
    }

    /// Railed streaming model call - port of java `railedModelStreamCall`.
    /// Drives the chunk stream (writing each chunk to the session stream +
    /// accumulating), wrapped in BEFORE/AFTER_MODEL_CALL + ON_MODEL_EXCEPTION
    /// with retry. The merged `AssistantMessage` is stashed as the response
    /// before AFTER_MODEL_CALL fires. Returns `Ok(None)` on force-finish skip.
    async fn railed_model_stream_call(
        ctx: &mut AgentCallbackContext<'_>,
        llm: &Model,
        firer: Option<&dyn AgentCallbackFirer>,
        session: &mut Session,
        model_name: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        budget: Option<&crate::react_agent::runtime::budget::RequestBudget>,
        text_sink: Option<&dyn crate::react_agent::runtime::ModelTextSink>,
    ) -> Result<Option<AssistantMessage>, BaseError> {
        Self::railed_model_stream_call_inner(
            ctx,
            llm,
            firer,
            session,
            model_name,
            messages,
            tools,
            budget,
            text_sink,
            None,
            TurnLifecycle::Legacy,
            CancellationPolicy::TokenOnly,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn railed_model_stream_call_inner(
        ctx: &mut AgentCallbackContext<'_>,
        llm: &Model,
        firer: Option<&dyn AgentCallbackFirer>,
        session: &Session,
        model_name: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        budget: Option<&crate::react_agent::runtime::budget::RequestBudget>,
        text_sink: Option<&dyn crate::react_agent::runtime::ModelTextSink>,
        system_prompt: Option<&str>,
        lifecycle: TurnLifecycle,
        cancellation: CancellationPolicy,
    ) -> Result<Option<AssistantMessage>, BaseError> {
        let shared_context = ctx.invocation.model_context.upgrade();
        let mut attempt: u32 = 0;
        loop {
            if attempt > 0 {
                if let Some(sink) = text_sink {
                    sink.reset().map_err(|_| {
                        build_error(
                            StatusCode::AgentPromptParamError,
                            "durable text reset failed",
                        )
                    })?;
                }
            }
            let _ = ctx.consume_retry_request();
            ctx.retry_attempt = attempt;
            ctx.exception = None;

            let initial_inputs_messages =
                Self::begin_shared_context_tracking(shared_context.as_ref(), &ctx.inputs).await;
            let before_res = ctx
                .fire_checked(AgentCallbackEvent::BeforeModelCall, firer)
                .await;
            let (mutation_log, rebuilt_messages) =
                Self::finish_shared_context_tracking(shared_context.as_ref(), system_prompt).await;
            before_res?;
            // Drain a model-call rail's write-back force-finish (see
            // `railed_model_call`).
            crate::agent_base::rail_writeback::apply_model_call_force_finish(ctx);
            if ctx.has_force_finish_request() {
                Self::fire_after_model(ctx, firer).await?;
                return Ok(None);
            }
            // Rail-supplied answer: skip the LLM, but still surface the text so
            // the client sees a reply (a skipped round otherwise streams
            // nothing). Same `Some`-not-`None` reasoning as `railed_model_call`.
            if let Some(supplied) = step_shortcut::supplied_model_response(ctx)? {
                let text = supplied.content_str();
                if !text.is_empty() {
                    if let Some(sink) = text_sink {
                        sink.text(&text).map_err(|_| {
                            build_error(
                                StatusCode::AgentPromptParamError,
                                "durable text delivery failed",
                            )
                        })?;
                    }
                    let _ = session.write_stream(OutputSchema::llm_output(&text)).await;
                }
                ctx.extra
                    .insert(SKIPPED_BY_RAIL_KEY.into(), serde_json::json!(true));
                Self::stash_model_response(ctx, &supplied);
                Self::fire_after_model(ctx, firer).await?;
                return Self::effective_model_response(ctx, supplied).map(Some);
            }
            ctx.extra.remove(SKIPPED_BY_RAIL_KEY);
            // Body: drain the chunk stream, writing each to the session stream
            // and accumulating into a merged AssistantMessage.
            let mut accumulated = AssistantMessageChunk::empty();
            let (mut messages, tools) = Self::resolve_model_inputs_after_before_call(
                ctx,
                messages,
                tools,
                initial_inputs_messages.as_ref(),
                mutation_log,
                rebuilt_messages,
            )?;
            if let Some(budget) = budget {
                let removed = budget
                    .fit(
                        &mut messages,
                        tools.as_deref().unwrap_or_default(),
                        model_name,
                    )
                    .map_err(|e| build_error(StatusCode::AgentPromptParamError, e.message))?;
                ctx.extra.insert(
                    "coding.compacted_messages".into(),
                    serde_json::to_value(
                        messages
                            .iter()
                            .filter(|message| {
                                message
                                    .metadata
                                    .as_ref()
                                    .and_then(|metadata| metadata.get("rail_transient"))
                                    .and_then(serde_json::Value::as_bool)
                                    != Some(true)
                            })
                            .collect::<Vec<_>>(),
                    )
                    .unwrap(),
                );
                ctx.extra
                    .insert("coding.removed_messages".into(), serde_json::json!(removed));
            }
            let request_config = budget.map(|b| {
                let mut config = llm.request_config().clone();
                config.max_tokens = Some(
                    config
                        .max_tokens
                        .unwrap_or(b.output_tokens)
                        .min(b.output_tokens),
                );
                config
            });
            let mut stream = if budget.is_some() {
                llm.stream_with_config(
                    model_name,
                    &messages,
                    tools.as_deref(),
                    request_config.as_ref(),
                )
            } else {
                llm.stream(model_name, &messages, tools.as_deref())
            };
            let mut stream_err: Option<BaseError> = None;
            use futures::StreamExt;
            while let Some(chunk_result) = stream.next().await {
                // Buffered streams can remain Ready for arbitrarily many chunks.
                // Yield before synchronous durable delivery so the enclosing
                // LeaseGuard can renew ownership and poll cancellation/deadlines.
                tokio::task::yield_now().await;
                match chunk_result {
                    Ok(chunk) => {
                        if let Some(content) = &chunk.content {
                            if let Some(sink) = text_sink {
                                sink.text(content).map_err(|_| {
                                    build_error(
                                        StatusCode::AgentPromptParamError,
                                        "durable text delivery failed",
                                    )
                                })?;
                            }
                            let _ = session
                                .write_stream(OutputSchema::llm_output(content))
                                .await;
                        }
                        if let Some(rc) = &chunk.reasoning_content {
                            let _ = session.write_stream(OutputSchema::llm_reasoning(rc)).await;
                        }
                        // usage_metadata is NOT emitted per-chunk (would
                        // over-count MODEL_CALL_END); accumulate + emit once
                        // after the stream closes (parity with prior behavior).
                        accumulated.add(&chunk);
                    }
                    Err(e) if cancellation.recognizes(&e) => return Err(e),
                    Err(e) => {
                        let _ = session.write_stream(OutputSchema::error(e.message())).await;
                        stream_err = Some(e);
                        break;
                    }
                }
            }

            match stream_err {
                None => {
                    // One llm_usage per LLM call (final accumulated usage).
                    if let Some(usage) = &accumulated.usage_metadata {
                        let _ = session.write_stream(OutputSchema::llm_usage(usage)).await;
                    }
                    let ai_message = Self::assistant_from_accumulated(accumulated, lifecycle);
                    Self::stash_model_response(ctx, &ai_message);
                    Self::fire_after_model(ctx, firer).await?;
                    return Self::effective_model_response(ctx, ai_message).map(Some);
                }
                Some(e) => {
                    ctx.exception = Some(e.message().to_string());
                    ctx.fire_checked(AgentCallbackEvent::OnModelException, firer)
                        .await?;
                    // Same fallback contract as `railed_model_call`: a
                    // rail-supplied reply swallows the error and outranks a
                    // retry request (decision D4).
                    if let Some(supplied) = step_shortcut::supplied_model_response(ctx)? {
                        ctx.extra
                            .insert("model.exception.handled".into(), serde_json::json!(true));
                        let text = supplied.content_str();
                        if !text.is_empty() {
                            if let Some(sink) = text_sink {
                                sink.text(&text).map_err(|_| {
                                    build_error(
                                        StatusCode::AgentPromptParamError,
                                        "durable text delivery failed",
                                    )
                                })?;
                            }
                            let _ = session.write_stream(OutputSchema::llm_output(&text)).await;
                        }
                        Self::stash_model_response(ctx, &supplied);
                        Self::fire_after_model(ctx, firer).await?;
                        let message = Self::effective_model_response(ctx, supplied)?;
                        ctx.exception = None;
                        return Ok(Some(message));
                    }
                    match ctx.consume_retry_request() {
                        None => {
                            Self::fire_after_model(ctx, firer).await?;
                            return Err(e);
                        }
                        Some(req) => {
                            if req.delay_seconds > 0.0 {
                                tokio::time::sleep(std::time::Duration::from_secs_f64(
                                    req.delay_seconds,
                                ))
                                .await;
                            }
                            attempt += 1;
                            Self::fire_after_model(ctx, firer).await?;
                            continue;
                        }
                    }
                }
            }
        }
    }

    /// Prepare context + railed non-streaming model call. Port of java
    /// `callModel`: builds messages, stashes `ModelCallInputs`, calls
    /// [`Self::railed_model_call`]. Resolves the LLM via [`Self::ensure_llm`]
    /// then borrows `llm` + `callback_manager` (firer) as disjoint fields
    /// (split borrowing - see [`Self::ensure_llm`]).
    async fn call_model(
        &mut self,
        ctx: &mut AgentCallbackContext<'_>,
        context: &mut TurnContext<'_>,
        tools: &[ToolInfo],
        system_prompt: &str,
        lifecycle: TurnLifecycle,
    ) -> Result<Option<AssistantMessage>, BaseError> {
        let messages = context
            .access(|current| Self::build_messages_with(system_prompt, current))
            .await;
        self.ensure_llm()?;
        let llm = self.llm.as_ref().expect("llm ensured");
        let firer: &dyn AgentCallbackFirer = &self.callback_manager;
        Self::prepare_model_call_inputs(ctx, &messages, tools);
        let model_name = self.config.model_name.clone();
        Self::railed_model_call_inner(
            ctx,
            llm,
            Some(firer),
            &model_name,
            &messages,
            Some(tools),
            None,
            Some(system_prompt),
            self.cancellation_policy(lifecycle),
        )
        .await
    }

    /// Prepare context + railed streaming model call. Port of java `callModel`
    /// (stream path). Same borrow-split as [`Self::call_model`].
    async fn call_model_stream(
        &mut self,
        ctx: &mut AgentCallbackContext<'_>,
        context: &mut TurnContext<'_>,
        tools: &[ToolInfo],
        session: &Session,
        system_prompt: &str,
        lifecycle: TurnLifecycle,
    ) -> Result<Option<AssistantMessage>, BaseError> {
        let messages = context
            .access(|current| Self::build_messages_with(system_prompt, current))
            .await;
        self.ensure_llm()?;
        let llm = self.llm.as_ref().expect("llm ensured");
        let firer: &dyn AgentCallbackFirer = &self.callback_manager;
        Self::prepare_model_call_inputs(ctx, &messages, tools);
        let model_name = self.config.model_name.clone();
        Self::railed_model_stream_call_inner(
            ctx,
            llm,
            Some(firer),
            session,
            &model_name,
            &messages,
            Some(tools),
            None,
            None,
            Some(system_prompt),
            lifecycle,
            self.cancellation_policy(lifecycle),
        )
        .await
    }

    /// Model half of the durable ReAct loop. Uses the same model, rail writeback,
    /// retry and streaming aggregation as the ordinary entry points. Tool batches
    /// are committed by runtime::react before they can produce side effects.
    /// Terminal success boundary. A callback may request continuation; failures,
    /// cancellations and interrupted tools do not emit this success event.
    pub(crate) async fn durable_after_invoke(
        &mut self,
        snapshot: &mut crate::react_agent::runtime::ExecutionSnapshot,
        output: &serde_json::Value,
    ) -> crate::react_agent::runtime::Result<Option<serde_json::Value>> {
        use crate::react_agent::runtime::{ErrorKind, RuntimeError};
        let mut ctx = self.durable_callback_context(snapshot).await?;
        ctx.inputs = serde_json::json!({"result": output});
        ctx.fire_checked(
            AgentCallbackEvent::AfterInvoke,
            Some(&self.callback_manager),
        )
        .await
        .map_err(|error| RuntimeError::new(ErrorKind::Provider, error.message().to_owned()))?;
        let decision = ctx.consume_force_finish();
        let result = decision.as_ref().map(|d| &d.result).unwrap_or(output);
        if let Some(error) = result.get("error") {
            if let Ok(error) = serde_json::from_value(error.clone()) {
                return Err(error);
            }
        }
        // Durable AfterInvoke callbacks may return feedback that asks the
        // runtime for another model step. This candidate is not a completed
        // invocation; the runtime emits InvokeCompleted only after it has
        // persisted an accepted terminal result.
        self.durable_invocation = Some(ctx.invocation);
        snapshot.react.as_mut().unwrap().callback_state = ctx.extra;
        Ok(decision.map(|d| d.result))
    }

    /// Emit the terminal completion hook for a result that the durable runtime
    /// has accepted and persisted as `Completed`.
    pub(crate) async fn durable_invoke_completed(
        &mut self,
        snapshot: &mut crate::react_agent::runtime::ExecutionSnapshot,
        output: &serde_json::Value,
    ) -> crate::react_agent::runtime::Result<()> {
        use crate::react_agent::runtime::{ErrorKind, RuntimeError};
        let mut ctx = self.durable_callback_context(snapshot).await?;
        ctx.inputs = serde_json::json!({"result": output});
        ctx.fire_checked(
            AgentCallbackEvent::InvokeCompleted,
            Some(&self.callback_manager),
        )
        .await
        .map_err(|error| RuntimeError::new(ErrorKind::Provider, error.message().to_owned()))?;
        self.durable_invocation = Some(ctx.invocation);
        snapshot.react.as_mut().unwrap().callback_state = ctx.extra;
        Ok(())
    }

    /// Recreate generic run-local hook bindings whenever a worker is rebuilt.
    async fn durable_callback_context(
        &mut self,
        snapshot: &crate::react_agent::runtime::ExecutionSnapshot,
    ) -> crate::react_agent::runtime::Result<AgentCallbackContext<'static>> {
        use crate::react_agent::runtime::{ErrorKind, RuntimeError};
        let position = snapshot.react.as_ref().unwrap();
        let mut ctx = AgentCallbackContext::new();
        ctx.extra = position.callback_state.clone();
        ctx.config = Some(serde_json::to_value(&self.config).unwrap_or_default());
        if let Some(invocation) = &self.durable_invocation {
            ctx.invocation = invocation.clone();
        } else {
            ctx.invocation.query = position.query.clone().or_else(|| {
                snapshot
                    .messages
                    .iter()
                    .rev()
                    .find(|m| m.role == "user")
                    .map(BaseMessage::content_str)
            });
            ctx.invocation.conversation_id = Some(snapshot.identity.session_id.clone());
            ctx.invocation.query_payload = position.query_payload.clone();
            ctx.inputs = serde_json::to_value(InvokeInputs {
                query: ctx.invocation.query.clone(),
                query_payload: ctx.invocation.query_payload.clone(),
                conversation_id: ctx.invocation.conversation_id.clone(),
                result: None,
            })
            .unwrap();
            ctx.fire_checked(
                AgentCallbackEvent::BeforeInvoke,
                Some(&self.callback_manager),
            )
            .await
            .map_err(|error| RuntimeError::new(ErrorKind::Provider, error.message().to_owned()))?;
            self.durable_invocation = Some(ctx.invocation.clone());
        }
        Ok(ctx)
    }

    pub(crate) fn isolate_runtime_tools(&mut self) {
        self.ability_manager.allow_global_tools(false);
    }

    /// C-03: independent client config for compression/summary model calls.
    ///
    /// The summary model must not inherit the main model's client-level retry
    /// budget: layering client retries under the B3a loop produced up to
    /// `client_attempts × B3a_attempts` HTTP calls and made the backoff blind
    /// to Retry-After. `max_retries = 0` makes the observable B3a loop the only
    /// retry channel for compression calls. `runtime_diagnostics` stays off on
    /// purpose (see `FullCompactProcessor::new`): overflow classification needs
    /// the provider body in the error message.
    pub(crate) fn summary_model_client_config(&self) -> Option<ModelClientConfig> {
        self.config
            .model_client_config
            .as_ref()
            .map(summary_client_config)
    }

    pub(crate) async fn durable_prepare_context(
        &self,
        snapshot: &mut crate::react_agent::runtime::ExecutionSnapshot,
        tools: &[ToolInfo],
        budget: &crate::react_agent::runtime::budget::RequestBudget,
        chain: &crate::react_agent::runtime::compression_chain::CompressionChainConfig,
        deadline: Option<tokio::time::Instant>,
    ) -> crate::react_agent::runtime::Result<bool> {
        crate::react_agent::runtime::context_pipeline::prepare(
            snapshot,
            tools,
            budget,
            &self.config.model_name,
            crate::context::processor::compressor::full_compact::FullCompactProcessorConfig {
                model: self.config.model_config_obj.clone(),
                model_client: self.summary_model_client_config(),
                ..Default::default()
            },
            chain,
            deadline,
        )
        .await
    }

    pub(crate) fn durable_model_name(&self) -> &str {
        &self.config.model_name
    }

    pub(crate) async fn durable_compact_context(
        &self,
        snapshot: &mut crate::react_agent::runtime::ExecutionSnapshot,
        tools: &[ToolInfo],
        budget: &crate::react_agent::runtime::budget::RequestBudget,
    ) -> crate::react_agent::runtime::Result<bool> {
        crate::react_agent::runtime::context_pipeline::compact(
            snapshot,
            tools,
            budget,
            &self.config.model_name,
            crate::context::processor::compressor::full_compact::FullCompactProcessorConfig {
                model: self.config.model_config_obj.clone(),
                model_client: self.summary_model_client_config(),
                ..Default::default()
            },
        )
        .await
    }

    /// Terminal error for a consumed force-finish. The rail fires a full
    /// payload (`{"error":{kind,message,retriable}}` — e.g. the budget gate's
    /// "model call budget exhausted"); surface it instead of the fixed
    /// Conflict text (v1-R1-06 / v2-R1-06). Only a missing or malformed
    /// payload falls back to the generic text (defends against rail version
    /// skew); a payload without `message` keeps its rail-provided kind and
    /// retriable with the generic text as the message.
    fn force_finish_error(
        ff: &crate::agent_base::rail::ForceFinishRequest,
        fallback: &str,
    ) -> crate::react_agent::runtime::RuntimeError {
        use crate::react_agent::runtime::{ErrorKind, RuntimeError};
        let Some(error) = ff.result.get("error") else {
            return RuntimeError::new(ErrorKind::Conflict, fallback);
        };
        RuntimeError {
            kind: error
                .get("kind")
                .and_then(|kind| serde_json::from_value::<ErrorKind>(kind.clone()).ok())
                .unwrap_or(ErrorKind::Conflict),
            message: error
                .get("message")
                .and_then(serde_json::Value::as_str)
                .filter(|message| !message.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| fallback.to_owned()),
            retriable: error
                .get("retriable")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
        }
    }

    pub(crate) async fn durable_model_step(
        &mut self,
        snapshot: &mut crate::react_agent::runtime::ExecutionSnapshot,
        tools: &[ToolInfo],
        streaming: bool,
        budget: &crate::react_agent::runtime::budget::RequestBudget,
        text_sink: Option<&dyn crate::react_agent::runtime::ModelTextSink>,
    ) -> crate::react_agent::runtime::Result<AssistantMessage> {
        use crate::react_agent::runtime::{ErrorKind, RuntimeError};
        self.ensure_llm()
            .map_err(|_| RuntimeError::new(ErrorKind::Provider, "model initialization failed"))?;
        self.llm.as_mut().unwrap().enable_runtime_diagnostics();
        let mut ctx = self.durable_callback_context(snapshot).await?;
        if let Some(ff) = ctx.consume_force_finish() {
            return Err(Self::force_finish_error(&ff, "callback stopped run"));
        }
        let messages = snapshot.messages.clone();
        Self::prepare_model_call_inputs(&mut ctx, &messages, tools);
        let llm = self.llm.as_ref().unwrap();
        let result = if streaming {
            let mut session = create_agent_session(
                Some(&snapshot.identity.session_id),
                Some(&snapshot.identity.agent_id),
            );
            // Durable runs publish text through the sink below. This private
            // session has no stream reader, so close its bounded channel before
            // the model can block on delivery of reasoning or output frames.
            drop(session.take_stream_rx());
            Self::railed_model_stream_call(
                &mut ctx,
                llm,
                Some(&self.callback_manager),
                &mut session,
                &self.config.model_name,
                &messages,
                Some(tools),
                Some(budget),
                text_sink,
            )
            .await
        } else {
            Self::railed_model_call(
                &mut ctx,
                llm,
                Some(&self.callback_manager),
                &self.config.model_name,
                &messages,
                Some(tools),
                Some(budget),
            )
            .await
        };
        if let Some(manifest) = ctx.extra.remove("coding.request_manifest") {
            if !snapshot.compression.is_object() {
                snapshot.compression = serde_json::json!({});
            }
            snapshot.compression["request_manifest"] = manifest;
        }
        if let Some(messages) = ctx.extra.remove("coding.compacted_messages") {
            snapshot.messages = serde_json::from_value(messages).map_err(|_| {
                RuntimeError::new(ErrorKind::InvalidInput, "invalid compacted history")
            })?;
            if !snapshot.compression.is_object() {
                snapshot.compression = serde_json::json!({});
            }
            let removed = ctx
                .extra
                .remove("coding.removed_messages")
                .and_then(|value| value.as_u64())
                .unwrap_or(0);
            let previous = snapshot.compression["removed_messages"]
                .as_u64()
                .unwrap_or(0);
            snapshot.compression["removed_messages"] = previous.saturating_add(removed).into();
        }
        if let Some(ff) = ctx.consume_force_finish() {
            return Err(Self::force_finish_error(&ff, "model callback stopped run"));
        }
        self.durable_invocation = Some(ctx.invocation);
        snapshot.react.as_mut().unwrap().callback_state = ctx.extra;
        result
            .map_err(|e| RuntimeError {
                kind: if matches!(
                    e.status(),
                    StatusCode::AgentPromptParamError
                        | StatusCode::ModelConfigError
                        | StatusCode::ModelInvokeParamError
                        | StatusCode::ModelServiceConfigError
                ) {
                    ErrorKind::InvalidInput
                } else {
                    ErrorKind::Provider
                },
                message: durable_model_error_message(&e),
                retriable: model_error_is_retriable(&e),
            })?
            .ok_or_else(|| RuntimeError::new(ErrorKind::Provider, "model returned no response"))
    }

    pub(crate) fn durable_initial_messages(&self, query: &str) -> Vec<BaseMessage> {
        let mut context = ModelContext::new("durable", u32::MAX);
        context.set_messages(vec![crate::react_agent::runtime::react::message(
            "user",
            query.into(),
        )]);
        Self::build_messages_with(&self.prompt_builder.build(), &context)
    }

    // 在下次调用模型前消费队列，与普通用户消息走同一个上下文处理流程。
    async fn inject_turn_steering(ctx: &AgentCallbackContext<'_>, context: &mut TurnContext<'_>) {
        let steering = ctx.drain_steering();
        if steering.is_empty() {
            return;
        }
        context
            .add_message(BaseMessage {
                role: "user".to_string(),
                content: serde_json::Value::String(format!("[STEERING] {}", steering.join("\n"))),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            })
            .await;
    }

    /// Core ReAct loop - invoke (non-streaming) mode.
    pub async fn react_loop_invoke(
        &mut self,
        session: &mut Session,
        query: &str,
    ) -> Result<serde_json::Value, BaseError> {
        self.react_loop_invoke_with_context(session, query, InvocationContext::default())
            .await
    }

    /// Invoke with stable caller metadata exposed to all rails.
    pub async fn react_loop_invoke_with_context(
        &mut self,
        session: &mut Session,
        query: &str,
        invocation: InvocationContext,
    ) -> Result<serde_json::Value, BaseError> {
        self.run_turn(
            session,
            query,
            invocation,
            ReActMode::Invoke,
            TurnLifecycle::Legacy,
        )
        .await
    }

    /// Invoke borrowing an `Arc`-shared `Session` (`&Session`, interior-mutable stream/state).
    ///
    /// Rails can access the writable turn context through `SHARED_MODEL_CONTEXT_KEY`.
    /// After admission, model and tool failures save interrupted history and run
    /// `AfterInvoke` with the original invocation inputs. A failed `BeforeInvoke`
    /// skips both persistence and `AfterInvoke` on all entry points.
    pub async fn react_loop_invoke_shared_session(
        &mut self,
        session: &Session,
        query: &str,
        invocation: InvocationContext,
    ) -> Result<serde_json::Value, BaseError> {
        self.run_turn(
            session,
            query,
            invocation,
            ReActMode::Invoke,
            TurnLifecycle::SharedSession,
        )
        .await
    }

    async fn run_turn(
        &mut self,
        session: &Session,
        query: &str,
        invocation: InvocationContext,
        mode: ReActMode,
        lifecycle: TurnLifecycle,
    ) -> Result<serde_json::Value, BaseError> {
        // 作用域只借用已固定的本轮任务，避免为同一个执行循环重复预留空间。
        let turn = self.run_scoped_turn(session, query, invocation, mode, lifecycle);
        tokio::pin!(turn);
        if crate::common::llm_task_scope::current_task_id().is_some() {
            return turn.await;
        }
        crate::common::llm_task_scope::bind_scope(Some(uuid::Uuid::new_v4().to_string()), turn)
            .await
    }

    fn cancellation_policy(&self, lifecycle: TurnLifecycle) -> CancellationPolicy {
        if lifecycle == TurnLifecycle::SharedSession || self.execution.is_some() {
            CancellationPolicy::TokenOrMarker
        } else {
            CancellationPolicy::TokenOnly
        }
    }

    fn cancellation_error(message: &str) -> BaseError {
        BaseError::Termination {
            status: StatusCode::RunnerTerminationError,
            message: message.into(),
            params: HashMap::from([(RAIL_ERROR_KIND_KEY.into(), RAIL_ERROR_KIND_CANCELLED.into())]),
        }
    }

    // 取消优先于尚未开始的业务调用和成功事件。
    async fn cancellable<T>(
        token: &tokio_util::sync::CancellationToken,
        work: impl std::future::Future<Output = Result<T, BaseError>>,
    ) -> Result<T, BaseError> {
        tokio::select! {
            biased;
            _ = token.cancelled() => Err(Self::cancellation_error("ReAct invocation cancelled")),
            result = work => result,
        }
    }

    async fn append_turn_query(context: &mut ModelContext, query: &str) {
        context.begin_turn();
        context
            .add_message(crate::react_agent::runtime::react::message(
                "user",
                query.into(),
            ))
            .await;
    }

    // 只清理本轮。每条工具结果只能使用一次，包括模型重复使用同一个 id 的情况。
    fn sanitize_incomplete_turn(
        messages: &[BaseMessage],
        start: usize,
        interruption: Option<&str>,
    ) -> Vec<BaseMessage> {
        let mut kept = messages[..start].to_vec();
        let mut turn = messages[start..].iter().peekable();
        while let Some(message) = turn.next() {
            if message.role == "tool" {
                continue;
            }
            let calls = message.tool_calls.as_deref().unwrap_or_default();
            if message.role != "assistant" || calls.is_empty() {
                kept.push(message.clone());
                continue;
            }

            let mut results = HashMap::<_, std::collections::VecDeque<_>>::new();
            while let Some(result) = turn.next_if(|item| item.role == "tool") {
                if let Some(id) = result.tool_call_id.as_deref().filter(|id| !id.is_empty()) {
                    results.entry(id).or_default().push_back(result);
                }
            }
            let matched: Vec<_> = calls
                .iter()
                .filter_map(|call| {
                    let result = results.get_mut(call.id.as_deref()?)?.pop_front()?;
                    Some((call, result))
                })
                .collect();
            if matched.is_empty() {
                continue;
            }
            let mut assistant = message.clone();
            if matched.len() != calls.len() {
                // 异常中断时丢弃不完整的工具组。主动停止则保留可确定归属的已完成调用。
                let mut ids = std::collections::HashSet::new();
                if interruption.is_some() || calls.iter().any(|call| !ids.insert(&call.id)) {
                    continue;
                }
                assistant.tool_calls =
                    Some(matched.iter().map(|(call, _)| (*call).clone()).collect());
            }
            kept.push(assistant);
            kept.extend(matched.into_iter().map(|(_, result)| result.clone()));
        }
        if let Some(marker) = interruption {
            if kept.len() > start && kept.last().is_some_and(|message| message.role == "user") {
                kept.push(crate::react_agent::runtime::react::message(
                    "assistant",
                    marker.into(),
                ));
            }
        }
        kept
    }

    // 中断时先清理不完整的工具对，再释放共享锁并写入检查点。
    async fn save_turn_context(
        &mut self,
        session: &Session,
        context: TurnContext<'_>,
        checkpoint: TurnCheckpoint,
    ) {
        let snapshot = context
            .into_snapshot(|context| {
                let messages = context.get_messages();
                let start = context.turn_start();
                let kept = match &checkpoint {
                    TurnCheckpoint::Interrupted(marker, Some(facts)) => {
                        facts.retain(messages, start, marker)
                    }
                    TurnCheckpoint::Interrupted(marker, None) => {
                        Self::sanitize_incomplete_turn(messages, start, Some(marker))
                    }
                    TurnCheckpoint::Stopped => {
                        Self::sanitize_incomplete_turn(messages, start, None)
                    }
                    TurnCheckpoint::Answer(_) | TurnCheckpoint::ToolRound(_) => return,
                };
                context.set_messages(kept);
            })
            .await;
        self.context_engine
            .update_context(session.get_session_id(), snapshot);
        if let Err(error) = self.context_engine.save_contexts(session).await {
            let stage = match checkpoint {
                TurnCheckpoint::Answer(TurnLifecycle::Legacy) => "answer",
                TurnCheckpoint::ToolRound(TurnLifecycle::Legacy) => "tool round",
                // 共享会话和中断快照不把宿主的存储错误详情写入日志。
                _ => {
                    log::warn!("ReAct checkpoint save failed: {}", error.code());
                    return;
                }
            };
            log::warn!(
                "checkpointer save ({}) failed for session {}: {}",
                stage,
                session.get_session_id(),
                error.message()
            );
        }
    }

    // 取消后给已启动的收尾回调留出清理时间。继续轮询同一个 future，避免重复派发。
    // 正常调用不设截止时间，回调自身返回的取消也适用同一上限。
    async fn fire_after_invoke(
        &self,
        ctx: &mut AgentCallbackContext<'_>,
        cancelled: bool,
    ) -> Result<(), BaseError> {
        const CANCEL_GRACE: std::time::Duration = std::time::Duration::from_secs(1);
        let token = ctx.invocation.cancellation_token();
        let cleanup = ctx.fire_checked(
            AgentCallbackEvent::AfterInvoke,
            Some(&self.callback_manager),
        );
        tokio::pin!(cleanup);
        if cancelled {
            // 同步完成的清理无需创建计时器，也可在没有时间驱动的运行时完成。
            if let std::task::Poll::Ready(result) = futures::poll!(&mut cleanup) {
                return result;
            }
        } else {
            tokio::select! {
                biased;
                result = &mut cleanup => return result,
                _ = token.cancelled() => {}
            }
        }
        tokio::time::timeout(CANCEL_GRACE, cleanup)
            .await
            .map_err(|_| {
                Self::cancellation_error("ReAct cancellation timed out waiting for AfterInvoke")
            })?
    }

    // 只有通过 BeforeInvoke 的调用才能进入收尾。中断收尾保留原始异常。
    async fn finish_failed_invoke(
        &mut self,
        ctx: &mut AgentCallbackContext<'_>,
        invoke_inputs: impl FnOnce() -> serde_json::Value,
        error: BaseError,
        session: &Session,
        lifecycle: TurnLifecycle,
        step: FailedStep,
        context: TurnContext<'_>,
    ) -> BaseError {
        let cancelled = ctx.invocation.cancellation_token().is_cancelled()
            || self.cancellation_policy(lifecycle).recognizes(&error);
        let facts = ctx.invocation.get::<ToolFacts>(TOOL_FACTS);
        let retain_tools = matches!(step, FailedStep::Tools) && facts.is_some();
        if lifecycle == TurnLifecycle::SharedSession || cancelled || retain_tools {
            let marker = if cancelled {
                "[Request cancelled by user]"
            } else {
                "[Request interrupted by an unexpected error]"
            };
            self.save_turn_context(session, context, TurnCheckpoint::Interrupted(marker, facts))
                .await;
            ctx.inputs = invoke_inputs();
            ctx.exception = Some(error.message().to_owned());
        } else {
            // 原入口的工具失败直接返回，模型失败则按原回调顺序优先返回收尾错误。
            return match step {
                FailedStep::Tools => error,
                FailedStep::Model => self
                    .fire_after_invoke(ctx, cancelled)
                    .await
                    .err()
                    .unwrap_or(error),
            };
        }
        if let Err(cleanup) = self.fire_after_invoke(ctx, cancelled).await {
            log::warn!("AfterInvoke cleanup failed: {}", cleanup.code());
        }
        error
    }

    // 普通与流式调用共用同一结果。收尾回调可以覆盖结果，取消或收尾失败不能先发成功帧。
    async fn finish_successful_invoke(
        &self,
        ctx: &mut AgentCallbackContext<'_>,
        invoke_inputs: serde_json::Value,
        loop_result: Option<serde_json::Value>,
        stream: Option<&Session>,
        lifecycle: TurnLifecycle,
    ) -> Result<serde_json::Value, BaseError> {
        ctx.inputs = invoke_inputs;
        ctx.inputs["result"] = loop_result.clone().unwrap_or_default();
        self.fire_after_invoke(ctx, false).await?;
        let result = ctx
            .consume_force_finish()
            .map(|ff| ff.result)
            .or(loop_result);
        if lifecycle == TurnLifecycle::Legacy && result.is_none() {
            if let Some(session) = stream {
                let _ = session
                    .write_stream(OutputSchema::error("Max iterations reached"))
                    .await;
            }
        }
        let result = result.unwrap_or_else(|| {
            serde_json::json!({
                "output": "Max iterations reached without completion",
                "result_type": "error",
            })
        });
        ctx.inputs["result"] = result.clone();
        let cancellation = ctx.invocation.cancellation_token();
        Self::cancellable(
            &cancellation,
            ctx.fire_checked(
                AgentCallbackEvent::InvokeCompleted,
                Some(&self.callback_manager),
            ),
        )
        .await?;
        if let Some(session) = stream.filter(|_| lifecycle == TurnLifecycle::SharedSession) {
            let kind = if result.get("result_type").and_then(|v| v.as_str()) == Some("error") {
                "error"
            } else {
                "answer"
            };
            let _ = session
                .write_stream(OutputSchema::new(kind, 0, result.clone()))
                .await;
        }
        Ok(result)
    }

    async fn append_assistant(
        context: &mut TurnContext<'_>,
        message: &AssistantMessage,
        lifecycle: TurnLifecycle,
    ) {
        // 原入口只记录回答、工具调用和推理内容，避免将供应商附加字段带入后续请求。
        let (name, metadata) = match lifecycle {
            TurnLifecycle::Legacy => (None, None),
            TurnLifecycle::SharedSession => (message.name.clone(), message.metadata.clone()),
        };
        context
            .add_message(BaseMessage {
                role: "assistant".into(),
                content: message.content.clone(),
                name,
                tool_call_id: None,
                tool_calls: message.tool_calls.clone(),
                reasoning_content: message.reasoning_content.clone(),
                metadata,
            })
            .await;
    }

    async fn finish_iteration_limit(
        &mut self,
        ctx: &mut AgentCallbackContext<'_>,
        context: &mut TurnContext<'_>,
        prompt: &str,
        action: IterationLimitAction,
        lifecycle: TurnLifecycle,
    ) -> Result<serde_json::Value, BaseError> {
        let mut result = serde_json::json!({
            "output": "Max iterations reached without completion",
            "result_type": "error", "termination_reason": "max_iterations",
            "iterations_used": self.config.max_iterations, "max_iterations": self.config.max_iterations,
            "truncated_by_max_iterations": true,
            "finalization_attempted": false, "finalization_succeeded": false,
        });
        if action == IterationLimitAction::Error {
            return Ok(result);
        }
        {
            result["observations"] = context
                .access(|current| super::execution::observations(current))
                .await;
            if action == IterationLimitAction::ReturnObservations {
                return Ok(result);
            }
            let mut instruction = crate::react_agent::runtime::react::message("user",
                "The tool iteration limit has been reached. Do not call any more tools. Give a best-effort final answer using the evidence already collected. Clearly state any missing information or unfinished work.".into());
            instruction.metadata =
                Some(serde_json::json!({"_openjiuwen_message_source_kind":"iteration_limit"}));
            context.add_message(instruction).await;
        }
        // 最后一次请求只允许生成回答，即使模型再次请求工具也不再派发。
        result["finalization_attempted"] = true.into();
        ctx.extra
            .insert("_finalizing_max_iterations".into(), true.into());
        let answer = self.call_model(ctx, context, &[], prompt, lifecycle).await;
        ctx.extra.remove("_finalizing_max_iterations");
        if let Some(finish) = ctx.consume_force_finish() {
            return Ok(finish.result);
        }
        match answer {
            Err(error) if is_cancelled_error(&error) || is_abort_rail_error(&error) => {
                return Err(error)
            }
            Err(error) => result["finalization_error"] = error.message().into(),
            Ok(Some(message))
                if !message.has_tool_calls()
                    && !message.content_str().trim().is_empty()
                    && !message.content.is_null() =>
            {
                let reason = message
                    .finish_reason
                    .as_deref()
                    .unwrap_or_default()
                    .trim()
                    .to_ascii_lowercase();
                if matches!(
                    reason.as_str(),
                    "length" | "max_tokens" | "content_filter" | "error" | "failed"
                ) {
                    result["finalization_error"] =
                        format!("Finalization did not complete: {reason}").into();
                } else {
                    Self::append_assistant(context, &message, lifecycle).await;
                    result["result_type"] = "answer".into();
                    result["output"] = message.content;
                    result["finalization_succeeded"] = true.into();
                }
            }
            _ => {
                result["finalization_error"] =
                    "Finalization did not produce a tool-free answer".into()
            }
        }
        Ok(result)
    }

    async fn run_scoped_turn(
        &mut self,
        session: &Session,
        query: &str,
        mut invocation: InvocationContext,
        mode: ReActMode,
        lifecycle: TurnLifecycle,
    ) -> Result<serde_json::Value, BaseError> {
        let mut context = self.context_engine.recover_context(session).await?;
        Self::append_turn_query(&mut context, query).await;

        // 宿主可能将上次回调的元数据再次传入。每次调用只绑定自己的上下文。
        let shared;
        let mut context = match lifecycle {
            TurnLifecycle::Legacy => {
                invocation.model_context = Default::default();
                TurnContext::Local(Box::new(context))
            }
            TurnLifecycle::SharedSession => {
                shared = Arc::new(tokio::sync::Mutex::new(context));
                invocation.model_context = Arc::downgrade(&shared);
                TurnContext::Shared(&shared)
            }
        };
        let tools = active_dispatch(&self.ability_manager, &self.tool_dispatch).list_tool_info();

        invocation.query = Some(query.to_owned());
        let conversation_id = if lifecycle == TurnLifecycle::SharedSession {
            Self::bind_conversation_id(&mut invocation, session)
        } else {
            invocation.conversation_id = Some(session.get_session_id().to_owned());
            invocation.conversation_id.clone()
        };
        if self
            .execution
            .is_some_and(|opts| opts.retain_tool_facts_on_abort)
        {
            invocation.insert(TOOL_FACTS, Arc::new(ToolFacts::default()));
        }
        let mut ctx = AgentCallbackContext::new();
        ctx.config = Some(serde_json::to_value(&self.config).unwrap_or(serde_json::Value::Null));
        // 只保留可能被 Rail 改写的原始载荷。query 在收尾时按需重建，
        // 不在模型和工具执行期间常驻一份完整的 InvokeInputs 副本。
        let query_payload = invocation.query_payload.clone();
        let invoke_inputs = || {
            serde_json::to_value(InvokeInputs {
                query: Some(query.to_owned()),
                query_payload: query_payload.clone(),
                conversation_id: conversation_id.clone(),
                result: None,
            })
            .unwrap_or_default()
        };
        ctx.inputs = invoke_inputs();
        ctx.invocation = invocation;
        ctx.bind_steering_queue(None);

        let cancellation = ctx.invocation.cancellation_token();
        // 前置回调拒绝的请求尚未进入调用范围，不保存输入或触发 AfterInvoke。
        Self::cancellable(
            &cancellation,
            ctx.fire_checked(
                AgentCallbackEvent::BeforeInvoke,
                Some(&self.callback_manager),
            ),
        )
        .await?;

        // Early force-finish: a BeforeInvoke rail may short-circuit the invoke.
        let mut loop_result: Option<serde_json::Value> =
            ctx.consume_force_finish().map(|ff| ff.result);

        let mut final_checkpoint = None;
        if loop_result.is_none() {
            let system_prompt = if lifecycle == TurnLifecycle::SharedSession {
                self.system_prompt_for_turn(&ctx, conversation_id.as_deref())
            } else {
                self.prompt_builder.build()
            };
            for iteration in 0..self.config.max_iterations {
                match mode {
                    ReActMode::Invoke => log::info!(
                        "ReAct iteration {}/{}",
                        iteration + 1,
                        self.config.max_iterations
                    ),
                    ReActMode::Stream => log::debug!("react_loop_stream: iter={}", iteration),
                }

                // injectPendingSteering: drain any steering instructions queued
                // by a rail and inject them as a user message.
                Self::inject_turn_steering(&ctx, &mut context).await;

                // 流式模型负责逐片写入，两种入口共用取消、工具执行和检查点逻辑。
                let outcome = {
                    let call = async {
                        match mode {
                            ReActMode::Invoke => {
                                self.call_model(
                                    &mut ctx,
                                    &mut context,
                                    &tools,
                                    &system_prompt,
                                    lifecycle,
                                )
                                .await
                            }
                            ReActMode::Stream => {
                                self.call_model_stream(
                                    &mut ctx,
                                    &mut context,
                                    &tools,
                                    session,
                                    &system_prompt,
                                    lifecycle,
                                )
                                .await
                            }
                        }
                    };
                    tokio::pin!(call);
                    Self::cancellable(&cancellation, call).await
                };
                let model_outcome = match outcome {
                    Ok(o) => o,
                    Err(error) => {
                        return Err(self
                            .finish_failed_invoke(
                                &mut ctx,
                                invoke_inputs,
                                error,
                                session,
                                lifecycle,
                                FailedStep::Model,
                                context,
                            )
                            .await);
                    }
                };

                if let Some(ff) = ctx.consume_force_finish() {
                    if lifecycle == TurnLifecycle::SharedSession {
                        final_checkpoint = Some(TurnCheckpoint::Stopped);
                    }
                    loop_result = Some(ff.result);
                    break;
                }

                let ai_message = match model_outcome {
                    Some(msg) => msg,
                    // Skipped (force-finish before body) is handled above; if we
                    // reach here with None, treat as an empty answer.
                    None => {
                        loop_result = Some(serde_json::json!({
                            "output": "",
                            "result_type": "answer",
                        }));
                        break;
                    }
                };

                Self::append_assistant(&mut context, &ai_message, lifecycle).await;

                if !ai_message.has_tool_calls() {
                    if lifecycle == TurnLifecycle::Legacy && matches!(mode, ReActMode::Stream) {
                        // 旧流式接口在 AfterInvoke 前发布模型原始回答。
                        let _ = session
                            .write_stream(OutputSchema::answer(&ai_message.content_str()))
                            .await;
                    }
                    final_checkpoint = Some(TurnCheckpoint::Answer(lifecycle));
                    loop_result = Some(serde_json::json!({
                        "output": ai_message.content_str(),
                        "result_type": "answer",
                    }));
                    break;
                }

                // Execute tool calls.
                let tool_calls = ai_message.tool_calls.unwrap_or_default();

                log::debug!(
                    "{} tool_calls len={} iter={}",
                    match mode {
                        ReActMode::Invoke => "react_loop",
                        ReActMode::Stream => "react_loop_stream",
                    },
                    tool_calls.len(),
                    iteration
                );

                if let Some(facts) = ctx.invocation.get::<ToolFacts>(TOOL_FACTS) {
                    facts.clear();
                }
                // 只有模型请求了工具才分配批次调度和重试所需的任务空间。
                let batch = Box::pin(self.execute_tool_calls_batch(
                    &mut ctx,
                    &mut context,
                    session,
                    &tool_calls,
                    lifecycle,
                ));
                if let Err(error) = Self::cancellable(&cancellation, batch).await {
                    return Err(self
                        .finish_failed_invoke(
                            &mut ctx,
                            invoke_inputs,
                            error,
                            session,
                            lifecycle,
                            FailedStep::Tools,
                            context,
                        )
                        .await);
                }

                // 共享会话记录已完成的工具对，原入口保留上一个完整轮次的检查点。
                if let Some(ff) = ctx.consume_force_finish() {
                    if lifecycle == TurnLifecycle::SharedSession {
                        final_checkpoint = Some(TurnCheckpoint::Stopped);
                    }
                    loop_result = Some(ff.result);
                    break;
                }
                self.save_turn_context(
                    session,
                    context.clone(),
                    TurnCheckpoint::ToolRound(lifecycle),
                )
                .await;
            }
            if let (None, Some(options)) = (&loop_result, self.execution) {
                let exhausted = Box::pin(self.finish_iteration_limit(
                    &mut ctx,
                    &mut context,
                    &system_prompt,
                    options.on_max_iterations,
                    lifecycle,
                ));
                match Self::cancellable(&cancellation, exhausted).await {
                    Ok(value) => {
                        if options.on_max_iterations == IterationLimitAction::FinalAnswer {
                            final_checkpoint = Some(TurnCheckpoint::Answer(lifecycle));
                        }
                        loop_result = Some(value);
                    }
                    Err(error) => {
                        return Err(self
                            .finish_failed_invoke(
                                &mut ctx,
                                invoke_inputs,
                                error,
                                session,
                                lifecycle,
                                FailedStep::Model,
                                context,
                            )
                            .await)
                    }
                }
            }
        }

        if let Some(checkpoint) = final_checkpoint {
            self.save_turn_context(session, context, checkpoint).await;
        }
        let stream = matches!(mode, ReActMode::Stream).then_some(session);
        self.finish_successful_invoke(&mut ctx, invoke_inputs(), loop_result, stream, lifecycle)
            .await
    }

    /// Core ReAct loop - stream mode.
    pub async fn react_loop_stream(
        &mut self,
        session: &mut Session,
        query: &str,
    ) -> Result<serde_json::Value, BaseError> {
        self.react_loop_stream_with_context(session, query, InvocationContext::default())
            .await
    }

    /// Stream a request with stable caller metadata exposed to all rails.
    pub async fn react_loop_stream_with_context(
        &mut self,
        session: &mut Session,
        query: &str,
        invocation: InvocationContext,
    ) -> Result<serde_json::Value, BaseError> {
        self.run_turn(
            session,
            query,
            invocation,
            ReActMode::Stream,
            TurnLifecycle::Legacy,
        )
        .await
    }

    /// Stream borrowing an `Arc`-shared `Session` (`&Session`, interior-mutable stream/state).
    ///
    /// Uses the same failure lifecycle as [`Self::react_loop_invoke_shared_session`].
    pub async fn react_loop_stream_shared_session(
        &mut self,
        session: &Session,
        query: &str,
        invocation: InvocationContext,
    ) -> Result<serde_json::Value, BaseError> {
        self.run_turn(
            session,
            query,
            invocation,
            ReActMode::Stream,
            TurnLifecycle::SharedSession,
        )
        .await
    }

    fn tool_policy(&self, call: &ToolCall) -> Result<(bool, Option<String>), BaseError> {
        // 外部派发器可持有独立的工具表，只有执行目标能确定最终的并行约束。
        active_dispatch(&self.ability_manager, &self.tool_dispatch).tool_policy(call)
    }

    // 独占工具和重复资源结束当前并发组。串行模式也走同一条单次执行路径。
    async fn execute_tool_calls_batch(
        &self,
        ctx: &mut AgentCallbackContext<'_>,
        context: &mut TurnContext<'_>,
        session: &Session,
        tool_calls: &[ToolCall],
        lifecycle: TurnLifecycle,
    ) -> Result<(), BaseError> {
        let legacy_serial = lifecycle == TurnLifecycle::Legacy && self.execution.is_none();
        let mut group = Vec::new();
        let mut resources = std::collections::HashSet::new();
        for (index, call) in tool_calls.iter().enumerate() {
            let (parallel, resource) = if self
                .execution
                .is_some_and(|options| options.parallel_tool_calls)
                && tool_calls.len() > 1
            {
                self.tool_policy(call)?
            } else {
                (false, None)
            };
            if !group.is_empty()
                && (!parallel || resource.as_ref().is_some_and(|key| resources.contains(key)))
            {
                self.run_tool_group(ctx, context, session, &group).await?;
                if ctx.has_force_finish_request() {
                    return Ok(());
                }
                group.clear();
                resources.clear();
            }
            let job = ToolJob {
                // 原串行入口按 ID 回写。共享会话及显式执行策略按整批原位置合并。
                history_index: (!legacy_serial).then_some(index),
                call,
                resource,
            };
            if parallel {
                if let Some(key) = &job.resource {
                    resources.insert(key.clone());
                }
                group.push(job);
            } else {
                let progress = self.run_single_tool(ctx, context, session, &job).await?;
                // 嵌套回调可改写 ctx.event，停止阶段必须取自实际派发流程。
                // 原串行入口在后置回调结束时仍允许下一项收到前置通知。
                if progress == ToolProgress::StoppedBeforeDispatch
                    || (!legacy_serial && ctx.has_force_finish_request())
                {
                    return Ok(());
                }
            }
        }
        self.run_tool_group(ctx, context, session, &group).await
    }

    async fn run_single_tool(
        &self,
        ctx: &mut AgentCallbackContext<'_>,
        context: &mut TurnContext<'_>,
        session: &Session,
        job: &ToolJob<'_>,
    ) -> Result<ToolProgress, BaseError> {
        let result = self
            .run_tool(ctx, session, job, ToolRun::Serial(context))
            .await;
        // 原串行回调可在 AfterInvoke 读取末次工具异常和未消费的重试请求。
        if self.execution.is_some() {
            ctx.exception = None;
            ctx.consume_retry_request();
        }
        let Some(output) = result? else {
            return Ok(ToolProgress::StoppedBeforeDispatch);
        };
        output.commit(context, session, job).await;
        Ok(ToolProgress::Completed)
    }

    async fn run_tool_group(
        &self,
        ctx: &mut AgentCallbackContext<'_>,
        context: &mut TurnContext<'_>,
        session: &Session,
        group: &[ToolJob<'_>],
    ) -> Result<(), BaseError> {
        if group.is_empty() {
            return Ok(());
        }
        if let [job] = group {
            self.run_single_tool(ctx, context, session, job).await?;
            return Ok(());
        }

        // 组内提前结束只阻止尚未派发的调用，已经开始执行的工具仍需收尾。
        let stop = tokio_util::sync::CancellationToken::new();
        let slots = tokio::sync::watch::Sender::new(
            group
                .iter()
                .map(|job| ToolSlot::Pending {
                    name: job.call.name.clone(),
                    resource: job.resource.clone(),
                })
                .collect(),
        );
        let parent_extra = ctx.extra.clone();
        let runs = group.iter().enumerate().map(|(position, job)| {
            let slot = ToolDispatchSlot {
                slots: &slots,
                position,
                stop: &stop,
            };
            let mut child = AgentCallbackContext::new();
            child.extra = parent_extra.clone();
            child.invocation = ctx.invocation.clone();
            child.invocation_state = ctx.invocation_state.clone();
            child.config = ctx.config.clone();
            async move {
                let outcome = self
                    .run_tool(&mut child, session, job, ToolRun::Parallel(&slot))
                    .await;
                if outcome.is_err() || child.has_force_finish_request() {
                    slot.stop.cancel();
                }
                let finish = child.consume_force_finish();
                (outcome, child.extra, finish)
            }
        });
        let mut first_error = None;
        let outcomes = futures::future::join_all(runs).await;
        for (job, (result, extra, finish)) in group.iter().zip(outcomes) {
            match result {
                Err(e) => {
                    first_error.get_or_insert(e);
                }
                Ok(None) => continue,
                Ok(Some(output)) => {
                    output.commit(context, session, job).await;
                    // 仅合并相对父快照的变化，防止覆盖前项的写入或删除。
                    for key in parent_extra.keys() {
                        if !extra.contains_key(key) {
                            ctx.extra.remove(key);
                        }
                    }
                    for (key, value) in extra {
                        if parent_extra.get(&key) != Some(&value) {
                            ctx.extra.insert(key, value);
                        }
                    }
                    if !ctx.has_force_finish_request() {
                        if let Some(request) = finish {
                            ctx.request_force_finish(request.result);
                        }
                    }
                }
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    // 串行立即发帧，并行按原始顺序提交。回调、实际执行、重试和收尾的规则完全相同。
    async fn run_tool(
        &self,
        ctx: &mut AgentCallbackContext<'_>,
        session: &Session,
        job: &ToolJob<'_>,
        mut run: ToolRun<'_, '_>,
    ) -> Result<Option<ToolOutput>, BaseError> {
        let slot = match &run {
            ToolRun::Serial(_) => None,
            ToolRun::Parallel(slot) => Some(*slot),
        };
        let original = job.call;
        let call_id = original.id.as_deref().unwrap_or("");
        let original_args = tool_args(original);
        let original_json = tool_call_json(original);
        let mut output = ToolOutput::default();
        let mut attempt = 0;
        loop {
            let detailed = self.execution.is_some();
            if detailed {
                ctx.extra.remove(EXTRA_TOOL_DISPATCHED_KEY);
                ctx.extra.remove(EXTRA_TOOL_STAGE_KEY);
                ctx.retry_attempt = attempt;
                ctx.consume_retry_request();
            }
            let before = self.fire_tool_event(
                ctx,
                AgentCallbackEvent::BeforeToolCall,
                &original_json,
                &original.name,
                &original_args,
                None,
                None,
                None,
            );
            let prepared = if let Some(slot) = slot {
                tokio::select! {
                    biased;
                    _ = slot.stop.cancelled() => return Ok(None),
                    result = before => result,
                }
            } else {
                before.await
            };
            if let Err(error) = prepared {
                if !detailed || is_cancelled_error(&error) || !is_abort_rail_error(&error) {
                    return Err(error);
                }
                let rejection = ToolMessage::new(call_id, error.message());
                ctx.extra
                    .insert(EXTRA_TOOL_DISPATCHED_KEY.into(), false.into());
                ctx.extra
                    .insert(EXTRA_TOOL_STAGE_KEY.into(), "before_tool_abort".into());
                self.fire_tool_event(
                    ctx,
                    AgentCallbackEvent::OnToolException,
                    &original_json,
                    &original.name,
                    &original_args,
                    None,
                    Some(tool_msg_to_rail_json(&rejection)),
                    Some(error.message()),
                )
                .await?;
                output.message = self
                    .finish_tool_error(ctx, Some(&rejection), call_id)
                    .await?;
                return Ok(Some(output));
            }
            if ctx.has_force_finish_request() {
                // 串行调用用空结果通知外层立即结束。并行子调用仍需合并状态和重试事件。
                return if slot.is_none() {
                    Ok(None)
                } else {
                    Ok(Some(output))
                };
            }

            let effective = effective_tool_call(ctx, original)?;
            let name = &effective.name;
            let args = tool_args(&effective);
            let shortcut = step_shortcut::take_tool_shortcut(ctx, call_id)?;
            if let Some(slot) = slot {
                if shortcut.is_none() {
                    // 前置回调可改写工具和实参，派发时以最终目标重新判断资源冲突。
                    let (parallel, resource) = self.tool_policy(&effective)?;
                    tokio::select! {
                        biased;
                        _ = slot.stop.cancelled() => return Ok(None),
                        _ = slot.enter(name, parallel, resource) => {}
                    }
                }
            } else if let ToolRun::Serial(context) = &mut run {
                let previous = output.effective.as_ref().unwrap_or(original);
                record_effective_tool_call(context, job.history_index, previous, &effective).await;
            }
            let stream = slot.is_none().then_some(session);
            output
                .emit(
                    stream,
                    OutputSchema::tool_call(name, args.clone(), effective.id.as_deref()),
                )
                .await;
            let facts = ctx.invocation.get::<ToolFacts>(TOOL_FACTS);
            if let Some(facts) = &facts {
                facts.started(call_id);
            }
            let skipped = shortcut.is_some();
            let dispatcher = active_dispatch(&self.ability_manager, &self.tool_dispatch);
            let entry = match shortcut {
                Some(sc) => ToolExecutionOutcome::skipped(
                    sc.result.clone(),
                    Some(step_shortcut::tool_message_for(&sc, call_id, name)),
                ),
                None => {
                    let calls = std::slice::from_ref(&effective);
                    if detailed {
                        dispatcher
                            .execute_detailed(ctx, calls, Some(session), None)
                            .await
                            .into_iter()
                            .next()
                    } else {
                        dispatcher
                            .execute(ctx, calls, Some(session), None)
                            .await
                            .into_iter()
                            .next()
                            .map(Into::into)
                    }
                }
                .ok_or_else(|| {
                    build_error(StatusCode::AgentToolExecutionError, "Missing tool outcome")
                })?,
            };
            if let Some(slot) = slot {
                slot.release();
            }
            let result_frame = |result: &serde_json::Value| {
                OutputSchema::tool_result(
                    name,
                    &result.to_string(),
                    args.clone(),
                    effective.id.as_deref(),
                )
            };
            if !detailed {
                // 旧调用先交付原始结果，再按 error 字段二选一触发回调。快捷结果始终视为成功。
                output.emit(stream, result_frame(&entry.result)).await;
                let error = entry.result.get("error").filter(|_| !skipped);
                let event = if error.is_some() {
                    AgentCallbackEvent::OnToolException
                } else {
                    AgentCallbackEvent::AfterToolCall
                };
                let message = entry.tool_message.as_ref();
                self.fire_tool_event(
                    ctx,
                    event,
                    &tool_call_json(&effective),
                    name,
                    &args,
                    Some(&entry.result),
                    message.map(tool_msg_to_rail_json),
                    error.and_then(serde_json::Value::as_str),
                )
                .await?;
                output.message = tool_msg_after_rails(ctx, message, call_id);
                output.effective = Some(effective);
                return Ok(Some(output));
            }
            ctx.extra
                .insert(EXTRA_TOOL_DISPATCHED_KEY.into(), entry.dispatched.into());
            let error = entry.execution_error.as_deref();
            if let Some(facts) = &facts {
                if !error.is_some_and(is_cancelled_error) {
                    facts.returned(call_id, name, error.is_some());
                }
            }
            // 业务返回值保留原始结构。执行异常必须等回调完成后才能生成对外事件。
            if error.is_none() {
                output.emit(stream, result_frame(&entry.result)).await;
            }
            if let Some(cancelled) = error.filter(|err| is_cancelled_error(err)) {
                return Err(clone_base_error(cancelled));
            }
            let stage = error.and_then(tool_error_stage);
            if let Some(stage) = stage {
                ctx.extra.insert(EXTRA_TOOL_STAGE_KEY.into(), stage.into());
            }
            let message = entry.tool_message.as_ref();
            // 结果转换失败发生在工具完成之后，只做收尾并返回原始错误。
            let on_error = error.filter(|_| stage != Some(TOOL_STAGE_RESULT_CONVERSION));
            let event = if on_error.is_some() {
                AgentCallbackEvent::OnToolException
            } else {
                AgentCallbackEvent::AfterToolCall
            };
            ctx.consume_retry_request();
            self.fire_tool_event(
                ctx,
                event,
                &tool_call_json(&effective),
                name,
                &args,
                Some(&entry.result),
                message.map(tool_msg_to_rail_json),
                on_error.map(BaseError::message),
            )
            .await?;
            if let Some(error) = on_error {
                if Self::wait_for_tool_retry(ctx, error, slot).await {
                    // 重试前不执行 AfterToolCall，使用固定消息配对本次 tool_call。
                    let retry = serde_json::json!({"error": "Tool execution failed, retrying"});
                    output.emit(stream, result_frame(&retry)).await;
                    output.effective = Some(effective);
                    attempt += 1;
                    continue;
                }
                output.message = self.finish_tool_error(ctx, message, call_id).await?;
                let result = match &output.message {
                    Some(msg) => serde_json::json!({"error": msg.content}),
                    None => serde_json::json!({"error": "Tool execution failed"}),
                };
                output.emit(stream, result_frame(&result)).await;
            } else if let Some(error) = error {
                return Err(clone_base_error(error));
            } else {
                output.message = tool_msg_after_rails(ctx, message, call_id);
            }
            if let (Some(facts), Some(message)) = (&facts, &output.message) {
                facts.processed(call_id, message);
            }
            output.effective = Some(effective);
            return Ok(Some(output));
        }
    }

    // 只接受异常回调明确请求的重试。前置拒绝和结果转换失败不进入本路径。
    async fn wait_for_tool_retry(
        ctx: &mut AgentCallbackContext<'_>,
        error: &BaseError,
        slot: Option<&ToolDispatchSlot<'_>>,
    ) -> bool {
        const MAX_TOOL_RETRIES: u32 = 100;
        let Some(request) = ctx.consume_retry_request() else {
            return false;
        };
        if ctx.retry_attempt >= MAX_TOOL_RETRIES
            || ctx.has_force_finish_request()
            || is_abort_rail_error(error)
            || matches!(
                tool_error_stage(error),
                Some(
                    "runner_finished" | "infra" | "before_tool_abort" | TOOL_STAGE_DISPATCH_UNKNOWN
                )
            )
        {
            return false;
        }
        let Ok(delay) = std::time::Duration::try_from_secs_f64(request.delay_seconds) else {
            return false;
        };
        if let Some(slot) = slot {
            // 组内其他调用提前结束时，已执行的失败尝试仍要走 AfterToolCall。
            if delay.is_zero() {
                return !slot.stop.is_cancelled();
            }
            tokio::select! {
                biased;
                _ = slot.stop.cancelled() => false,
                _ = tokio::time::sleep(delay) => true,
            }
        } else {
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            true
        }
    }

    async fn finish_tool_error(
        &self,
        ctx: &mut AgentCallbackContext<'_>,
        message: Option<&ToolMessage>,
        call_id: &str,
    ) -> Result<Option<ToolMessage>, BaseError> {
        // 保留异常回调写回的脱敏消息和元数据，仅恢复不可改写的关联 ID。
        if let Some(msg) = ctx
            .inputs
            .get_mut("tool_msg")
            .and_then(|v| v.as_object_mut())
        {
            msg.insert("tool_call_id".into(), call_id.into());
        }
        if let Some(call) = ctx
            .inputs
            .get_mut("tool_call")
            .and_then(|v| v.as_object_mut())
        {
            call.insert("id".into(), call_id.into());
        }
        ctx.fire_checked(
            AgentCallbackEvent::AfterToolCall,
            Some(&self.callback_manager),
        )
        .await?;
        // 已有异常消息被回调移除或写坏时，不能回退到未经处理的原始错误。
        let resolved = tool_msg_after_rails(ctx, None, call_id);
        if message.is_some() && resolved.is_none() {
            return Err(build_error(
                StatusCode::AgentToolExecutionError,
                "Tool exception callback must preserve tool_msg",
            ));
        }
        Ok(resolved)
    }

    /// Fire a tool-call lifecycle event to all registered rails.
    ///
    /// Builds an `AgentCallbackContext` whose `inputs` is a serialized
    /// `ToolCallInputs` (matching the Java rail contract: tool_call/tool_name/
    /// tool_args/tool_result/tool_msg) and dispatches to each rail's matching
    /// event method. Used at the before/after/exception boundaries of tool
    /// execution in `react_loop_stream` so Java-side `registerCallback` hooks
    /// (which JiuwenSaAgent relies on to emit tool_call/tool_result cards) fire.
    ///
    /// Propagate explicit Rail failures to the invocation owner.
    async fn fire_tool_event(
        &self,
        ctx: &mut AgentCallbackContext<'_>,
        event: AgentCallbackEvent,
        tool_call: &serde_json::Value,
        tool_name: &str,
        tool_args: &serde_json::Value,
        tool_result: Option<&serde_json::Value>,
        tool_msg: Option<serde_json::Value>,
        exception: Option<&str>,
    ) -> Result<(), BaseError> {
        let inputs = serde_json::json!({
            "tool_call": tool_call,
            "tool_name": tool_name,
            "tool_args": tool_args,
            "tool_result": tool_result,
            "tool_msg": tool_msg,
        });
        ctx.event = Some(event);
        ctx.inputs = inputs;
        ctx.exception = exception.map(|s| s.to_string());
        ctx.fire_checked(event, Some(&self.callback_manager)).await
    }

    /// Wait for background work owned by all currently registered rails.
    /// Owners of removed rails can drain their retained handles separately.
    pub async fn wait_for_rails(&self) -> Result<(), BaseError> {
        self.callback_manager.drain().await
    }

    /// Unregister a rail by its raw data-pointer key — the value computed as
    /// `&dyn AgentRail as *const dyn AgentRail as *const () as usize` for the
    /// boxed rail *before* it was moved into the callback manager.
    ///
    /// This is the escape hatch for callers that transfer ownership of the
    /// boxed rail: the JNI bridge boxes a `JniCallbackRail`, hands it to
    /// `register_rail`, and keeps only this key to unregister it later.
    /// Behaviour mirrors [`BaseAgent::unregister_rail`]: removes the rail from
    /// the manager, runs `uninit`, and drops its tools / prompt sections.
    pub async fn unregister_rail_by_key(&mut self, key: usize) -> Result<(), BaseError> {
        if self.callback_manager.drain_rail_by_key(key).await? {
            self.unregister_drained_rail_by_key(key);
        }
        Ok(())
    }

    fn unregister_drained_rail_by_key(&mut self, key: usize) {
        let removed = self.callback_manager.unregister_rail_by_key(key);
        if let Some(mut rail) = removed {
            rail.uninit(self as &dyn crate::agent_base::rail::AgentRef);
            self.restore_rail_resources(key);
        }
    }

    fn register_rail_resources(
        &mut self,
        key: usize,
        tool_cards: Vec<crate::tools::tool_card::ToolCard>,
        tool_instances: Vec<Arc<dyn crate::tools::tool_card::Tool>>,
        prompt_sections: Vec<PromptSection>,
    ) {
        let mut declared_tools = std::collections::HashSet::new();
        for card in &tool_cards {
            declared_tools.insert(card.name().to_owned());
        }
        for tool in &tool_instances {
            declared_tools.insert(tool.card().name().to_owned());
        }
        let mut declared_sections = std::collections::HashSet::new();
        for section in &prompt_sections {
            if !section.name().trim().is_empty() {
                declared_sections.insert(section.name().to_owned());
            }
        }

        for name in declared_tools {
            self.rail_resources
                .tool_baselines
                .entry(name.clone())
                .or_insert_with(|| self.ability_manager.tool_registration_state(&name));
        }
        for name in declared_sections {
            self.rail_resources
                .prompt_baselines
                .entry(name.clone())
                .or_insert_with(|| self.prompt_builder.get_section(&name).cloned());
        }

        for card in &tool_cards {
            self.ability_manager.add(card.clone());
        }
        for tool in &tool_instances {
            self.ability_manager.add_tool(Arc::clone(tool));
        }
        for section in &prompt_sections {
            self.prompt_builder.add_section(section.clone());
        }

        self.rail_resources
            .order
            .retain(|existing| *existing != key);
        self.rail_resources.layers.insert(
            key,
            RailResourceLayer {
                tool_cards,
                tool_instances,
                prompt_sections,
            },
        );
        self.rail_resources.order.push(key);
    }

    fn restore_rail_resources(&mut self, key: usize) {
        let Some(layer) = self.rail_resources.layers.remove(&key) else {
            return;
        };
        self.rail_resources
            .order
            .retain(|registered| *registered != key);

        let mut tool_names = std::collections::HashSet::new();
        for card in &layer.tool_cards {
            tool_names.insert(card.name().to_owned());
        }
        for tool in &layer.tool_instances {
            tool_names.insert(tool.card().name().to_owned());
        }
        for name in tool_names {
            let baseline = self
                .rail_resources
                .tool_baselines
                .get(&name)
                .cloned()
                .unwrap_or_default();
            self.ability_manager
                .set_tool_registration_state(&name, &baseline);

            for owner in &self.rail_resources.order {
                let Some(active_layer) = self.rail_resources.layers.get(owner) else {
                    continue;
                };
                for card in active_layer
                    .tool_cards
                    .iter()
                    .filter(|card| card.name() == name)
                {
                    self.ability_manager.add(card.clone());
                }
                for tool in active_layer
                    .tool_instances
                    .iter()
                    .filter(|tool| tool.card().name() == name)
                {
                    self.ability_manager.add_tool(Arc::clone(tool));
                }
            }

            let still_declared = self.rail_resources.order.iter().any(|owner| {
                self.rail_resources
                    .layers
                    .get(owner)
                    .is_some_and(|active_layer| {
                        active_layer
                            .tool_cards
                            .iter()
                            .any(|card| card.name() == name)
                            || active_layer
                                .tool_instances
                                .iter()
                                .any(|tool| tool.card().name() == name)
                    })
            });
            if !still_declared {
                self.rail_resources.tool_baselines.remove(&name);
            }
        }

        let mut section_names = std::collections::HashSet::new();
        for section in &layer.prompt_sections {
            if !section.name().trim().is_empty() {
                section_names.insert(section.name().to_owned());
            }
        }
        for name in section_names {
            let baseline = self
                .rail_resources
                .prompt_baselines
                .get(&name)
                .cloned()
                .unwrap_or(None);
            match baseline {
                Some(section) => {
                    self.prompt_builder.add_section(section);
                }
                None => {
                    self.prompt_builder.remove_section(&name);
                }
            }

            for owner in &self.rail_resources.order {
                if let Some(active_layer) = self.rail_resources.layers.get(owner) {
                    for section in active_layer
                        .prompt_sections
                        .iter()
                        .filter(|section| section.name() == name)
                    {
                        self.prompt_builder.add_section(section.clone());
                    }
                }
            }

            let still_declared = self.rail_resources.order.iter().any(|owner| {
                self.rail_resources
                    .layers
                    .get(owner)
                    .is_some_and(|active_layer| {
                        active_layer
                            .prompt_sections
                            .iter()
                            .any(|section| section.name() == name)
                    })
            });
            if !still_declared {
                self.rail_resources.prompt_baselines.remove(&name);
            }
        }
    }
}

/// The ability manager the ReAct loop should ask for this iteration: the
/// injected `tool_dispatch` when a host installed one, else the concrete
/// `ability_manager`. Borrows both fields separately so the loop can still hold
/// `&mut self` / `&mut session` while the returned reference is alive.
fn active_dispatch<'a>(
    fallback: &'a BaseAbilityManager,
    custom: &'a Option<Box<dyn AbilityManager>>,
) -> &'a dyn AbilityManager {
    match custom {
        Some(dispatch) => dispatch.as_ref(),
        None => fallback,
    }
}

/// Tool identity is immutable across a rail rewrite; name and object arguments
/// may change, but execution still resolves only registered abilities.
fn clone_base_error(err: &BaseError) -> BaseError {
    match err {
        BaseError::Termination {
            status,
            message,
            params,
        } => BaseError::Termination {
            status: *status,
            message: message.clone(),
            params: params.clone(),
        },
        BaseError::RunnerTermination {
            status,
            reason,
            params,
        } => BaseError::RunnerTermination {
            status: *status,
            reason: reason.clone(),
            params: params.clone(),
        },
        _ => crate::common::exception::build_error_full(
            err.status(),
            err.message().to_string(),
            err.params().clone(),
            err.details().cloned(),
        ),
    }
}

#[derive(PartialEq, Eq)]
enum ToolProgress {
    Completed,
    StoppedBeforeDispatch,
}

// 串行派发在执行前直接更新历史，并行派发只在整组结束后按原始顺序提交。
enum ToolRun<'a, 'turn> {
    Serial(&'a mut TurnContext<'turn>),
    Parallel(&'a ToolDispatchSlot<'a>),
}

struct ToolJob<'a> {
    history_index: Option<usize>,
    call: &'a ToolCall,
    resource: Option<String>,
}

#[derive(Default)]
struct ToolOutput {
    effective: Option<ToolCall>,
    events: Vec<OutputSchema>,
    message: Option<ToolMessage>,
}

impl ToolOutput {
    async fn emit(&mut self, stream: Option<&Session>, event: OutputSchema) {
        if let Some(session) = stream {
            let _ = session.write_stream(event).await;
        } else {
            self.events.push(event);
        }
    }

    async fn commit(self, context: &mut TurnContext<'_>, session: &Session, job: &ToolJob<'_>) {
        if !self.events.is_empty() {
            if let Some(effective) = self.effective {
                record_effective_tool_call(context, job.history_index, job.call, &effective).await;
            }
            for event in self.events {
                let _ = session.write_stream(event).await;
            }
        }
        if let Some(message) = self.message {
            context
                .add_message(BaseMessage {
                    role: "tool".into(),
                    content: message.content,
                    name: message.name,
                    tool_call_id: Some(job.call.id.clone().unwrap_or_default()),
                    tool_calls: None,
                    reasoning_content: None,
                    metadata: message.metadata,
                })
                .await;
        }
    }
}

fn tool_args(call: &ToolCall) -> serde_json::Value {
    serde_json::from_str(&call.arguments)
        .unwrap_or_else(|_| serde_json::Value::String(call.arguments.clone()))
}

fn tool_call_json(call: &ToolCall) -> serde_json::Value {
    serde_json::json!({"id": call.id, "name": call.name, "arguments": call.arguments})
}

// before 尚未返回时只能根据原声明判断依赖。返回后以实际目标排队，
// 已经在执行的工具即使位于后方也必须遵守互斥约束。
enum ToolSlot {
    Pending {
        name: String,
        resource: Option<String>,
    },
    WaitingExclusive,
    WaitingShared(Option<String>),
    Exclusive,
    Shared(Option<String>),
    Finished,
}

struct ToolDispatchSlot<'a> {
    stop: &'a tokio_util::sync::CancellationToken,
    slots: &'a tokio::sync::watch::Sender<Vec<ToolSlot>>,
    position: usize,
}

impl ToolDispatchSlot<'_> {
    fn release(&self) {
        self.slots.send_if_modified(|slots| {
            if matches!(slots[self.position], ToolSlot::Finished) {
                return false;
            }
            slots[self.position] = ToolSlot::Finished;
            true
        });
    }

    async fn enter(&self, tool_name: &str, parallel: bool, resource: Option<String>) {
        let redirected = matches!(
            &self.slots.borrow()[self.position],
            ToolSlot::Pending { name, resource: key } if name != tool_name || key != &resource
        );
        self.slots.send_modify(|slots| {
            slots[self.position] = if parallel {
                ToolSlot::WaitingShared(resource.clone())
            } else {
                ToolSlot::WaitingExclusive
            };
        });
        // 让本次 before 已经唤醒的前项先发布实际目标。若前项仍在等待其他
        // 工具的 after，独立调用必须能继续，不能根据未被调用的工具猜测屏障。
        if parallel
            && self.slots.borrow()[..self.position]
                .iter()
                .any(|slot| matches!(slot, ToolSlot::Pending { .. }))
        {
            tokio::task::yield_now().await;
        }
        let mut changed = self.slots.subscribe();
        loop {
            // 检查与占用必须原子完成，执行工具和回调时不持有锁。
            let entered = self.slots.send_if_modified(|slots| {
                for (index, slot) in slots.iter().enumerate() {
                    let blocked = match slot {
                        ToolSlot::Pending { resource: key, .. } => {
                            // 原声明明确独立的资源允许先行，否则 before 等待另一项
                            // after 的回调会互锁。重定向到新资源时需等前项确认。
                            index < self.position
                                && (!parallel
                                    || (resource.is_some() && (redirected || key == &resource)))
                        }
                        ToolSlot::WaitingExclusive => index < self.position,
                        ToolSlot::WaitingShared(key) => {
                            index < self.position
                                && (!parallel || (resource.is_some() && key == &resource))
                        }
                        ToolSlot::Exclusive => true,
                        ToolSlot::Shared(key) => {
                            !parallel || (resource.is_some() && key == &resource)
                        }
                        ToolSlot::Finished => false,
                    };
                    if blocked {
                        return false;
                    }
                }
                slots[self.position] = if parallel {
                    ToolSlot::Shared(resource.clone())
                } else {
                    ToolSlot::Exclusive
                };
                true
            });
            if entered {
                return;
            }
            // 此处持有发送端引用，等待期间通道不会关闭。
            let _ = changed.changed().await;
        }
    }
}

impl Drop for ToolDispatchSlot<'_> {
    fn drop(&mut self) {
        // before 拒绝、取消和提前结束同样需要唤醒后续调用。
        self.release();
    }
}

async fn record_effective_tool_call(
    context: &mut TurnContext<'_>,
    history_index: Option<usize>,
    original: &crate::models::ToolCall,
    effective: &crate::models::ToolCall,
) {
    if history_index.is_some() && original == effective {
        return;
    }
    context
        .access(|context| {
            let mut transcript = context.get_messages().to_vec();
            let call = transcript
                .iter_mut()
                .rev()
                .find_map(|message| message.tool_calls.as_mut())
                .and_then(|calls| match history_index {
                    Some(index) => calls.get_mut(index).filter(|call| **call == *original),
                    None => calls.iter_mut().find(|call| call.id == original.id),
                });
            if let Some(call) = call {
                *call = effective.clone();
                context.set_messages(transcript);
            }
        })
        .await;
}

fn effective_tool_call(
    ctx: &AgentCallbackContext<'_>,
    original: &crate::models::tool_call::ToolCall,
) -> Result<crate::models::tool_call::ToolCall, BaseError> {
    let mut call = original.clone();
    if let Some(name) = ctx.inputs.get("tool_name").and_then(|v| v.as_str()) {
        if name != original.name && name.trim().is_empty() {
            return Err(build_error(
                StatusCode::AgentToolExecutionError,
                "Invalid prepared tool name",
            ));
        }
        call.name = name.to_owned();
    }
    if let Some(args) = ctx.inputs.get("tool_args") {
        let original_args = serde_json::from_str(&original.arguments)
            .unwrap_or(serde_json::Value::String(original.arguments.clone()));
        // Preserve untouched legacy arguments (including Python-like text and empty input).
        if args != &original_args {
            if !args.is_object() {
                return Err(build_error(
                    StatusCode::AgentToolExecutionError,
                    "Invalid prepared tool arguments",
                ));
            }
            call.arguments = serde_json::to_string(args).unwrap();
        }
    }
    Ok(call)
}

/// Serialize a `ToolMessage` for the rail boundary — mirrors java handing the
/// rail the live `ToolMessage` object.
///
/// `metadata` MUST be included: demo rails carry the Context Hub ref on it
/// (`CmsPoiCaptureRail` writes `contextHubLocalRef` / `contextHubInfoPayload`,
/// and `DemoNaviPoiPromptUtil.latestCmsContextRef` reads it back off the
/// transcript). Dropping it makes `latestCmsContextRef` return null, so the
/// navi `input_required` envelope loses `info[].ref_name` and SA's
/// `CmsRemoteRefBindingRail` bails on its `hasTPrimeInfo` guard — no alias is
/// ever bound.
pub(crate) fn tool_msg_to_rail_json(msg: &ToolMessage) -> serde_json::Value {
    serde_json::json!({
        "content": msg.content,
        "name": msg.name,
        "tool_call_id": msg.tool_call_id,
        "metadata": msg.metadata,
    })
}

/// 从回调写回的消息恢复内容和元数据，关联 ID 始终取自原始工具调用。
pub(crate) fn tool_msg_from_rail_json(
    value: &serde_json::Value,
    call_id: &str,
) -> Option<ToolMessage> {
    let map = value.as_object()?;
    let mut msg = ToolMessage::new(call_id, "");
    if let Some(content) = map.get("content") {
        msg.content = content.clone();
    }
    if let Some(name) = map.get("name").and_then(|v| v.as_str()) {
        msg.name = Some(name.to_string());
    }
    if let Some(metadata) = map.get("metadata").filter(|v| !v.is_null()) {
        msg.metadata = Some(metadata.clone());
    }
    Some(msg)
}

/// Pull the rail-mutated `tool_msg` back off `ctx.inputs` onto the entry's
/// `ToolMessage`, so the transcript records what the rail wrote (java rails
/// mutate the same in-process object; over JNI it must round-trip explicitly).
pub(crate) fn tool_msg_after_rails(
    ctx: &AgentCallbackContext<'_>,
    original: Option<&ToolMessage>,
    call_id: &str,
) -> Option<ToolMessage> {
    let written = ctx
        .inputs
        .get("tool_msg")
        .filter(|v| !v.is_null())
        .and_then(|v| tool_msg_from_rail_json(v, call_id));
    written.or_else(|| original.cloned())
}

#[async_trait]
impl BaseAgent for ReActAgent {
    fn card(&self) -> &AgentCard {
        &self.card
    }
    fn ability_manager(&self) -> &BaseAbilityManager {
        &self.ability_manager
    }
    fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager {
        &mut self.ability_manager
    }
    fn prompt_builder(&self) -> &SystemPromptBuilder {
        &self.prompt_builder
    }
    fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
        &mut self.prompt_builder
    }

    fn agent_callback_manager(&self) -> &AgentCallbackManager {
        &self.callback_manager
    }

    fn agent_callback_manager_mut(&mut self) -> &mut AgentCallbackManager {
        &mut self.callback_manager
    }

    /// Mirrors java `BaseAgent.configure(Object)`. The trait dispatch path
    /// takes a `serde_json::Value` (object-safe; java `Object`); the concrete
    /// [`ReActAgent::configure`] (takes `ReActConfig`) is the host path
    /// used by the PyO3 bindings. Here we deserialize the value into a
    /// `ReActConfig` and delegate.
    async fn configure(&mut self, config: serde_json::Value) -> Result<(), BaseError> {
        let cfg: ReActConfig = if config.is_null() {
            ReActConfig::default()
        } else {
            serde_json::from_value(config).map_err(|e| {
                build_error(
                    StatusCode::ConfigError,
                    format!("invalid ReActConfig: {}", e),
                )
            })?
        };
        ReActAgent::configure(self, cfg);
        Ok(())
    }

    fn get_config(&self) -> serde_json::Value {
        serde_json::to_value(&self.config).unwrap_or(serde_json::Value::Null)
    }

    /// Register skills from a path holder. Mirrors java
    /// `BaseAgent.registerSkill(skillPath)`: lazy-inits the `SkillUtil`, then
    /// delegates. `skill_path` is a JSON string or array of strings.
    #[cfg(feature = "skills")]
    fn register_skill(&mut self, skill_path: &serde_json::Value) {
        self.lazy_init_skill();
        if let Some(util) = self.skill_util.as_mut() {
            util.register_skills(skill_path);
        }
    }

    /// Register remote skills from GitHub. Mirrors java
    /// `registerRemoteSkills(skillsDir, githubTree, token)`: delegates to the
    /// `SkillUtil` (lazy-inited first so a host can call this before
    /// `register_skill`).
    #[cfg(feature = "skills")]
    async fn register_remote_skills(
        &mut self,
        skills_dir: &str,
        github_tree: &GitHubTree,
        token: Option<&str>,
    ) -> Result<(), BaseError> {
        self.lazy_init_skill();
        if let Some(util) = self.skill_util.as_mut() {
            util.register_remote_skills(skills_dir, github_tree, token)
                .await
                .map_err(|e| BaseError::from(&e))?;
        }
        Ok(())
    }

    /// Register a standalone callback for an event. Mirrors java
    /// `BaseAgent.registerCallback(event, callback, priority)` -> forwards to
    /// the agent's callback manager.
    fn register_callback(
        &mut self,
        event: AgentCallbackEvent,
        callback: Arc<dyn AgentCallback>,
        priority: i32,
    ) {
        self.callback_manager
            .register_callback(event, callback, priority);
    }

    /// Unregister a rail. Mirrors java `BaseAgent.unregisterRail(rail)`: removes
    /// it from the manager, then runs `uninit` and removes the rail's tools
    /// from the `AbilityManager`. The manager matches by raw pointer identity
    /// (rust has no `Object.equals`).
    async fn unregister_rail(&mut self, rail: &dyn AgentRail) -> Result<(), BaseError> {
        let key = rail as *const dyn AgentRail as *const () as usize;
        self.unregister_rail_by_key(key).await?;
        Ok(())
    }

    /// Dispatch a callback event to all registered rails/callbacks. Mirrors
    /// java `BaseAgent.fireCallbackEvent(event, ctx)` ->
    /// `agentCallbackManager.execute`.
    fn fire_callback_event<'a, 'b>(
        &'b self,
        event: AgentCallbackEvent,
        ctx: &'b mut AgentCallbackContext<'a>,
    ) -> Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
    where
        'a: 'b,
    {
        Box::pin(self.callback_manager.execute(event, ctx))
    }

    async fn register_rail(&mut self, mut rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
        let key = {
            let rail_ref: &dyn AgentRail = rail.as_ref();
            rail_ref as *const dyn AgentRail as *const () as usize
        };
        // `init` receives the agent as an opaque `AgentRef` (Java: `init(Object
        // agent)`). ReActAgent implements the empty AgentRef marker trait.
        rail.init(self as &dyn crate::agent_base::rail::AgentRef);
        let tool_cards = rail.tools();
        let tool_instances = rail.tool_instances();
        let prompt_sections = rail.prompt_sections();
        self.register_rail_resources(key, tool_cards, tool_instances, prompt_sections);
        self.callback_manager.register_rail(rail);
        Ok(())
    }

    async fn invoke(
        &mut self,
        inputs: serde_json::Value,
        session: Option<Session>,
    ) -> Result<serde_json::Value, BaseError> {
        // Accept both the canonical `{"query": "…"}` object and a bare JSON
        // string — the same input tolerance as the duplex
        // `InputEvent::from_user_input` contract, so a host written against
        // either agent shape behaves identically (a bare string with no
        // `.get()` would otherwise silently degrade to an empty query).
        let query = match &inputs {
            serde_json::Value::String(text) => text.clone(),
            _ => inputs
                .get("query")
                .and_then(|q| q.as_str())
                .unwrap_or("")
                .to_string(),
        };
        let conversation_id = inputs.get("conversation_id").and_then(|c| c.as_str());

        let mut session = match session {
            Some(s) => s,
            None => create_agent_session(conversation_id, Some(self.card.id())),
        };

        let mut invocation = InvocationContext::default();
        invocation.query_payload = Some(inputs);
        self.react_loop_invoke_with_context(&mut session, &query, invocation)
            .await
    }

    fn stream(
        self: Box<Self>,
        inputs: serde_json::Value,
        session: Option<Session>,
    ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
        let conversation_id = inputs.get("conversation_id").and_then(|c| c.as_str());
        let query = inputs
            .get("query")
            .and_then(|q| q.as_str())
            .unwrap_or("")
            .to_string();
        let agent_id = self.card.id().to_string();

        let mut session = match session {
            Some(s) => s,
            None => create_agent_session(conversation_id, Some(&agent_id)),
        };

        let rx = session.take_stream_rx().unwrap_or_else(|| {
            let (_, rx) = tokio::sync::mpsc::channel(1);
            rx
        });
        let mut invocation = InvocationContext::default();
        invocation.query_payload = Some(inputs);

        // Move the owned agent + session into a worker task that drives the
        // ReAct streaming loop. The loop writes OutputSchema chunks into the
        // session's stream channel (stream_tx); the caller drains `rx`. When
        // the loop finishes (or errors) the task drops the session, dropping
        // stream_tx, which closes the channel and ends the receiver stream.
        // This is the same shape as the JNI/PyO3 streaming bindings, minus
        // the `Arc<Mutex<>>` (the agent here is freshly built per call and
        // owned, not shared across calls).
        tokio::spawn(async move {
            let mut agent = *self;
            if let Err(error) = agent
                .react_loop_stream_with_context(&mut session, &query, invocation)
                .await
            {
                let _ = session
                    .write_stream(OutputSchema::error(error.message()))
                    .await;
            }
            if let Err(error) = agent.wait_for_rails().await {
                let _ = session
                    .write_stream(OutputSchema::error(error.message()))
                    .await;
            }
        });

        Box::pin(tokio_stream::wrappers::ReceiverStream::new(rx))
    }
}

#[cfg(test)]
mod tests {
    /// C-03: the summary client is derived, not inherited — the main client's
    /// retry budget must not leak into layered compression retries, and every
    /// connection field must survive the derivation.
    #[test]
    fn summary_client_is_independent_and_preserves_connection_fields() {
        let base = crate::models::model_request_config::ModelClientConfig {
            client_id: "client-1".into(),
            client_provider: "openai".into(),
            api_key: "key".into(),
            api_base: "https://example.test".into(),
            timeout: 360.0,
            max_retries: 10,
            verify_ssl: true,
            ssl_cert: Some("cert".into()),
            headers: Some(serde_json::json!({"x": "y"})),
            extra_fields: None,
        }
        .with_transport_options(ModelTransportOptions {
            use_shared_llm_http_client: true,
            ..Default::default()
        });
        let summary = super::summary_client_config(&base);
        assert_eq!(summary.max_retries, 0);
        assert_eq!(summary.client_provider, base.client_provider);
        assert_eq!(summary.api_base, base.api_base);
        assert_eq!(summary.api_key, base.api_key);
        assert_eq!(summary.timeout, base.timeout);
        assert_eq!(summary.client_id, base.client_id);
        assert_eq!(summary.extra_fields, base.extra_fields);
        // The main client is untouched (derivation must not mutate the source).
        assert_eq!(base.max_retries, 10);
    }

    #[test]
    fn durable_model_errors_preserve_diagnostics_without_provider_secrets() {
        use crate::common::exception::{build_error, build_error_with_params, StatusCode};
        let http = build_error_with_params(
            StatusCode::ModelCallFailed,
            "secret provider response",
            std::collections::HashMap::from([("http_status".into(), serde_json::json!(400))]),
        );
        assert_eq!(
            super::durable_model_error_message(&http),
            "model request failed (181002): HTTP 400"
        );
        let parse = build_error(
            StatusCode::ModelCallFailed,
            "Failed to parse LLM response: https://example.test?api_key=secret",
        );
        assert_eq!(
            super::durable_model_error_message(&parse),
            "model request failed (181002): invalid JSON response"
        );
        let unknown = build_error(StatusCode::ModelCallFailed, "api_key=secret");
        assert_eq!(
            super::durable_model_error_message(&unknown),
            "model request failed (181002)"
        );
    }

    /// W4-B / A0003 C2 guard: `ModelCallFailed` defaults to retriable; only an
    /// explicit `retriable=false` keeps it terminal, and the flip must not leak
    /// onto other status codes.
    #[test]
    fn model_call_failed_defaults_to_retriable_and_explicit_false_wins() {
        use crate::common::exception::{build_error, build_error_with_params, StatusCode};
        use std::collections::HashMap;

        let unannotated = build_error(StatusCode::ModelCallFailed, "structural break");
        assert!(super::model_error_is_retriable(&unannotated));

        let explicit_true = build_error_with_params(
            StatusCode::ModelCallFailed,
            "annotated retriable",
            HashMap::from([("retriable".into(), serde_json::json!(true))]),
        );
        assert!(super::model_error_is_retriable(&explicit_true));

        let explicit_false = build_error_with_params(
            StatusCode::ModelCallFailed,
            "annotated terminal",
            HashMap::from([("retriable".into(), serde_json::json!(false))]),
        );
        assert!(!super::model_error_is_retriable(&explicit_false));

        let other_status = build_error(StatusCode::ToolExecutionError, "boom");
        assert!(!super::model_error_is_retriable(&other_status));
    }

    /// 预算裁剪与流投递的失败只报错误码时，宿主分不清是上下文超预算、
    /// 无法裁剪，还是流写不进去——这几条固定文案必须带出来。
    #[test]
    fn durable_model_errors_keep_own_budget_and_stream_reasons() {
        use crate::common::exception::{build_error, StatusCode};
        let overflow = build_error(
            StatusCode::AgentPromptParamError,
            "protected context and output reserve exceed token budget",
        );
        assert_eq!(
            super::durable_model_error_message(&overflow),
            "model request failed (120004): protected context and output reserve exceed token budget"
        );
        let delivery = build_error(
            StatusCode::AgentPromptParamError,
            "durable text delivery failed",
        );
        assert_eq!(
            super::durable_model_error_message(&delivery),
            "model request failed (120004): durable text delivery failed"
        );
        // 白名单之外的自定义文案仍丢弃，避免把任意文本带进浏览器可见的检查点。
        let other = build_error(StatusCode::AgentPromptParamError, "api_key=secret");
        assert_eq!(
            super::durable_model_error_message(&other),
            "model request failed (120004)"
        );
    }

    /// 传输层失败在界面上只剩一句 `connection or timeout error`：超时说明请求
    /// 预算给少了，拒连说明端点不可达，两种残局修法不同。分类必须带出来。
    #[test]
    fn durable_model_errors_name_the_transport_failure_kind() {
        use crate::common::exception::{build_error, build_error_with_params, StatusCode};
        let timeout = build_error_with_params(
            StatusCode::ModelCallFailed,
            "LLM transport failed",
            std::collections::HashMap::from([(
                "transport_kind".into(),
                serde_json::json!("timeout"),
            )]),
        );
        assert_eq!(
            super::durable_model_error_message(&timeout),
            "model request failed (181002): connection or timeout error (timeout)"
        );
        // 没有分类的传输错误（老快照、其它客户端）文案保持原样。
        let agnostic = build_error(StatusCode::ModelCallFailed, "LLM transport failed");
        assert_eq!(
            super::durable_model_error_message(&agnostic),
            "model request failed (181002): connection or timeout error"
        );
    }
    use super::*;
    use crate::agent_base::prompt_builder::PromptSection;
    use crate::agent_base::rail::SteeringQueue;
    use crate::models::client::BaseModelClient;
    use crate::models::model_request_config::{ModelClientConfig, ModelTransportOptions};
    use crate::tools::tool_card::ToolCard;
    use std::sync::{Arc, Mutex};

    /// Build a config with the given system-role prompt content, prompt mode,
    /// and optional `sys_operation_id`.
    fn config_with(system_content: &str, prompt_mode: &str, sysop: Option<&str>) -> ReActConfig {
        let mut cfg = ReActConfig::default();
        if !system_content.is_empty() {
            cfg.prompt_template = vec![serde_json::json!({
                "role": "system",
                "content": system_content,
            })];
        }
        cfg.prompt_mode = prompt_mode.to_string();
        cfg.sys_operation_id = sysop.map(|s| s.to_string());
        cfg
    }

    #[test]
    fn peek_llm_none_on_new_agent() {
        let agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        assert!(agent.peek_llm().is_none());
    }

    #[test]
    fn set_llm_clear_overrides_to_none() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        // set_llm(None) on an uninitialized agent stays None (clears override).
        agent.set_llm(None);
        assert!(agent.peek_llm().is_none());
    }

    #[cfg(feature = "models-openai")]
    #[test]
    fn configure_invalidates_only_the_affected_model() {
        let mut config = ReActConfig::default();
        config.configure_model_client("OpenAI", "key", "http://localhost", "test", true);
        let mut agent = ReActAgent::with_config(AgentCard::new("a1", "A", ""), config.clone());
        agent.ensure_llm().unwrap();
        config.model_config_obj.as_mut().unwrap().max_tokens = Some(11);
        agent.configure(config.clone());
        // 旧配置入口继续复用已创建的模型。
        assert_ne!(
            agent.peek_llm().unwrap().request_config().max_tokens,
            Some(11)
        );
        agent.configure_execution(Some(ReActExecutionOptions::default()));
        config.max_iterations += 1;
        agent.configure(config.clone());
        assert!(agent.peek_llm().is_some());

        let client = config.model_client_config.as_mut().unwrap();
        let mut options = client.take_transport_options().unwrap_or_default();
        options.stream_idle_timeout = Some(2.0);
        *client = client.clone().with_transport_options(options);
        agent.configure(config.clone());
        assert!(agent.peek_llm().is_none());
        agent.ensure_llm().unwrap();
        config.model_config_obj.as_mut().unwrap().max_tokens = Some(17);
        agent.configure(config.clone());
        assert!(agent.peek_llm().is_none());
        agent.ensure_llm().unwrap();
        assert_eq!(
            agent.peek_llm().unwrap().request_config().max_tokens,
            Some(17)
        );

        agent.set_llm(Some(stub_model("manual")));
        config.model_client_config.as_mut().unwrap().verify_ssl = false;
        config.model_config_obj.as_mut().unwrap().max_tokens = Some(9);
        agent.configure(config.clone());
        assert_eq!(agent.peek_llm().unwrap().model_name(), "");
        config.api_key = "rotated".into();
        agent.configure(config);
        assert!(agent.peek_llm().is_none());
    }

    #[cfg(feature = "skills")]
    #[test]
    fn lazy_init_skill_noop_without_sysop() {
        let agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        assert!(agent.skill_util.is_none());
    }

    #[cfg(feature = "skills")]
    #[test]
    fn lazy_init_skill_creates_skill_util_for_sysop() {
        let agent = ReActAgent::with_config(
            AgentCard::new("a1", "A", ""),
            config_with("", "full", Some("sysop-1")),
        );
        assert!(agent.skill_util.is_some());
    }

    #[test]
    fn configure_applies_identity_section() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        agent.configure(config_with("hello-system", "full", None));
        assert!(agent.prompt_builder().build().contains("hello-system"));
    }

    #[test]
    fn turn_prompt_prefers_explicit_conversation_id_and_never_uses_storage_fallback() {
        let config = config_with("id={{conversation_id}}", "full", None);
        let mut agent = ReActAgent::with_config(AgentCard::new("a1", "A", ""), config.clone());
        assert!(agent.prompt_builder().build().is_empty());
        agent.configure(config);
        let session = create_agent_session(Some("private"), Some("a1"));
        let mut ctx = AgentCallbackContext::new();
        ctx.invocation.query_payload = Some(serde_json::json!({"conversation_id": "payload"}));
        ctx.invocation.conversation_id = Some("explicit".into());
        let id = ReActAgent::bind_conversation_id(&mut ctx.invocation, &session);
        assert_eq!(id.as_deref(), Some("explicit"));
        assert_eq!(
            agent.system_prompt_for_turn(&ctx, id.as_deref()),
            "id=explicit"
        );

        let mut ctx = AgentCallbackContext::new();
        let id = ReActAgent::bind_conversation_id(&mut ctx.invocation, &session);
        assert_eq!(id, None);
        assert_eq!(ctx.invocation.conversation_id.as_deref(), Some("private"));
        assert_eq!(
            agent.system_prompt_for_turn(&ctx, None),
            "id={{conversation_id}}"
        );
    }

    #[test]
    fn configure_prompt_mode_none_excludes_non_identity_sections() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        agent.configure(config_with("id-content", "none", None));
        agent
            .prompt_builder_mut()
            .add_section(PromptSection::single("cn", "extra", "EXTRA", 5));
        let built = agent.prompt_builder().build();
        assert!(built.contains("id-content"));
        assert!(!built.contains("EXTRA"));
    }

    #[test]
    fn configure_prompt_mode_full_includes_non_identity_sections() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        agent.configure(config_with("id-content", "full", None));
        agent
            .prompt_builder_mut()
            .add_section(PromptSection::single("cn", "extra", "EXTRA", 5));
        let built = agent.prompt_builder().build();
        assert!(built.contains("EXTRA"));
    }

    #[tokio::test]
    async fn trait_configure_deserializes_value() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        let val = serde_json::json!({
            "prompt_mode": "full",
            "prompt_template": [{"role": "system", "content": "from-json"}],
        });
        BaseAgent::configure(&mut agent, val).await.unwrap();
        assert!(agent.prompt_builder().build().contains("from-json"));
    }

    #[tokio::test]
    async fn trait_configure_rejects_invalid_value() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        let err = BaseAgent::configure(&mut agent, serde_json::json!("not-an-object"))
            .await
            .unwrap_err();
        assert_eq!(err.status(), StatusCode::ConfigError);
    }

    #[test]
    fn get_config_serializes_config() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        agent.configure(config_with("", "minimal", Some("sysop-x")));
        let cfg = agent.get_config();
        assert_eq!(
            cfg.get("prompt_mode").and_then(|v| v.as_str()),
            Some("minimal")
        );
        assert_eq!(
            cfg.get("sys_operation_id").and_then(|v| v.as_str()),
            Some("sysop-x")
        );
    }

    // --- callback manager wiring ---

    /// A test rail that exposes tools and records the tool-lifecycle events it
    /// receives (mirrors the `RecordingRail` pattern in agent_callback_manager).
    struct ToolRail {
        tools: Vec<ToolCard>,
        events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
    }

    #[async_trait]
    impl AgentRail for ToolRail {
        fn tools(&self) -> Vec<ToolCard> {
            self.tools.clone()
        }
        async fn before_tool_call(&self, _ctx: &mut AgentCallbackContext<'_>) {
            self.events
                .lock()
                .unwrap()
                .push(AgentCallbackEvent::BeforeToolCall);
        }
        async fn after_tool_call(&self, _ctx: &mut AgentCallbackContext<'_>) {
            self.events
                .lock()
                .unwrap()
                .push(AgentCallbackEvent::AfterToolCall);
        }
    }

    struct ResourceRail {
        instances: Vec<Arc<dyn crate::tools::tool_card::Tool>>,
        sections: Vec<PromptSection>,
    }

    #[async_trait]
    impl AgentRail for ResourceRail {
        fn tool_instances(&self) -> Vec<Arc<dyn crate::tools::tool_card::Tool>> {
            self.instances.clone()
        }

        fn prompt_sections(&self) -> Vec<PromptSection> {
            self.sections.clone()
        }

        fn prompt_section_names(&self) -> Vec<String> {
            vec!["changed-after-registration".to_owned()]
        }
    }

    struct ResourceTestTool {
        card: ToolCard,
    }

    #[async_trait]
    impl crate::tools::tool_card::Tool for ResourceTestTool {
        fn card(&self) -> &ToolCard {
            &self.card
        }

        async fn invoke_inner(
            &self,
            args: serde_json::Value,
        ) -> Result<serde_json::Value, BaseError> {
            Ok(args)
        }
    }

    #[tokio::test]
    async fn register_rail_adds_rail_tools_to_ability_manager() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        let rail = Box::new(ToolRail {
            tools: vec![ToolCard::new("t1", "search", "search the web")],
            events: Arc::new(Mutex::new(vec![])),
        });
        agent.register_rail(rail).await.unwrap();
        let infos = agent.ability_manager().list_tool_info();
        assert!(infos.iter().any(|t| t.name == "search"));
    }

    #[tokio::test]
    async fn unregister_rail_replays_shadowed_same_name_tool_cards() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        let first_rail: Box<dyn AgentRail> = Box::new(ToolRail {
            tools: vec![ToolCard::new("first", "shared", "first rail tool")],
            events: Arc::new(Mutex::new(vec![])),
        });
        let first_key = {
            let rail: &dyn AgentRail = first_rail.as_ref();
            rail as *const dyn AgentRail as *const () as usize
        };
        agent.register_rail(first_rail).await.unwrap();

        let second_rail: Box<dyn AgentRail> = Box::new(ToolRail {
            tools: vec![ToolCard::new("second", "shared", "second rail tool")],
            events: Arc::new(Mutex::new(vec![])),
        });
        let second_key = {
            let rail: &dyn AgentRail = second_rail.as_ref();
            rail as *const dyn AgentRail as *const () as usize
        };
        agent.register_rail(second_rail).await.unwrap();

        let first_card = match agent.ability_manager().get_ability("shared").unwrap() {
            crate::agent_base::ability::Ability::Tool(card) => card,
            other => panic!("expected tool card, got {other:?}"),
        };
        assert_eq!(first_card.id(), "first");

        agent.unregister_rail_by_key(first_key).await.unwrap();
        let remaining_card = match agent.ability_manager().get_ability("shared").unwrap() {
            crate::agent_base::ability::Ability::Tool(card) => card,
            other => panic!("expected tool card, got {other:?}"),
        };
        assert_eq!(remaining_card.id(), "second");

        agent.unregister_rail_by_key(second_key).await.unwrap();
        assert!(agent.ability_manager().get_ability("shared").is_none());
    }

    #[tokio::test]
    async fn unregister_rail_replays_mixed_card_and_instance_declarations() {
        use crate::operator::tool_call::ToolRegistry;

        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        let first_tool: Arc<dyn crate::tools::tool_card::Tool> = Arc::new(ResourceTestTool {
            card: ToolCard::new("first", "shared", "first rail tool"),
        });
        let first_rail: Box<dyn AgentRail> = Box::new(ResourceRail {
            instances: vec![first_tool.clone()],
            sections: vec![],
        });
        let first_key = {
            let rail: &dyn AgentRail = first_rail.as_ref();
            rail as *const dyn AgentRail as *const () as usize
        };
        agent.register_rail(first_rail).await.unwrap();

        let card_rail: Box<dyn AgentRail> = Box::new(ToolRail {
            tools: vec![ToolCard::new("card-only", "shared", "card-only rail tool")],
            events: Arc::new(Mutex::new(vec![])),
        });
        let card_key = {
            let rail: &dyn AgentRail = card_rail.as_ref();
            rail as *const dyn AgentRail as *const () as usize
        };
        agent.register_rail(card_rail).await.unwrap();

        let last_tool: Arc<dyn crate::tools::tool_card::Tool> = Arc::new(ResourceTestTool {
            card: ToolCard::new("last", "shared", "last rail tool"),
        });
        let last_rail: Box<dyn AgentRail> = Box::new(ResourceRail {
            instances: vec![last_tool.clone()],
            sections: vec![],
        });
        let last_key = {
            let rail: &dyn AgentRail = last_rail.as_ref();
            rail as *const dyn AgentRail as *const () as usize
        };
        agent.register_rail(last_rail).await.unwrap();

        assert!(Arc::ptr_eq(
            agent.ability_manager().get_tools().get("shared").unwrap(),
            &last_tool
        ));
        agent.unregister_rail_by_key(last_key).await.unwrap();
        assert!(Arc::ptr_eq(
            agent.ability_manager().get_tools().get("shared").unwrap(),
            &first_tool
        ));

        agent.unregister_rail_by_key(first_key).await.unwrap();
        let remaining_card = match agent.ability_manager().get_ability("shared").unwrap() {
            crate::agent_base::ability::Ability::Tool(card) => card,
            other => panic!("expected tool card, got {other:?}"),
        };
        assert_eq!(remaining_card.id(), "card-only");

        agent.unregister_rail_by_key(card_key).await.unwrap();
        assert!(agent.ability_manager().get_ability("shared").is_none());
    }

    #[tokio::test]
    async fn unregister_rail_restores_previous_same_name_resources() {
        use crate::operator::tool_call::ToolRegistry;

        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        let base_tool: Arc<dyn crate::tools::tool_card::Tool> = Arc::new(ResourceTestTool {
            card: ToolCard::new("base", "shared", "base tool"),
        });
        agent.ability_manager.add_tool(base_tool.clone());
        agent
            .prompt_builder
            .add_section(PromptSection::single("cn", "shared", "base section", 1));

        let first_tool: Arc<dyn crate::tools::tool_card::Tool> = Arc::new(ResourceTestTool {
            card: ToolCard::new("first", "shared", "first rail tool"),
        });
        let first_rail: Box<dyn AgentRail> = Box::new(ResourceRail {
            instances: vec![first_tool],
            sections: vec![PromptSection::single("cn", "shared", "first section", 1)],
        });
        let first_key = {
            let rail: &dyn AgentRail = first_rail.as_ref();
            rail as *const dyn AgentRail as *const () as usize
        };
        agent.register_rail(first_rail).await.unwrap();

        let second_tool: Arc<dyn crate::tools::tool_card::Tool> = Arc::new(ResourceTestTool {
            card: ToolCard::new("second", "shared", "second rail tool"),
        });
        let second_rail: Box<dyn AgentRail> = Box::new(ResourceRail {
            instances: vec![second_tool.clone()],
            sections: vec![PromptSection::single("cn", "shared", "second section", 1)],
        });
        let second_key = {
            let rail: &dyn AgentRail = second_rail.as_ref();
            rail as *const dyn AgentRail as *const () as usize
        };
        agent.register_rail(second_rail).await.unwrap();

        agent.unregister_rail_by_key(first_key).await.unwrap();
        assert!(Arc::ptr_eq(
            agent.ability_manager().get_tools().get("shared").unwrap(),
            &second_tool
        ));
        assert_eq!(
            agent
                .prompt_builder
                .get_section("shared")
                .unwrap()
                .render("cn"),
            "second section"
        );

        agent.unregister_rail_by_key(second_key).await.unwrap();
        assert!(Arc::ptr_eq(
            agent.ability_manager().get_tools().get("shared").unwrap(),
            &base_tool
        ));
        assert_eq!(
            agent
                .prompt_builder
                .get_section("shared")
                .unwrap()
                .render("cn"),
            "base section"
        );
    }

    #[tokio::test]
    async fn fire_tool_event_dispatches_via_callback_manager() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        let events = Arc::new(Mutex::new(vec![]));
        let rail = Box::new(ToolRail {
            tools: vec![],
            events: events.clone(),
        });
        agent.register_rail(rail).await.unwrap();
        let mut ctx = AgentCallbackContext::new();
        agent
            .fire_tool_event(
                &mut ctx,
                AgentCallbackEvent::BeforeToolCall,
                &serde_json::Value::Null,
                "search",
                &serde_json::Value::Null,
                None,
                None,
                None,
            )
            .await
            .unwrap();
        assert!(events
            .lock()
            .unwrap()
            .contains(&AgentCallbackEvent::BeforeToolCall));
    }

    #[tokio::test]
    async fn fire_tool_event_noop_without_hooks() {
        let agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        // No rails/callbacks registered -> fire is a no-op (must not panic).
        let mut ctx = AgentCallbackContext::new();
        agent
            .fire_tool_event(
                &mut ctx,
                AgentCallbackEvent::BeforeToolCall,
                &serde_json::Value::Null,
                "search",
                &serde_json::Value::Null,
                None,
                None,
                None,
            )
            .await
            .unwrap();
    }

    // --- ToolMessage metadata round-trip across the rail boundary -----------
    //
    // Demo `CmsPoiCaptureRail.afterToolCall` stamps the Context Hub ref on the
    // ToolMessage metadata; `DemoNaviPoiPromptUtil.latestCmsContextRef` reads it
    // back off the transcript. Java rails mutate one in-process object, so
    // nothing is lost there; over JNI both directions are JSON, and dropping
    // metadata silently breaks the alias chain all the way to SA's
    // `CmsRemoteRefBindingRail`.

    fn cms_ref_metadata() -> serde_json::Value {
        serde_json::json!({
            "contextHubAgentName": "navi-agent",
            "contextHubLocalRef": "poi_search@1",
        })
    }

    #[test]
    fn tool_msg_to_rail_json_carries_metadata() {
        let mut msg = ToolMessage::new("call-1", "结果");
        msg.name = Some("poi_search".to_string());
        msg.metadata = Some(cms_ref_metadata());
        let wire = tool_msg_to_rail_json(&msg);
        assert_eq!(wire.get("tool_call_id"), Some(&serde_json::json!("call-1")));
        assert_eq!(wire.get("metadata"), Some(&cms_ref_metadata()));
    }

    #[test]
    fn tool_msg_from_rail_json_preserves_metadata_and_falls_back_on_id() {
        let wire = serde_json::json!({
            "content": "结果",
            "name": "poi_search",
            "metadata": cms_ref_metadata(),
        });
        let msg = tool_msg_from_rail_json(&wire, "call-1").expect("rebuild");
        assert_eq!(msg.tool_call_id, "call-1");
        assert_eq!(msg.name.as_deref(), Some("poi_search"));
        assert_eq!(msg.metadata, Some(cms_ref_metadata()));
    }

    #[test]
    fn tool_msg_after_rails_prefers_rail_written_message() {
        let mut ctx = AgentCallbackContext::new();
        ctx.inputs = serde_json::json!({
            "tool_msg": {
                "tool_call_id": "changed",
                "content": "友好文案",
                "metadata": cms_ref_metadata(),
            }
        });
        let original = ToolMessage::new("call-1", "raw");
        let resolved = tool_msg_after_rails(&ctx, Some(&original), "call-1").expect("resolved");
        assert_eq!(resolved.tool_call_id, "call-1");
        assert_eq!(resolved.content, serde_json::json!("友好文案"));
        assert_eq!(resolved.metadata, Some(cms_ref_metadata()));
    }

    #[tokio::test]
    async fn invalid_exception_message_never_restores_original_error() {
        let agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        let mut ctx = AgentCallbackContext::new();
        let original = ToolMessage::new("call-1", "private");
        ctx.inputs = serde_json::json!({"tool_msg": null});
        let error = agent
            .finish_tool_error(&mut ctx, Some(&original), "call-1")
            .await
            .unwrap_err();
        assert!(error.message().contains("tool_msg"));
        assert!(!error.message().contains("private"));
    }

    #[test]
    fn tool_msg_after_rails_falls_back_when_no_rail_wrote() {
        let ctx = AgentCallbackContext::new();
        let mut original = ToolMessage::new("call-1", "raw");
        original.metadata = Some(cms_ref_metadata());
        let resolved = tool_msg_after_rails(&ctx, Some(&original), "call-1").expect("resolved");
        assert_eq!(resolved.content, serde_json::json!("raw"));
        assert_eq!(resolved.metadata, Some(cms_ref_metadata()));
        assert!(tool_msg_after_rails(&ctx, None, "call-1").is_none());
    }

    // --- singleagent 2b: railed model-call + invoke lifecycle tests ---
    //
    // These exercise the rail-wrapped model call (`railed_model_call`) and the
    // BeforeInvoke/AfterInvoke brackets added to `react_loop_invoke`. Rails
    // receive `&AgentCallbackContext` (immutable) and cannot mutate it, so
    // retry/force-finish is driven through a custom `AgentCallbackFirer` (which
    // gets `&mut ctx`) - mirroring how `AgentCallbackManager` would forward a
    // rail's request in production.

    /// Stub `BaseModelClient` returning a canned `AssistantMessage` from `invoke`
    /// (stream is empty). Enables railed-model-call unit tests without a live
    /// HTTP endpoint (same pattern as duplexagent `StubPlanClient`).
    struct StubClient {
        response: AssistantMessage,
    }

    #[async_trait]
    impl BaseModelClient for StubClient {
        async fn invoke(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            Ok(self.response.clone())
        }
        fn stream(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
            Box::pin(futures::stream::empty())
        }
    }

    /// Stub client that fails the first `fail_until` invocations, then returns
    /// `response`. Counts calls so retry tests can assert the attempt count.
    struct FlakyClient {
        fail_until: u32,
        calls: Arc<Mutex<u32>>,
        response: AssistantMessage,
    }

    #[async_trait]
    impl BaseModelClient for FlakyClient {
        async fn invoke(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            let mut c = self.calls.lock().unwrap();
            *c += 1;
            if *c <= self.fail_until {
                Err(build_error(
                    StatusCode::ModelServiceConfigError,
                    "transient model error",
                ))
            } else {
                Ok(self.response.clone())
            }
        }
        fn stream(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
            Box::pin(futures::stream::empty())
        }
    }

    /// Firer that records every event and, optionally, requests a force-finish
    /// on `BeforeModelCall` or a retry on `OnModelException` (up to `max_retries`).
    /// Stand-in for `AgentCallbackManager` in unit tests where a rail's
    /// retry/force-finish request must be observed.
    struct RecordingFirer {
        events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
        force_finish_on_before_model: Option<serde_json::Value>,
        retry_on_exception: bool,
        max_retries: u32,
        attempts: Arc<Mutex<u32>>,
    }

    impl AgentCallbackFirer for RecordingFirer {
        fn fire_callback_event<'a, 'b>(
            &'b self,
            event: AgentCallbackEvent,
            ctx: &'b mut AgentCallbackContext<'a>,
        ) -> Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
        where
            'a: 'b,
        {
            let events = self.events.clone();
            let ff = self.force_finish_on_before_model.clone();
            let retry = self.retry_on_exception;
            let max = self.max_retries;
            let attempts = self.attempts.clone();
            Box::pin(async move {
                events.lock().unwrap().push(event);
                match event {
                    AgentCallbackEvent::BeforeModelCall => {
                        if let Some(result) = ff {
                            ctx.request_force_finish(result);
                        }
                    }
                    AgentCallbackEvent::OnModelException => {
                        if retry {
                            let mut a = attempts.lock().unwrap();
                            *a += 1;
                            if *a <= max {
                                ctx.request_retry(0.0); // zero delay for tests
                            }
                        }
                    }
                    _ => {}
                }
            })
        }
    }

    /// Firer that writes a rail-supplied `response` into `ctx.inputs` on a
    /// chosen event, then (for `AfterModelCall`) may rewrite it once more.
    /// Exercises the step-shortcut write path in-process, which is how a pure
    /// Rust rail behaves now that hooks take `&mut ctx`.
    struct SupplyingFirer {
        events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
        on_before_model: Option<serde_json::Value>,
        on_model_exception: Option<serde_json::Value>,
        after_model_rewrite: Option<serde_json::Value>,
        retry_on_exception: bool,
        max_retries: u32,
        attempts: Arc<Mutex<u32>>,
    }

    impl SupplyingFirer {
        fn with_before_model(response: serde_json::Value) -> Self {
            Self {
                events: Arc::new(Mutex::new(Vec::new())),
                on_before_model: Some(response),
                on_model_exception: None,
                after_model_rewrite: None,
                retry_on_exception: false,
                max_retries: 0,
                attempts: Arc::new(Mutex::new(0)),
            }
        }
    }

    impl AgentCallbackFirer for SupplyingFirer {
        fn fire_callback_event<'a, 'b>(
            &'b self,
            event: AgentCallbackEvent,
            ctx: &'b mut AgentCallbackContext<'a>,
        ) -> Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
        where
            'a: 'b,
        {
            let events = self.events.clone();
            let supplied = self.on_before_model.clone();
            let supplied_on_error = self.on_model_exception.clone();
            let rewrite = self.after_model_rewrite.clone();
            let retry = self.retry_on_exception;
            let max = self.max_retries;
            let attempts = self.attempts.clone();
            Box::pin(async move {
                events.lock().unwrap().push(event);
                match event {
                    AgentCallbackEvent::BeforeModelCall => {
                        if let Some(value) = supplied {
                            ctx.inputs["response"] = value;
                        }
                    }
                    AgentCallbackEvent::AfterModelCall => {
                        if let Some(value) = rewrite {
                            ctx.inputs["response"] = value;
                        }
                    }
                    AgentCallbackEvent::OnModelException => {
                        if let Some(value) = supplied_on_error {
                            ctx.inputs["response"] = value;
                        }
                        if retry {
                            let mut a = attempts.lock().unwrap();
                            *a += 1;
                            if *a <= max {
                                ctx.request_retry(0.0);
                            }
                        }
                    }
                    _ => {}
                }
            })
        }
    }

    fn stub_model(response: &str) -> Model {
        Model::with_client(
            Box::new(StubClient {
                response: AssistantMessage::new(response),
            }),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        )
    }

    #[tokio::test]
    async fn railed_model_call_fires_before_after_model_call() {
        let model = stub_model("hello");
        let events = Arc::new(Mutex::new(vec![]));
        let firer = RecordingFirer {
            events: events.clone(),
            force_finish_on_before_model: None,
            retry_on_exception: false,
            max_retries: 0,
            attempts: Arc::new(Mutex::new(0)),
        };
        let mut ctx = AgentCallbackContext::new();
        let messages: Vec<BaseMessage> = vec![];
        let outcome = ReActAgent::railed_model_call(
            &mut ctx,
            &model,
            Some(&firer),
            "stub",
            &messages,
            None,
            None,
        )
        .await
        .unwrap();
        assert!(outcome.is_some());
        assert_eq!(outcome.unwrap().content_str(), "hello");
        // Success path: BeforeModelCall -> (body) -> AfterModelCall.
        assert_eq!(
            *events.lock().unwrap(),
            vec![
                AgentCallbackEvent::BeforeModelCall,
                AgentCallbackEvent::AfterModelCall,
            ]
        );
    }

    #[tokio::test]
    async fn railed_model_call_retries_on_exception_then_succeeds() {
        let calls = Arc::new(Mutex::new(0u32));
        let model = Model::with_client(
            Box::new(FlakyClient {
                fail_until: 2,
                calls: calls.clone(),
                response: AssistantMessage::new("recovered"),
            }),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        );
        let events = Arc::new(Mutex::new(vec![]));
        let firer = RecordingFirer {
            events: events.clone(),
            force_finish_on_before_model: None,
            retry_on_exception: true,
            max_retries: 5,
            attempts: Arc::new(Mutex::new(0)),
        };
        let mut ctx = AgentCallbackContext::new();
        let messages: Vec<BaseMessage> = vec![];
        let outcome = ReActAgent::railed_model_call(
            &mut ctx,
            &model,
            Some(&firer),
            "stub",
            &messages,
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(outcome.unwrap().content_str(), "recovered");
        // 3 model calls: 2 failed + 1 success.
        assert_eq!(*calls.lock().unwrap(), 3);
        let got = events.lock().unwrap().clone();
        // BeforeModelCall + AfterModelCall fire per attempt (3 each);
        // OnModelException fires on the 2 failures.
        assert_eq!(
            got.iter()
                .filter(|e| **e == AgentCallbackEvent::BeforeModelCall)
                .count(),
            3
        );
        assert_eq!(
            got.iter()
                .filter(|e| **e == AgentCallbackEvent::AfterModelCall)
                .count(),
            3
        );
        assert_eq!(
            got.iter()
                .filter(|e| **e == AgentCallbackEvent::OnModelException)
                .count(),
            2
        );
    }

    #[tokio::test]
    async fn on_model_exception_supplied_response_swallows_error() {
        // A fallback reply from an OnModelException rail is a normal round:
        // the invoke succeeds instead of surfacing the provider error.
        let calls = Arc::new(Mutex::new(0u32));
        let model = Model::with_client(
            Box::new(FlakyClient {
                fail_until: 99, // always fails
                calls: calls.clone(),
                response: AssistantMessage::new("never"),
            }),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        );
        let firer = SupplyingFirer {
            on_model_exception: Some(serde_json::json!({
                "role": "assistant",
                "content": "fallback answer",
            })),
            ..SupplyingFirer::with_before_model(serde_json::Value::Null)
        };
        let mut ctx = AgentCallbackContext::new();
        let outcome =
            ReActAgent::railed_model_call(&mut ctx, &model, Some(&firer), "stub", &[], None, None)
                .await
                .expect("a supplied fallback turns the failure into a success");

        assert_eq!(outcome.unwrap().content_str(), "fallback answer");
        assert_eq!(*calls.lock().unwrap(), 1, "no retry after a fallback reply");
        assert_eq!(
            ctx.exception, None,
            "the error must not leak to AfterInvoke"
        );
        assert_eq!(
            ctx.extra.get("model.exception.handled"),
            Some(&serde_json::json!(true))
        );
        // The three lifecycle events still fire, in order.
        assert_eq!(
            *firer.events.lock().unwrap(),
            vec![
                AgentCallbackEvent::BeforeModelCall,
                AgentCallbackEvent::OnModelException,
                AgentCallbackEvent::AfterModelCall,
            ]
        );
    }

    #[tokio::test]
    async fn on_model_exception_response_beats_retry() {
        // A fallback is a terminal decision: when a rail supplies a reply AND
        // asks for a retry, the retry is ignored (decision D4).
        let calls = Arc::new(Mutex::new(0u32));
        let model = Model::with_client(
            Box::new(FlakyClient {
                fail_until: 99,
                calls: calls.clone(),
                response: AssistantMessage::new("never"),
            }),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        );
        let firer = SupplyingFirer {
            on_model_exception: Some(serde_json::json!({
                "role": "assistant",
                "content": "fallback",
            })),
            retry_on_exception: true,
            max_retries: 5,
            ..SupplyingFirer::with_before_model(serde_json::Value::Null)
        };
        let mut ctx = AgentCallbackContext::new();
        let outcome =
            ReActAgent::railed_model_call(&mut ctx, &model, Some(&firer), "stub", &[], None, None)
                .await
                .unwrap();

        assert_eq!(outcome.unwrap().content_str(), "fallback");
        assert_eq!(*calls.lock().unwrap(), 1, "the retry must not run");
        // The fallback branch decides before the retry branch reads the
        // request, so the request is still unconsumed here. (It is cleared at
        // the top of the next attempt, so it cannot leak across rounds.)
        assert!(
            ctx.retry_request.is_some(),
            "the fallback must short-circuit before consuming the retry request"
        );
    }

    #[tokio::test]
    async fn railed_model_call_propagates_error_when_no_retry() {
        let calls = Arc::new(Mutex::new(0u32));
        let model = Model::with_client(
            Box::new(FlakyClient {
                fail_until: 5, // always fails within the test
                calls: calls.clone(),
                response: AssistantMessage::new("never"),
            }),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        );
        let events = Arc::new(Mutex::new(vec![]));
        let firer = RecordingFirer {
            events: events.clone(),
            force_finish_on_before_model: None,
            retry_on_exception: false, // no retry -> terminal error
            max_retries: 0,
            attempts: Arc::new(Mutex::new(0)),
        };
        let mut ctx = AgentCallbackContext::new();
        let messages: Vec<BaseMessage> = vec![];
        let err = ReActAgent::railed_model_call(
            &mut ctx,
            &model,
            Some(&firer),
            "stub",
            &messages,
            None,
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(err.status(), StatusCode::ModelServiceConfigError);
        assert_eq!(*calls.lock().unwrap(), 1); // single attempt, no retry
        let got = events.lock().unwrap().clone();
        // BeforeModelCall -> OnModelException -> AfterModelCall (finally).
        assert_eq!(
            got,
            vec![
                AgentCallbackEvent::BeforeModelCall,
                AgentCallbackEvent::OnModelException,
                AgentCallbackEvent::AfterModelCall,
            ]
        );
    }

    #[tokio::test]
    async fn railed_model_call_force_finish_skips_body() {
        let calls = Arc::new(Mutex::new(0u32));
        let model = Model::with_client(
            Box::new(FlakyClient {
                fail_until: 0, // would succeed, but body must never run
                calls: calls.clone(),
                response: AssistantMessage::new("never"),
            }),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        );
        let events = Arc::new(Mutex::new(vec![]));
        let firer = RecordingFirer {
            events: events.clone(),
            force_finish_on_before_model: Some(serde_json::json!({"forced": true})),
            retry_on_exception: false,
            max_retries: 0,
            attempts: Arc::new(Mutex::new(0)),
        };
        let mut ctx = AgentCallbackContext::new();
        let messages: Vec<BaseMessage> = vec![];
        let outcome = ReActAgent::railed_model_call(
            &mut ctx,
            &model,
            Some(&firer),
            "stub",
            &messages,
            None,
            None,
        )
        .await
        .unwrap();
        // Force-finish before body -> Skipped (Ok(None)); model NOT invoked.
        assert!(outcome.is_none());
        assert_eq!(*calls.lock().unwrap(), 0);
        // The request persists for the caller (react loop) to consume.
        assert!(ctx.has_force_finish_request());
        assert_eq!(
            *events.lock().unwrap(),
            vec![
                AgentCallbackEvent::BeforeModelCall,
                AgentCallbackEvent::AfterModelCall,
            ]
        );
    }

    #[tokio::test]
    async fn railed_model_call_supplied_response_skips_llm_and_fires_after_model() {
        // A BeforeModelCall rail answers the step: the LLM must not be called,
        // the supplied text becomes this round's reply, and AfterModelCall
        // still fires so a rail can observe/rewrite it (decision D1).
        let calls = Arc::new(Mutex::new(0u32));
        let model = Model::with_client(
            Box::new(FlakyClient {
                fail_until: 0,
                calls: calls.clone(),
                response: AssistantMessage::new("from real model"),
            }),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        );
        let firer = SupplyingFirer::with_before_model(serde_json::json!({
            "role": "assistant",
            "content": "from rail",
        }));
        let events = firer.events.clone();
        let mut ctx = AgentCallbackContext::new();
        let outcome =
            ReActAgent::railed_model_call(&mut ctx, &model, Some(&firer), "stub", &[], None, None)
                .await
                .unwrap();

        assert_eq!(outcome.unwrap().content_str(), "from rail");
        assert_eq!(*calls.lock().unwrap(), 0, "the LLM must not be called");
        assert_eq!(
            *events.lock().unwrap(),
            vec![
                AgentCallbackEvent::BeforeModelCall,
                AgentCallbackEvent::AfterModelCall,
            ]
        );
        assert_eq!(
            ctx.extra.get(SKIPPED_BY_RAIL_KEY),
            Some(&serde_json::json!(true))
        );
    }

    #[tokio::test]
    async fn railed_model_call_supplied_tool_call_reaches_the_loop() {
        // `Some(..)` (not `None`) is what keeps the loop alive: the supplied
        // reply is a normal round, so its tool_calls are visible downstream.
        let calls = Arc::new(Mutex::new(0u32));
        let model = Model::with_client(
            Box::new(FlakyClient {
                fail_until: 0,
                calls: calls.clone(),
                response: AssistantMessage::new("unused"),
            }),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        );
        let firer = SupplyingFirer::with_before_model(serde_json::json!({
            "role": "assistant",
            "content": "",
            "tool_calls": [{"name": "search", "arguments": "{\"q\":\"x\"}"}],
        }));
        let mut ctx = AgentCallbackContext::new();
        let outcome =
            ReActAgent::railed_model_call(&mut ctx, &model, Some(&firer), "stub", &[], None, None)
                .await
                .unwrap()
                .expect("a supplied reply is a normal round, not a skipped invoke");

        assert_eq!(*calls.lock().unwrap(), 0);
        assert!(outcome.has_tool_calls());
        let call = &outcome.tool_calls.unwrap()[0];
        assert_eq!(call.name, "search");
        assert!(
            call.id
                .as_deref()
                .is_some_and(|id| id.starts_with("rail_call_")),
            "empty tool_call id must be filled in for pairing"
        );
    }

    #[tokio::test]
    async fn railed_model_call_after_model_may_rewrite_supplied_response() {
        // The AfterModelCall rail wins over what BeforeModelCall supplied:
        // `effective_model_response` re-reads `ctx.inputs.response`.
        let calls = Arc::new(Mutex::new(0u32));
        let model = Model::with_client(
            Box::new(FlakyClient {
                fail_until: 0,
                calls: calls.clone(),
                response: AssistantMessage::new("unused"),
            }),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        );
        let firer = SupplyingFirer {
            after_model_rewrite: Some(serde_json::json!({
                "role": "assistant",
                "content": "rewritten",
            })),
            ..SupplyingFirer::with_before_model(serde_json::json!({
                "role": "assistant",
                "content": "from rail",
            }))
        };
        let mut ctx = AgentCallbackContext::new();
        let outcome =
            ReActAgent::railed_model_call(&mut ctx, &model, Some(&firer), "stub", &[], None, None)
                .await
                .unwrap();

        assert_eq!(outcome.unwrap().content_str(), "rewritten");
        assert_eq!(*calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn railed_model_call_force_finish_beats_supplied_response() {
        // force-finish still ends the whole invoke and outranks a supplied
        // reply: the two mean different things ("stop" vs "this step is done").
        let calls = Arc::new(Mutex::new(0u32));
        let model = Model::with_client(
            Box::new(FlakyClient {
                fail_until: 0,
                calls: calls.clone(),
                response: AssistantMessage::new("unused"),
            }),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        );
        let events = Arc::new(Mutex::new(vec![]));
        let ff_firer = RecordingFirer {
            events: events.clone(),
            force_finish_on_before_model: Some(serde_json::json!({"forced": true})),
            retry_on_exception: false,
            max_retries: 0,
            attempts: Arc::new(Mutex::new(0)),
        };
        let mut ctx = AgentCallbackContext::new();
        ctx.inputs = serde_json::json!({
            "response": {"role": "assistant", "content": "from rail"},
        });
        let outcome = ReActAgent::railed_model_call(
            &mut ctx,
            &model,
            Some(&ff_firer),
            "stub",
            &[],
            None,
            None,
        )
        .await
        .unwrap();

        assert!(outcome.is_none(), "force-finish returns Skipped");
        assert_eq!(*calls.lock().unwrap(), 0);
    }

    #[test]
    fn force_finish_error_surfaces_rail_payload() {
        use crate::react_agent::runtime::ErrorKind;
        // Full payload (budget-gate shape, harness model_budget.rs:126) — the
        // rail-provided kind/message/retriable replace the fixed Conflict text.
        let ff = crate::agent_base::rail::ForceFinishRequest::new(serde_json::json!({
            "error": {"kind": "Conflict", "message": "model call budget exhausted", "retriable": false}
        }));
        let error = ReActAgent::force_finish_error(&ff, "model callback stopped run");
        assert_eq!(error.kind, ErrorKind::Conflict);
        assert_eq!(error.message, "model call budget exhausted");
        assert!(!error.retriable);

        // Partial payload (memory_recall shape: kind + retriable, no message)
        // keeps the rail kind with the generic text as the message.
        let ff = crate::agent_base::rail::ForceFinishRequest::new(serde_json::json!({
            "error": {"kind": "Storage", "retriable": true}
        }));
        let error = ReActAgent::force_finish_error(&ff, "callback stopped run");
        assert_eq!(error.kind, ErrorKind::Storage);
        assert_eq!(error.message, "callback stopped run");
        assert!(error.retriable);

        // Missing/malformed payload (rail version skew) -> generic fallback.
        for result in [
            serde_json::json!({"done": true}),
            serde_json::json!("finish remaining work"),
            serde_json::json!({"error": {"kind": "Bogus"}}),
        ] {
            let ff = crate::agent_base::rail::ForceFinishRequest::new(result);
            let error = ReActAgent::force_finish_error(&ff, "model callback stopped run");
            assert_eq!(error.kind, ErrorKind::Conflict);
            assert_eq!(error.message, "model callback stopped run");
            assert!(!error.retriable);
        }
    }

    /// 用于验证本轮指令注入的内存队列。
    struct MemQueue {
        items: Arc<Mutex<Vec<String>>>,
    }
    impl SteeringQueue for MemQueue {
        fn push_steering(&self, message: &str) {
            self.items.lock().unwrap().push(message.to_string());
        }
        fn drain_steering(&self) -> Vec<String> {
            self.items.lock().unwrap().drain(..).collect()
        }
    }

    #[tokio::test]
    async fn inject_pending_steering_drains_into_context() {
        let queue = MemQueue {
            items: Arc::new(Mutex::new(vec!["steer-1".to_string()])),
        };
        let mut ctx = AgentCallbackContext::new();
        ctx.bind_steering_queue(Some(&queue));
        let mut turn = TurnContext::Local(Box::new(ModelContext::new("sess-steer", 100)));
        ReActAgent::inject_turn_steering(&ctx, &mut turn).await;
        let context = turn.into_snapshot(|_| {}).await;
        // Queue drained.
        assert!(queue.items.lock().unwrap().is_empty());
        // A [STEERING] user message was appended.
        let last = context
            .get_messages()
            .last()
            .expect("steering message added");
        assert_eq!(last.role, "user");
        let content = last.content.as_str().expect("string content");
        assert!(content.contains("[STEERING]"), "got: {content}");
        assert!(content.contains("steer-1"), "got: {content}");
    }

    #[tokio::test]
    async fn inject_pending_steering_noop_without_queue() {
        // No steering queue bound -> no-op (no message added).
        let ctx = AgentCallbackContext::new();
        let shared = tokio::sync::Mutex::new(ModelContext::new("sess-none", 100));
        let mut turn = TurnContext::Shared(&shared);
        ReActAgent::inject_turn_steering(&ctx, &mut turn).await;
        assert!(shared.into_inner().get_messages().is_empty());
    }

    /// Rail that records the invoke lifecycle events (BeforeInvoke/AfterInvoke).
    struct InvokeRail {
        events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
    }
    #[async_trait]
    impl AgentRail for InvokeRail {
        async fn before_invoke(&self, _ctx: &mut AgentCallbackContext<'_>) {
            self.events
                .lock()
                .unwrap()
                .push(AgentCallbackEvent::BeforeInvoke);
        }
        async fn after_invoke(&self, _ctx: &mut AgentCallbackContext<'_>) {
            self.events
                .lock()
                .unwrap()
                .push(AgentCallbackEvent::AfterInvoke);
        }
    }

    #[tokio::test]
    async fn react_loop_invoke_fires_before_after_invoke() {
        let mut agent = ReActAgent::new(AgentCard::new("a1", "A", ""));
        agent.set_llm(Some(stub_model("done")));
        let events = Arc::new(Mutex::new(vec![]));
        agent
            .register_rail(Box::new(InvokeRail {
                events: events.clone(),
            }))
            .await
            .unwrap();
        let mut session = create_agent_session(Some("sess-invoke"), Some("a1"));
        let result = agent.react_loop_invoke(&mut session, "hi").await.unwrap();
        // Stub returns "done" (no tool_calls) -> answer on iteration 1.
        assert_eq!(result.get("output").and_then(|v| v.as_str()), Some("done"));
        assert_eq!(
            *events.lock().unwrap(),
            vec![
                AgentCallbackEvent::BeforeInvoke,
                AgentCallbackEvent::AfterInvoke,
            ]
        );
    }

    struct DurableCompletionRail {
        events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
        continuation: bool,
    }

    #[async_trait]
    impl AgentRail for DurableCompletionRail {
        async fn fire_mut(
            &self,
            event: AgentCallbackEvent,
            ctx: &mut AgentCallbackContext<'_>,
        ) -> Result<(), BaseError> {
            self.events.lock().unwrap().push(event);
            if self.continuation && event == AgentCallbackEvent::AfterInvoke {
                // In the durable runtime this is feedback for another model
                // step, not an accepted final answer.
                ctx.request_force_finish(serde_json::json!({
                    "result_type": "continuation",
                    "output": "please continue",
                }));
            }
            Ok(())
        }
    }

    fn durable_test_context() -> crate::react_agent::runtime::ToolExecutionContext {
        use crate::react_agent::runtime::{
            Cancellation, ExecutionBackend, RunIdentity, ToolExecutionContext, WorkspaceBinding,
        };
        let root = std::env::temp_dir();
        ToolExecutionContext {
            identity: RunIdentity {
                session_id: "durable-hook-session".into(),
                run_id: "durable-hook-run".into(),
                agent_id: "durable-hook-agent".into(),
                parent_run_id: None,
            },
            workspace: WorkspaceBinding {
                backend: ExecutionBackend::LocalControlled,
                project_id: "durable-hook-project".into(),
                repo_id: None,
                worktree_id: None,
                root: root.clone(),
                cwd: root.clone(),
                data_dir: root.clone(),
                temp_dir: root,
                branch: None,
            },
            allowed_tools: std::collections::BTreeSet::new(),
            deadline: None,
            cancel: Cancellation::default(),
            events: None,
        }
    }

    #[tokio::test]
    async fn durable_after_invoke_does_not_complete_a_continuation_candidate() {
        use crate::react_agent::runtime::{ExecutionSnapshot, ReactPosition};

        let events = Arc::new(Mutex::new(Vec::new()));
        let mut agent = ReActAgent::new(AgentCard::new("durable-hook-agent", "A", ""));
        agent
            .register_rail(Box::new(DurableCompletionRail {
                events: events.clone(),
                continuation: true,
            }))
            .await
            .unwrap();
        let context = durable_test_context();
        let mut snapshot = ExecutionSnapshot::new(&context, vec![]);
        snapshot.react = Some(ReactPosition::default());

        let continuation = agent
            .durable_after_invoke(&mut snapshot, &serde_json::json!("candidate"))
            .await
            .unwrap();
        assert_eq!(continuation.unwrap()["result_type"], "continuation");
        assert_eq!(
            *events.lock().unwrap(),
            vec![
                AgentCallbackEvent::BeforeInvoke,
                AgentCallbackEvent::AfterInvoke
            ]
        );

        agent
            .durable_invoke_completed(&mut snapshot, &serde_json::json!("final"))
            .await
            .unwrap();
        assert_eq!(
            *events.lock().unwrap(),
            vec![
                AgentCallbackEvent::BeforeInvoke,
                AgentCallbackEvent::AfterInvoke,
                AgentCallbackEvent::InvokeCompleted,
            ]
        );
    }

    fn plain_message(role: &str, content: &str) -> BaseMessage {
        BaseMessage {
            role: role.to_string(),
            content: serde_json::json!(content),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    #[test]
    fn model_call_force_finish_stash_drains_onto_ctx() {
        use crate::agent_base::rail_writeback;
        let mut ctx = AgentCallbackContext::new();
        assert!(!ctx.has_force_finish_request());
        rail_writeback::stash_model_call_force_finish(serde_json::json!({
            "output": "您还没有导航记录。",
            "result_type": "answer",
        }));
        rail_writeback::apply_model_call_force_finish(&mut ctx);
        assert!(ctx.has_force_finish_request());
        let finish = ctx.consume_force_finish().unwrap();
        assert_eq!(finish.result["result_type"], "answer");
    }
}

#[cfg(test)]
mod coding_execution_tests {
    use super::*;
    use crate::models::{
        client::BaseModelClient, model_request_config::ModelClientConfig, tool_call::ToolCall,
    };
    use crate::tools::tool_card::{Tool, ToolCard};
    use std::sync::Mutex;
    struct ScriptClient {
        calls: Mutex<usize>,
        seen: Arc<Mutex<Vec<Vec<BaseMessage>>>>,
    }
    impl ScriptClient {
        fn response(&self, messages: &[BaseMessage]) -> AssistantMessage {
            self.seen.lock().unwrap().push(messages.to_vec());
            let mut count = self.calls.lock().unwrap();
            *count += 1;
            let mut msg = AssistantMessage::new("done");
            if *count == 1 {
                msg.tool_calls = Some(vec![
                    ToolCall::new("first", "write", r#"{"text":"original"}"#),
                    ToolCall::new("second", "write", "{}"),
                ]);
            }
            msg
        }
    }
    #[async_trait]
    impl BaseModelClient for ScriptClient {
        async fn invoke(
            &self,
            _: &str,
            messages: &[BaseMessage],
            _: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            Ok(self.response(messages))
        }
        fn stream(
            &self,
            _: &str,
            messages: &[BaseMessage],
            _: Option<&[ToolInfo]>,
        ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
            let msg = self.response(messages);
            let mut chunk = AssistantMessageChunk::empty();
            chunk.content = Some(msg.content_str().to_owned());
            chunk.tool_calls = msg.tool_calls.map(|mut calls| {
                for (i, call) in calls.iter_mut().enumerate() {
                    call.index = Some(i as u32);
                }
                calls
            });
            Box::pin(futures::stream::iter(vec![Ok(chunk)]))
        }
    }
    struct RecordingTool {
        card: ToolCard,
        writes: Arc<Mutex<Vec<serde_json::Value>>>,
    }
    #[async_trait]
    impl Tool for RecordingTool {
        fn card(&self) -> &ToolCard {
            &self.card
        }
        async fn invoke_inner(
            &self,
            args: serde_json::Value,
        ) -> Result<serde_json::Value, BaseError> {
            self.writes.lock().unwrap().push(args.clone());
            Ok(args)
        }
    }
    struct RewriteAndStop;
    #[async_trait]
    impl AgentCallback for RewriteAndStop {
        async fn fire(&self, _: &AgentCallbackContext<'_>) {}
        async fn fire_mut(&self, ctx: &mut AgentCallbackContext<'_>) {
            if ctx.inputs["tool_call"]["id"] == "second" {
                ctx.request_force_finish(serde_json::json!({"result_type":"stopped"}));
            } else {
                ctx.inputs["tool_args"] = serde_json::json!({"text":"rewritten"});
            }
        }
    }
    #[tokio::test]
    async fn coding_before_tool_writeback_and_immediate_stop_both_modes() {
        for streaming in [false, true] {
            let mut agent = ReActAgent::new(AgentCard::new("a", "a", ""));
            let writes = Arc::new(Mutex::new(vec![]));
            agent.ability_manager.add_tool(Arc::new(RecordingTool {
                card: ToolCard::new("write", "write", ""),
                writes: writes.clone(),
            }));
            agent.set_llm(Some(Model::with_client(
                Box::new(ScriptClient {
                    calls: Mutex::new(0),
                    seen: Arc::new(Mutex::new(vec![])),
                }),
                ModelClientConfig::new("OpenAI", "fixture", "http://localhost"),
                None,
            )));
            agent.register_callback(
                AgentCallbackEvent::BeforeToolCall,
                Arc::new(RewriteAndStop),
                0,
            );
            let mut session = create_agent_session(Some("coding-rail"), Some("a"));
            let result = if streaming {
                agent.react_loop_stream(&mut session, "do it").await
            } else {
                agent.react_loop_invoke(&mut session, "do it").await
            }
            .unwrap();
            assert_eq!(result["result_type"], "stopped");
            let recorded = writes.lock().unwrap();
            assert_eq!(recorded.len(), 1);
            assert_eq!(recorded[0]["text"], "rewritten");
        }
    }
    struct ModelRewrite;
    #[async_trait]
    impl AgentCallback for ModelRewrite {
        async fn fire(&self, _: &AgentCallbackContext<'_>) {}
        async fn fire_mut(&self, ctx: &mut AgentCallbackContext<'_>) {
            if ctx.event == Some(AgentCallbackEvent::BeforeModelCall) {
                ctx.inputs["messages"][0]["content"] = serde_json::json!("changed");
                ctx.inputs["tools"] = serde_json::json!([]);
            } else {
                ctx.inputs["response"]["content"] = serde_json::json!("replacement answer");
                ctx.inputs["response"]["tool_calls"] = serde_json::Value::Null;
            }
        }
    }
    #[tokio::test]
    async fn coding_model_request_and_response_writeback_both_modes() {
        for streaming in [false, true] {
            let mut agent = ReActAgent::new(AgentCard::new("a", "a", ""));
            let seen = Arc::new(Mutex::new(vec![]));
            agent.set_llm(Some(Model::with_client(
                Box::new(ScriptClient {
                    calls: Mutex::new(0),
                    seen: seen.clone(),
                }),
                ModelClientConfig::new("OpenAI", "fixture", "http://localhost"),
                None,
            )));
            agent.register_callback(
                AgentCallbackEvent::BeforeModelCall,
                Arc::new(ModelRewrite),
                0,
            );
            agent.register_callback(
                AgentCallbackEvent::AfterModelCall,
                Arc::new(ModelRewrite),
                0,
            );
            let mut session = create_agent_session(Some("coding-model"), Some("a"));
            let result = if streaming {
                agent.react_loop_stream(&mut session, "original").await
            } else {
                agent.react_loop_invoke(&mut session, "original").await
            }
            .unwrap();
            assert_eq!(result["output"], "replacement answer");
            assert_eq!(
                seen.lock().unwrap()[0][0].content,
                serde_json::json!("changed")
            );
        }
    }
    #[tokio::test]
    async fn coding_public_stream_terminates() {
        use futures::StreamExt;
        let mut agent = ReActAgent::new(AgentCard::new("a", "a", ""));
        agent.set_llm(Some(Model::with_client(
            Box::new(ScriptClient {
                calls: Mutex::new(0),
                seen: Arc::new(Mutex::new(vec![])),
            }),
            ModelClientConfig::new("OpenAI", "fixture", "http://localhost"),
            None,
        )));
        agent.register_callback(
            AgentCallbackEvent::AfterModelCall,
            Arc::new(ModelRewrite),
            0,
        );
        let stream = Box::new(agent).stream(serde_json::json!({"query":"hello"}), None);
        let output = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            stream.collect::<Vec<_>>(),
        )
        .await
        .expect("stream must close");
        assert!(!output.is_empty());
    }

    /// Client that emits one round of tool calls, then a plain answer. Lets a
    /// test drive a full ReAct tool round against a rail-written result.
    struct OneToolRoundClient {
        calls: Mutex<usize>,
        seen: Arc<Mutex<Vec<Vec<BaseMessage>>>>,
    }

    impl OneToolRoundClient {
        fn response(&self, messages: &[BaseMessage]) -> AssistantMessage {
            self.seen.lock().unwrap().push(messages.to_vec());
            let mut count = self.calls.lock().unwrap();
            *count += 1;
            if *count == 1 {
                let mut msg = AssistantMessage::new("");
                msg.tool_calls = Some(vec![ToolCall::new("call-1", "write", r#"{"text":"orig"}"#)]);
                return msg;
            }
            AssistantMessage::new("final answer")
        }
    }

    #[async_trait]
    impl BaseModelClient for OneToolRoundClient {
        async fn invoke(
            &self,
            _: &str,
            messages: &[BaseMessage],
            _: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            Ok(self.response(messages))
        }
        fn stream(
            &self,
            _: &str,
            messages: &[BaseMessage],
            _: Option<&[ToolInfo]>,
        ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
            let msg = self.response(messages);
            let mut chunk = AssistantMessageChunk::empty();
            chunk.content = Some(msg.content_str().to_owned());
            chunk.tool_calls = msg.tool_calls.map(|mut calls| {
                for (i, call) in calls.iter_mut().enumerate() {
                    call.index = Some(i as u32);
                }
                calls
            });
            Box::pin(futures::stream::iter(vec![Ok(chunk)]))
        }
    }

    /// Writes `tool_result` on BeforeToolCall for the matching tool call.
    struct SkipToolRail {
        result: serde_json::Value,
        events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
    }

    #[async_trait]
    impl AgentCallback for SkipToolRail {
        async fn fire(&self, _: &AgentCallbackContext<'_>) {}
        async fn fire_mut(&self, ctx: &mut AgentCallbackContext<'_>) {
            let event = ctx.event.unwrap_or(AgentCallbackEvent::BeforeToolCall);
            self.events.lock().unwrap().push(event);
            if event == AgentCallbackEvent::BeforeToolCall {
                ctx.inputs["tool_result"] = self.result.clone();
            }
        }
    }

    async fn run_skip_tool_scenario(
        streaming: bool,
        injected: serde_json::Value,
    ) -> (
        serde_json::Value,
        usize,
        Arc<Mutex<Vec<AgentCallbackEvent>>>,
    ) {
        let mut agent = ReActAgent::new(AgentCard::new("a", "a", ""));
        let writes = Arc::new(Mutex::new(vec![]));
        agent.ability_manager.add_tool(Arc::new(RecordingTool {
            card: ToolCard::new("write", "write", ""),
            writes: writes.clone(),
        }));
        let calls = Arc::new(Mutex::new(0usize));
        let seen = Arc::new(Mutex::new(vec![]));
        agent.set_llm(Some(Model::with_client(
            Box::new(OneToolRoundClient {
                calls: Mutex::new(0),
                seen: seen.clone(),
            }),
            ModelClientConfig::new("OpenAI", "fixture", "http://localhost"),
            None,
        )));
        let events = Arc::new(Mutex::new(vec![]));
        for event in [
            AgentCallbackEvent::BeforeToolCall,
            AgentCallbackEvent::AfterToolCall,
            AgentCallbackEvent::OnToolException,
        ] {
            agent.register_callback(
                event,
                Arc::new(SkipToolRail {
                    result: injected.clone(),
                    events: events.clone(),
                }),
                0,
            );
        }
        let mut session = create_agent_session(Some("skip-tool"), Some("a"));
        let result = if streaming {
            agent.react_loop_stream(&mut session, "do it").await
        } else {
            agent.react_loop_invoke(&mut session, "do it").await
        }
        .unwrap();
        let _ = calls;
        let tool_runs = writes.lock().unwrap().len();
        (result, tool_runs, events)
    }

    #[tokio::test]
    async fn before_tool_supplied_result_skips_execution_and_feeds_model() {
        for streaming in [false, true] {
            let injected = serde_json::json!({"blocked": true});
            let (result, tool_runs, events) =
                run_skip_tool_scenario(streaming, injected.clone()).await;
            assert_eq!(tool_runs, 0, "the tool must not run when a rail answers it");
            assert_eq!(result["output"], "final answer");
            // Exactly one tool event for the skipped call, and it is
            // AfterToolCall: a skip is not an exception.
            let tool_events: Vec<_> = events
                .lock()
                .unwrap()
                .iter()
                .copied()
                .filter(|e| {
                    matches!(
                        e,
                        AgentCallbackEvent::BeforeToolCall
                            | AgentCallbackEvent::AfterToolCall
                            | AgentCallbackEvent::OnToolException
                    )
                })
                .collect();
            assert_eq!(
                tool_events,
                vec![
                    AgentCallbackEvent::BeforeToolCall,
                    AgentCallbackEvent::AfterToolCall
                ],
                "streaming={streaming}"
            );
        }
    }

    #[tokio::test]
    async fn before_tool_empty_object_is_a_valid_skip() {
        for streaming in [false, true] {
            let (_, tool_runs, _) = run_skip_tool_scenario(streaming, serde_json::json!({})).await;
            assert_eq!(tool_runs, 0, "explicit {{}} means skip with empty result");
        }
    }

    #[tokio::test]
    async fn before_tool_skip_with_error_shape_fires_after_tool_only() {
        for streaming in [false, true] {
            // An error-shaped injected result must still count as a skip, not a
            // tool failure: the tool never ran (decision D2).
            let (_, tool_runs, events) =
                run_skip_tool_scenario(streaming, serde_json::json!({"error": "blocked"})).await;
            assert_eq!(tool_runs, 0);
            let recorded = events.lock().unwrap().clone();
            assert!(
                recorded.contains(&AgentCallbackEvent::AfterToolCall),
                "streaming={streaming}: a skip reports through AfterToolCall"
            );
            assert!(
                !recorded.contains(&AgentCallbackEvent::OnToolException),
                "streaming={streaming}: a skip must not report a tool exception"
            );
        }
    }

    #[tokio::test]
    async fn before_tool_no_result_runs_the_tool_normally() {
        for streaming in [false, true] {
            let mut agent = ReActAgent::new(AgentCard::new("a", "a", ""));
            let writes = Arc::new(Mutex::new(vec![]));
            agent.ability_manager.add_tool(Arc::new(RecordingTool {
                card: ToolCard::new("write", "write", ""),
                writes: writes.clone(),
            }));
            agent.set_llm(Some(Model::with_client(
                Box::new(OneToolRoundClient {
                    calls: Mutex::new(0),
                    seen: Arc::new(Mutex::new(vec![])),
                }),
                ModelClientConfig::new("OpenAI", "fixture", "http://localhost"),
                None,
            )));
            let mut session = create_agent_session(Some("no-skip"), Some("a"));
            let result = if streaming {
                agent.react_loop_stream(&mut session, "do it").await
            } else {
                agent.react_loop_invoke(&mut session, "do it").await
            }
            .unwrap();
            assert_eq!(result["output"], "final answer");
            assert_eq!(
                writes.lock().unwrap().len(),
                1,
                "streaming={streaming}: no rail result means the tool runs"
            );
        }
    }
}
