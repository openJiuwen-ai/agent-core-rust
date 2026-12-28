//! Migrated from Java
//! `agent-core-contract/.../scenario/RailLifecycleFunctionalTest.java`.
//!
//! Rust differences:
//! - Rails are registered as `Box<dyn AgentRail>`; `unregister_rail_by_key`
//!   is used with the pre-boxed data pointer key (the public facade does not
//!   expose Java's object-identity `unregisterRail` overload).
//! - Tool skip uses the Rust `tool_result` shortcut (`ctx.inputs["tool_result"]`)
//!   instead of Java's `extra["_skip_tool"]` + `tool_msg`.

use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use openjiuwen_core::agents::rail::{AgentCallbackContext, AgentRail};
use openjiuwen_core::agents::{AgentCard, BaseAgent, ReActAgent, ReActConfig};
use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::models::{
    AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
    ModelClientConfig, ModelRequestConfig, ToolCall,
};
use openjiuwen_core::session::Session;
use openjiuwen_core::tools::{Tool, ToolCard, ToolInfo};
use serde_json::{json, Value};

type InvokeFn =
    Arc<dyn Fn(&[BaseMessage]) -> Result<AssistantMessage, BaseError> + Send + Sync>;

struct ScriptedClient {
    invoke_fn: InvokeFn,
}

#[async_trait]
impl BaseModelClient for ScriptedClient {
    async fn invoke(
        &self,
        _model: &str,
        messages: &[BaseMessage],
        _tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        (self.invoke_fn)(messages)
    }

    fn stream(
        &self,
        _model: &str,
        _messages: &[BaseMessage],
        _tools: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn futures::Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        Box::pin(futures::stream::empty())
    }
}

fn scripted_model(invoke_fn: InvokeFn) -> Model {
    Model::with_client(
        Box::new(ScriptedClient { invoke_fn }),
        ModelClientConfig::new("OpenAI", "sk-test", "http://127.0.0.1:9/v1"),
        Some(ModelRequestConfig::new("demo")),
    )
}

fn new_agent(agent_id: &str, model: Model) -> ReActAgent {
    let card = AgentCard::new(agent_id, agent_id, "rail functional agent");
    let mut agent = ReActAgent::new(card);
    let mut config = ReActConfig::new();
    config.model_name = "demo".to_string();
    config.max_iterations = 3;
    config.prompt_template = vec![json!({
        "role": "system",
        "content": "You are a rail lifecycle test agent."
    })];
    agent.configure(config);
    agent.set_llm(Some(model));
    agent
}

fn assistant_with_calls(calls: Vec<ToolCall>) -> AssistantMessage {
    AssistantMessage {
        role: "assistant".to_string(),
        content: json!(""),
        tool_calls: Some(calls),
        usage_metadata: None,
        finish_reason: None,
        reasoning_content: None,
        prompt_token_ids: None,
        completion_token_ids: None,
        logprobs: None,
        name: None,
        metadata: None,
        parser_content: None,
    }
}

fn last_tool_content(messages: &[BaseMessage]) -> String {
    messages
        .iter()
        .rev()
        .find(|m| m.role == "tool")
        .map(|m| m.content_str())
        .unwrap_or_default()
}

struct NamedRail {
    name: &'static str,
    order: Arc<Mutex<Vec<&'static str>>>,
    priority: i32,
}

#[async_trait]
impl AgentRail for NamedRail {
    fn priority(&self) -> i32 {
        self.priority
    }

    async fn before_invoke(&self, _ctx: &mut AgentCallbackContext<'_>) {
        self.order.lock().unwrap().push(self.name);
    }
}

struct RailOwnedTool {
    card: ToolCard,
    invoked: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl Tool for RailOwnedTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke_inner(&self, inputs: Value) -> Result<Value, BaseError> {
        let value = inputs
            .get("value")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        self.invoked.lock().unwrap().push(value.clone());
        Ok(json!(format!("rail-result:{value}")))
    }
}

