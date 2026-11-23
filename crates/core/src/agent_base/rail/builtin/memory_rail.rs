//! 将外部记忆接入 ReActAgent：注册工具与静态提示词，调用前初始化，模型调用前召回，调用后同步。

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex as StdMutex,
};

use async_trait::async_trait;
use serde_json::{json, Map, Value};
use tokio::sync::Mutex;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::memory::external::{
    MemoryProvider, MemoryRuntime, ProviderCallContext, SystemPromptBlock, TurnInput,
};
use crate::models::message::BaseMessage;
use crate::agent_base::prompt_builder::PromptSection;
use crate::agent_base::rail::{
    fire_rail_event, AgentCallbackContext, AgentCallbackEvent, AgentRail, AgentRef, InvokeInputs,
    ModelCallInputs, ToolCallInputs,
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

/// 一个 rail 绑定一组固定 user/scope/session，并与它注册的工具共享 provider。
pub struct MemoryRail {
    provider: Arc<dyn MemoryProvider>,
    user_id: String,
    scope_id: String,
    session_id: String,
    initialized: AtomicBool,
    sync_state: Mutex<SyncState>,
    /// 装配参数（数据目录、模型）。`init` 时经 `configure` 交给 provider 一次。
    runtime: MemoryRuntime,
    /// 本次 invoke 内攒下的内容：最近一圈助手回复 + 工具结果。
    /// `BeforeInvoke` 清空，`AfterInvoke` 交给 provider 后清空。
    turn: StdMutex<TurnInput>,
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
            initialized: AtomicBool::new(false),
            sync_state: Mutex::new(SyncState {
                consecutive_failures: 0,
                breaker_until: None,
            }),
            runtime: MemoryRuntime::default(),
            turn: StdMutex::new(TurnInput::default()),
        }
    }

    /// 带装配参数（数据目录、模型）构造。注册时 `init` 会把它交给
    /// [`MemoryProvider::configure`]。
    pub fn with_runtime(
        provider: Arc<dyn MemoryProvider>,
        user_id: impl Into<String>,
        scope_id: impl Into<String>,
        session_id: impl Into<String>,
        runtime: MemoryRuntime,
    ) -> Self {
        let mut rail = Self::with_identity(provider, user_id, scope_id, session_id);
        rail.runtime = runtime;
        rail
    }

    fn take_turn(&self) -> TurnInput {
        self.turn
            .lock()
            .map(|mut turn| std::mem::take(&mut *turn))
            .unwrap_or_default()
    }

    /// `AfterModelCall`：记下助手这一圈的回复，交给 provider。
    async fn record_model_reply(&self, ctx: &AgentCallbackContext<'_>) {
        let Ok(inputs) = serde_json::from_value::<ModelCallInputs>(ctx.inputs.clone()) else {
            return;
        };
        let Some(text) = inputs
            .response
            .as_ref()
            .map(extract_output)
            .filter(|text| !text.trim().is_empty())
        else {
            return;
        };
        if let Ok(mut turn) = self.turn.lock() {
            turn.assistant_text = Some(text.clone());
        }
        let reply = TurnInput { assistant_text: Some(text), tool_results: Vec::new() };
        if let Err(error) = self.provider.on_turn_end(&self.context(), &reply).await {
            log::warn!(
                "[MEMORY_RAIL_TURN_END_FAILED] provider={} error={}",
                self.provider.name(),
                error.message()
            );
        }
    }

    /// `AfterToolCall`：把工具结果攒进本轮。
    fn record_tool_result(&self, ctx: &AgentCallbackContext<'_>) {
        let Ok(inputs) = serde_json::from_value::<ToolCallInputs>(ctx.inputs.clone()) else {
            return;
        };
        let Some(result) = inputs.tool_result else {
            return;
        };
        if let Ok(mut turn) = self.turn.lock() {
            turn.tool_results.push(serde_json::json!({
                "tool_name": inputs.tool_name,
                "tool_args": inputs.tool_args,
                "tool_result": result,
            }));
        }
    }

    /// `AfterInvoke` 之前：把本次攒下的内容（含工具结果）整包交给 provider。
    async fn hand_over_turn(&self) {
        let turn = self.take_turn();
        if turn.is_empty() {
            return;
        }
        if let Err(error) = self.provider.on_turn_end(&self.context(), &turn).await {
            log::warn!(
                "[MEMORY_RAIL_TURN_END_FAILED] provider={} error={}",
                self.provider.name(),
                error.message()
            );
        }
    }

    pub fn provider(&self) -> &Arc<dyn MemoryProvider> {
        &self.provider
    }

    pub async fn on_session_end(&self, messages: &[Value]) -> Result<(), BaseError> {
        self.provider.on_session_end(messages).await
    }

    fn context(&self) -> ProviderCallContext {
        ProviderCallContext::new()
            .with_user_id(self.user_id.clone())
            .with_scope_id(self.scope_id.clone())
            .with_session_id(self.session_id.clone())
    }

    async fn ensure_initialized(&self) {
        if self.initialized.load(Ordering::Acquire) || !self.provider.is_available() {
            return;
        }
        if self.provider.initialize(&self.context()).await.is_ok() {
            self.initialized.store(true, Ordering::Release);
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
        let outcome = tokio::time::timeout(
            std::time::Duration::from_secs(PREFETCH_TIMEOUT_SECS),
            self.provider.sync_turn(&query, &assistant, &self.context()),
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
        // 装配：数据目录与模型只在这里交一次。失败只记日志——记忆是增强能力，
        // 不该让 agent 注册失败；provider 自己把 `is_available` 置为 false。
        if let Err(error) = self.provider.configure(&self.runtime) {
            log::warn!(
                "[MEMORY_RAIL_CONFIGURE_FAILED] provider={} error={}",
                self.provider.name(),
                error.message()
            );
        }
    }

    /// 覆写分发：在默认 hook 之外，接住 `AfterModelCall` / `AfterToolCall`，
    /// 并在 `AfterInvoke` 前先把本轮攒下的内容交出去。
    async fn fire_mut(
        &self,
        event: AgentCallbackEvent,
        ctx: &mut AgentCallbackContext<'_>,
    ) -> Result<(), BaseError> {
        match event {
            AgentCallbackEvent::BeforeInvoke => {
                // 新一次 invoke：上一次没交出去的内容不该串进来。
                let _ = self.take_turn();
            }
            AgentCallbackEvent::AfterModelCall => {
                if self.initialized.load(Ordering::Acquire) {
                    self.record_model_reply(ctx).await;
                }
            }
            AgentCallbackEvent::AfterToolCall => {
                if self.initialized.load(Ordering::Acquire) {
                    self.record_tool_result(ctx);
                }
            }
            AgentCallbackEvent::AfterInvoke => {
                if self.initialized.load(Ordering::Acquire) {
                    self.hand_over_turn().await;
                }
            }
            _ => {}
        }
        fire_rail_event(self, event, ctx).await;
        Ok(())
    }

    /// 等后台写入落盘（宿主 / 测试经 `AgentCallbackManager::drain` 调到这里）。
    async fn drain(&self) -> Result<(), BaseError> {
        let report = self.provider.flush().await?;
        if report.dropped > 0 {
            log::warn!(
                "[MEMORY_RAIL_FLUSH_DROPPED] provider={} dropped={} flushed={} elapsed_ms={}",
                self.provider.name(),
                report.dropped,
                report.flushed,
                report.elapsed_ms
            );
        }
        Ok(())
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
        match self.provider.system_prompt_block() {
            SystemPromptBlock::Text(block) if !block.trim().is_empty() => {
                vec![PromptSection::single("cn", "external_memory", block, 75)]
            }
            SystemPromptBlock::Localized(entries) => entries
                .into_iter()
                .map(|(language, block)| {
                    PromptSection::single(&language, "external_memory", block, 75)
                })
                .collect(),
            SystemPromptBlock::Text(_) => Vec::new(),
        }
    }

    async fn before_invoke(&self, _ctx: &mut AgentCallbackContext<'_>) {
        self.ensure_initialized().await;
    }

    async fn before_model_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        if !self.initialized.load(Ordering::Acquire) {
            return;
        }
        let mut local = AgentCallbackContext::new();
        local.inputs = ctx.inputs.clone();
        self.prefetch_into_model_inputs(&mut local).await;
        crate::agent_base::rail_writeback::stash_inputs(local.inputs);
    }

    async fn after_invoke(&self, ctx: &mut AgentCallbackContext<'_>) {
        if self.initialized.load(Ordering::Acquire) {
            self.sync_after_invoke(ctx).await;
        }
    }

    fn uninit(&mut self, _agent: &dyn AgentRef) {
        self.initialized.store(false, Ordering::Release);
        let provider = Arc::clone(&self.provider);
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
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
    use crate::agent_base::ability::AbilityManager;
    use crate::agent_base::agent_card::AgentCard;
    use crate::agent_base::base_agent::BaseAgent;
    use crate::agent_base::rail::{AgentCallbackContext, InvokeInputs, ModelCallInputs};
    use crate::react_agent::ReActAgent;

    #[tokio::test]
    async fn provider_tools_prefetch_and_sync_follow_external_lifecycle() {
        let provider = Arc::new(InMemoryMemoryProvider::new());
        let rail = MemoryRail::with_identity(provider.clone(), "user-1", "scope-1", "session-1");
        let mut ctx = AgentCallbackContext::new();

        rail.before_invoke(&mut ctx).await;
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
        rail.before_model_call(&mut ctx).await;
        crate::agent_base::rail_writeback::apply_pending_inputs(&mut ctx);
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
        rail.after_invoke(&mut ctx).await;

        assert!(provider
            .prefetch("Rust examples", &ProviderCallContext::new())
            .await
            .unwrap()
            .contains("Rust examples"));
    }

    /// 记录被调用的方法，用来断言 rail 在正确时刻调到 provider。
    #[derive(Default)]
    struct RecordingProvider {
        calls: StdMutex<Vec<String>>,
        turns: StdMutex<Vec<TurnInput>>,
        configured_root: StdMutex<Option<std::path::PathBuf>>,
    }

    impl RecordingProvider {
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
        fn push(&self, name: &str) {
            self.calls.lock().unwrap().push(name.to_string());
        }
    }

    #[async_trait]
    impl MemoryProvider for RecordingProvider {
        fn name(&self) -> &str {
            "recording"
        }
        fn is_available(&self) -> bool {
            true
        }
        async fn initialize(&self, _ctx: &ProviderCallContext) -> Result<(), BaseError> {
            self.push("initialize");
            Ok(())
        }
        fn get_tool_schemas(&self) -> Vec<Value> {
            Vec::new()
        }
        async fn handle_tool_call(
            &self,
            _tool_name: &str,
            _args: &Map<String, Value>,
        ) -> Result<String, BaseError> {
            Ok(String::new())
        }
        async fn prefetch(
            &self,
            _query: &str,
            _ctx: &ProviderCallContext,
        ) -> Result<String, BaseError> {
            self.push("prefetch");
            Ok(String::new())
        }
        async fn sync_turn(
            &self,
            _user_msg: &str,
            _assistant_msg: &str,
            _ctx: &ProviderCallContext,
        ) -> Result<(), BaseError> {
            self.push("sync_turn");
            Ok(())
        }
        fn configure(&self, runtime: &MemoryRuntime) -> Result<(), BaseError> {
            self.push("configure");
            *self.configured_root.lock().unwrap() = runtime.data_root.clone();
            Ok(())
        }
        async fn on_turn_end(
            &self,
            _ctx: &ProviderCallContext,
            turn: &TurnInput,
        ) -> Result<(), BaseError> {
            self.push("on_turn_end");
            self.turns.lock().unwrap().push(turn.clone());
            Ok(())
        }
        async fn flush(&self) -> Result<crate::memory::external::FlushReport, BaseError> {
            self.push("flush");
            Ok(Default::default())
        }
    }

    #[tokio::test]
    async fn rail_hands_runtime_turns_and_tool_results_to_the_provider() {
        let provider = Arc::new(RecordingProvider::default());
        let runtime = MemoryRuntime {
            data_root: Some("/tmp/mem-u1".into()),
            ..Default::default()
        };
        let mut rail =
            MemoryRail::with_runtime(provider.clone(), "u1", "s1", "sess-1", runtime);
        let agent = ReActAgent::new(AgentCard::new("a", "a", ""));

        // R1：init 交装配参数
        rail.init(&agent);
        assert_eq!(
            provider.configured_root.lock().unwrap().as_deref(),
            Some(std::path::Path::new("/tmp/mem-u1"))
        );

        let mut ctx = AgentCallbackContext::new();
        rail.fire_mut(AgentCallbackEvent::BeforeInvoke, &mut ctx).await.unwrap();

        // R2：模型回复
        ctx.inputs = serde_json::to_value(ModelCallInputs {
            messages: vec![json!({"role": "user", "content": "查天气"})],
            tools: None,
            model_context: None,
            response: Some(json!({"content": "我先查一下"})),
        })
        .unwrap();
        rail.fire_mut(AgentCallbackEvent::AfterModelCall, &mut ctx).await.unwrap();

        // R3：工具结果
        ctx.inputs = serde_json::to_value(ToolCallInputs {
            tool_name: "weather".into(),
            tool_args: json!({"city": "北京"}),
            tool_result: Some(json!({"temp": 20})),
            ..Default::default()
        })
        .unwrap();
        rail.fire_mut(AgentCallbackEvent::AfterToolCall, &mut ctx).await.unwrap();

        // R4：整轮结束：先交本轮内容，再 sync_turn
        ctx.inputs = serde_json::to_value(InvokeInputs {
            query: Some("查天气".into()),
            query_payload: None,
            conversation_id: Some("sess-1".into()),
            result: Some(json!({"output": "北京 20 度"})),
        })
        .unwrap();
        rail.fire_mut(AgentCallbackEvent::AfterInvoke, &mut ctx).await.unwrap();

        // R5：drain → flush
        rail.drain().await.unwrap();

        let calls = provider.calls();
        assert_eq!(
            calls,
            vec!["configure", "initialize", "on_turn_end", "on_turn_end", "sync_turn", "flush"],
            "{calls:?}"
        );
        let turns = provider.turns.lock().unwrap().clone();
        assert_eq!(turns[0].assistant_text.as_deref(), Some("我先查一下"));
        assert!(turns[0].tool_results.is_empty());
        // 第二次交出的是整包：最近回复 + 工具结果
        assert_eq!(turns[1].assistant_text.as_deref(), Some("我先查一下"));
        assert_eq!(turns[1].tool_results.len(), 1);
        assert_eq!(turns[1].tool_results[0]["tool_name"], "weather");
        assert_eq!(turns[1].tool_results[0]["tool_result"]["temp"], 20);
    }

    #[tokio::test]
    async fn turn_buffer_does_not_leak_into_the_next_invoke() {
        let provider = Arc::new(RecordingProvider::default());
        let rail = MemoryRail::with_identity(provider.clone(), "u1", "s1", "sess-1");
        let mut ctx = AgentCallbackContext::new();
        rail.fire_mut(AgentCallbackEvent::BeforeInvoke, &mut ctx).await.unwrap();
        ctx.inputs = serde_json::to_value(ToolCallInputs {
            tool_name: "t".into(),
            tool_result: Some(json!(1)),
            ..Default::default()
        })
        .unwrap();
        rail.fire_mut(AgentCallbackEvent::AfterToolCall, &mut ctx).await.unwrap();
        // 没走到 AfterInvoke 就开始了下一次 invoke（比如上一次出错）
        rail.fire_mut(AgentCallbackEvent::BeforeInvoke, &mut ctx).await.unwrap();
        assert!(rail.turn.lock().unwrap().is_empty());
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
