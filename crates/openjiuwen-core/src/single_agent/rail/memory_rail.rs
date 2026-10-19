//! 将外部记忆接入 ReActAgent：注册工具与静态提示词，调用前初始化，模型调用前召回，调用后同步。

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use async_trait::async_trait;
use serde_json::{json, Map, Value};
use tokio::sync::Mutex;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::memory::external::{MemoryProvider, ProviderCallContext, SystemPromptBlock};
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

/// 一个 rail 绑定一组固定 user/scope/session，并与它注册的工具共享 provider。
pub struct MemoryRail {
    provider: Arc<dyn MemoryProvider>,
    user_id: String,
    scope_id: String,
    session_id: String,
    initialized: AtomicBool,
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
            initialized: AtomicBool::new(false),
            sync_state: Mutex::new(SyncState {
                consecutive_failures: 0,
                breaker_until: None,
            }),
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

    fn init(&mut self, _agent: &dyn AgentRef) {}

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

    async fn before_invoke(&self, _ctx: &AgentCallbackContext<'_>) {
        self.ensure_initialized().await;
    }

    async fn before_model_call(&self, ctx: &AgentCallbackContext<'_>) {
        if !self.initialized.load(Ordering::Acquire) {
            return;
        }
        let mut local = AgentCallbackContext::new();
        local.inputs = ctx.inputs.clone();
        self.prefetch_into_model_inputs(&mut local).await;
        crate::single_agent::rail_writeback::stash_inputs(local.inputs);
    }

    async fn after_invoke(&self, ctx: &AgentCallbackContext<'_>) {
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