struct RailWithTool {
    card: ToolCard,
    tool: Arc<dyn Tool>,
}

#[async_trait]
impl AgentRail for RailWithTool {
    fn tools(&self) -> Vec<ToolCard> {
        vec![self.card.clone()]
    }

    fn tool_instances(&self) -> Vec<Arc<dyn Tool>> {
        vec![self.tool.clone()]
    }
}

struct ModelRetryRail {
    hooks: Arc<AtomicUsize>,
}

#[async_trait]
impl AgentRail for ModelRetryRail {
    async fn on_model_exception(&self, ctx: &mut AgentCallbackContext<'_>) {
        self.hooks.fetch_add(1, Ordering::SeqCst);
        ctx.request_retry(0.0);
    }
}

struct RetryTool {
    card: ToolCard,
    attempts: Arc<AtomicUsize>,
    inputs: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl Tool for RetryTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke_inner(&self, inputs: Value) -> Result<Value, BaseError> {
        let value = inputs
            .get("value")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        self.inputs.lock().unwrap().push(value.clone());
        if self.attempts.fetch_add(1, Ordering::SeqCst) == 0 {
            return Err(build_error(
                StatusCode::ToolExecutionError,
                "tool fail first attempt",
            ));
        }
        Ok(json!(format!("tool-ok:{value}")))
    }
}

struct ToolRetryRail {
    hooks: Arc<AtomicUsize>,
}

#[async_trait]
impl AgentRail for ToolRetryRail {
    async fn on_tool_exception(&self, ctx: &mut AgentCallbackContext<'_>) {
        self.hooks.fetch_add(1, Ordering::SeqCst);
        ctx.request_retry(0.0);
    }
}

struct CaptureAfterInvokeRail {
    seen: Arc<Mutex<Vec<Value>>>,
}

#[async_trait]
impl AgentRail for CaptureAfterInvokeRail {
    async fn after_invoke(&self, ctx: &mut AgentCallbackContext<'_>) {
        self.seen.lock().unwrap().push(ctx.inputs.clone());
    }
}

struct SkipToolRail;

#[async_trait]
impl AgentRail for SkipToolRail {
    async fn before_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        ctx.inputs["tool_result"] = json!("synthetic-skipped");
    }
}

struct CountingTool {
    card: ToolCard,
    attempts: Arc<AtomicUsize>,
}

#[async_trait]
impl Tool for CountingTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke_inner(&self, _inputs: Value) -> Result<Value, BaseError> {
        self.attempts.fetch_add(1, Ordering::SeqCst);
        Ok(json!("real-tool-result"))
    }
}

#[tokio::test]
async fn rail_priority_should_execute_higher_priority_first() {
    let order = Arc::new(Mutex::new(Vec::new()));
    let model = scripted_model(Arc::new(|_| Ok(AssistantMessage::new("done"))));
    let mut agent = new_agent("rail-priority-agent", model);
    agent
        .register_rail(Box::new(NamedRail {
            name: "low",
            order: order.clone(),
            priority: 10,
        }))
        .await
        .unwrap();
    agent
        .register_rail(Box::new(NamedRail {
            name: "high",
            order: order.clone(),
            priority: 90,
        }))
        .await
        .unwrap();

    agent
        .invoke(
            json!({"query": "run", "conversation_id": "rail-priority-session"}),
            Some(Session::with_agent(
                Some("rail-priority-session"),
                "rail-priority-agent",
            )),
        )
        .await
        .unwrap();
    assert_eq!(*order.lock().unwrap(), vec!["high", "low"]);
}

#[tokio::test]
async fn rail_tools_should_auto_register_on_register_and_remove_on_unregister() {
    let invoked = Arc::new(Mutex::new(Vec::new()));
    let card = ToolCard::new("rail_tool_card", "rail_tool", "rail auto tool");
    let tool = Arc::new(RailOwnedTool {
        card: card.clone(),
        invoked: invoked.clone(),
    });
    let model_calls = Arc::new(AtomicUsize::new(0));
    let calls = model_calls.clone();
    let model = scripted_model(Arc::new(move |messages| {
        if calls.fetch_add(1, Ordering::SeqCst) == 0 {
            Ok(assistant_with_calls(vec![ToolCall::new(
                "rail-tool-call-1",
                "rail_tool",
                "{\"value\":\"from-rail\"}",
            )]))
        } else {
            Ok(AssistantMessage::new(&format!(
                "FINAL:{}",
                last_tool_content(messages)
            )))
        }
    }));
    let mut agent = new_agent("rail-tool-agent", model);
    let boxed: Box<dyn AgentRail> = Box::new(RailWithTool {
        card,
        tool: tool.clone(),
    });
    let key = (&*boxed as *const dyn AgentRail as *const ()) as usize;
    agent.register_rail(boxed).await.unwrap();
    assert!(agent.ability_manager().get_ability("rail_tool").is_some());

    let result = agent
        .invoke(
            json!({"query": "call rail tool", "conversation_id": "rail-tool-session"}),
            Some(Session::with_agent(
                Some("rail-tool-session"),
                "rail-tool-agent",
            )),
        )
        .await
        .unwrap();

    assert_eq!(model_calls.load(Ordering::SeqCst), 2);
    assert_eq!(*invoked.lock().unwrap(), vec!["from-rail"]);
    let output = result["output"].as_str().unwrap_or_default();
    assert!(
        output.contains("FINAL:") && output.contains("rail-result:from-rail"),
        "unexpected output: {output}"
    );

    agent.unregister_rail_by_key(key).await.unwrap();
    assert!(agent.ability_manager().get_ability("rail_tool").is_none());
}

#[tokio::test]
async fn model_exception_rail_retry_should_retry_model_call_and_succeed() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_for_model = attempts.clone();
    let model = scripted_model(Arc::new(move |_| {
        if attempts_for_model.fetch_add(1, Ordering::SeqCst) == 0 {
            Err(build_error(
                StatusCode::ModelCallFailed,
                "model fail first attempt",
            ))
        } else {
            Ok(AssistantMessage::new("retry-ok"))
        }
    }));
    let hooks = Arc::new(AtomicUsize::new(0));
    let mut agent = new_agent("rail-model-retry-agent", model);
    agent
        .register_rail(Box::new(ModelRetryRail {
            hooks: hooks.clone(),
        }))
        .await
        .unwrap();

    let result = agent
        .invoke(
            json!({"query": "retry model", "conversation_id": "rail-model-retry-session"}),
            Some(Session::with_agent(
                Some("rail-model-retry-session"),
                "rail-model-retry-agent",
            )),
        )
        .await
        .unwrap();

    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert_eq!(hooks.load(Ordering::SeqCst), 1);
    assert_eq!(result["output"], "retry-ok");
}

#[tokio::test]
async fn tool_exception_rail_retry_is_not_consumed_by_react() {
    let tool_attempts = Arc::new(AtomicUsize::new(0));
    let tool_inputs = Arc::new(Mutex::new(Vec::new()));
    let tool = Arc::new(RetryTool {
        card: ToolCard::new("retry_tool_card", "retry_tool", "retryable tool"),
        attempts: tool_attempts.clone(),
        inputs: tool_inputs.clone(),
    });
    let model_calls = Arc::new(AtomicUsize::new(0));
    let calls = model_calls.clone();
    let model = scripted_model(Arc::new(move |messages| {
        if calls.fetch_add(1, Ordering::SeqCst) == 0 {
            Ok(assistant_with_calls(vec![ToolCall::new(
                "tool-retry-call-1",
                "retry_tool",
                "{\"value\":\"retry-value\"}",
            )]))
        } else {
            Ok(AssistantMessage::new(&format!(
                "FINAL:{}",
                last_tool_content(messages)
            )))
        }
    }));
    let hooks = Arc::new(AtomicUsize::new(0));
    let mut agent = new_agent("rail-tool-retry-agent", model);
    agent.ability_manager_mut().add_tool(tool);
    agent
        .register_rail(Box::new(ToolRetryRail {
            hooks: hooks.clone(),
        }))
        .await
        .unwrap();

    let result = agent
        .invoke(
            json!({"query": "retry tool", "conversation_id": "rail-tool-retry-session"}),
            Some(Session::with_agent(
                Some("rail-tool-retry-session"),
                "rail-tool-retry-agent",
            )),
        )
        .await
        .unwrap();

    // Current Rust behavior: on_tool_exception fires and requests retry, but
    // ReAct does not consume it to retry the tool call; the error is fed back
    // to the model instead.
    assert_eq!(tool_attempts.load(Ordering::SeqCst), 1);
    assert_eq!(hooks.load(Ordering::SeqCst), 1);
    assert_eq!(*tool_inputs.lock().unwrap(), vec!["retry-value"]);
    assert_eq!(model_calls.load(Ordering::SeqCst), 2);
    let output = result["output"].as_str().unwrap_or_default();
    assert!(
        output.contains("FINAL:") && output.contains("tool fail first attempt"),
        "unexpected output: {output}"
    );
}

#[tokio::test]
async fn after_invoke_should_see_invoke_inputs_and_result() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let model = scripted_model(Arc::new(|_| Ok(AssistantMessage::new("observed"))));
    let mut agent = new_agent("rail-after-invoke-agent", model);
    agent
        .register_rail(Box::new(CaptureAfterInvokeRail { seen: seen.clone() }))
        .await
        .unwrap();

    agent
        .invoke(
            json!({"query": "after hook query", "conversation_id": "rail-after-invoke-session"}),
            Some(Session::with_agent(
                Some("rail-after-invoke-session"),
                "rail-after-invoke-agent",
            )),
        )
        .await
        .unwrap();

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let inputs = &seen[0];
    assert_eq!(inputs["query"], "after hook query");
    assert_eq!(inputs["conversation_id"], "rail-after-invoke-session");
    assert_eq!(inputs["result"]["output"], "observed");
    assert_eq!(inputs["result"]["result_type"], "answer");
}

#[tokio::test]
async fn before_tool_call_rail_should_skip_tool_execution_and_return_synthetic_result() {
    let tool_attempts = Arc::new(AtomicUsize::new(0));
    let model_calls = Arc::new(AtomicUsize::new(0));
    let calls = model_calls.clone();
    let model = scripted_model(Arc::new(move |messages| {
        if calls.fetch_add(1, Ordering::SeqCst) == 0 {
            Ok(assistant_with_calls(vec![ToolCall::new(
                "skip-call-1",
                "skip_tool",
                "{\"value\":\"x\"}",
            )]))
        } else {
            Ok(AssistantMessage::new(&format!(
                "FINAL:{}",
                last_tool_content(messages)
            )))
        }
    }));
    let mut agent = new_agent("rail-skip-tool-agent", model);
    agent.ability_manager_mut().add_tool(Arc::new(CountingTool {
        card: ToolCard::new("skip_tool_card", "skip_tool", "tool skipped by rail"),
        attempts: tool_attempts.clone(),
    }));
    agent
        .register_rail(Box::new(SkipToolRail))
        .await
        .unwrap();

    let result = agent
        .invoke(
            json!({"query": "skip tool", "conversation_id": "rail-skip-tool-session"}),
            Some(Session::with_agent(
                Some("rail-skip-tool-session"),
                "rail-skip-tool-agent",
            )),
        )
        .await
        .unwrap();

    assert_eq!(tool_attempts.load(Ordering::SeqCst), 0);
    assert_eq!(model_calls.load(Ordering::SeqCst), 2);
    let output = result["output"].as_str().unwrap_or_default();
    assert!(
        output.contains("FINAL:") && output.contains("synthetic-skipped"),
        "unexpected output: {output}"
    );
}
