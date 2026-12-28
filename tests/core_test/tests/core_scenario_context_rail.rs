//! Migrated from Java
//! `agent-core-contract/.../scenario/ContextAndRailFunctionalTest.java`.
//!
//! Ported cases:
//! - AC-FS-10 beforeInvoke force-finish short-circuit;
//! - AC-FS-11 rail lifecycle hook order;
//! - AC-FS-12 beforeToolCall rail rewrites tool arguments;
//! - AC-FS-13 per-session context message isolation and cleanup.
//!
//! AC-FS-14 (`MessageSummaryOffloader` reject keep >= threshold) mirrors Java
//! defect A3: Rust's `MessageSummaryOffloaderConfig::validate` also allows
//! `messages_to_keep >= messages_threshold`, and the default registry factory
//! silently falls back to default config. Kept as an ignored regression test.

use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use openjiuwen_core::agents::rail::{AgentCallbackContext, AgentRail};
use openjiuwen_core::agents::{AgentCard, BaseAgent, ReActAgent, ReActConfig};
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::context::{
    create_processor, ContextEngine, ContextEngineConfig, ProcessorContext, ProcessorSpec,
};
use openjiuwen_core::models::{
    AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
    ModelClientConfig, ModelRequestConfig, ToolCall,
};
use openjiuwen_core::session::Session;
use openjiuwen_core::tools::{Tool, ToolCard, ToolInfo, ToolSessionChannel};
use openjiuwen_agent_core_tests::{assistant_message, user_message};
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

fn new_agent(agent_id: &str, max_iterations: u32, model: Model) -> ReActAgent {
    let card = AgentCard::new(agent_id, agent_id, "functional scenario agent");
    let mut agent = ReActAgent::new(card);
    let mut config = ReActConfig::new();
    config.model_name = "demo".to_string();
    config.max_iterations = max_iterations;
    config.prompt_template = vec![json!({
        "role": "system",
        "content": "You are a functional scenario test agent."
    })];
    agent.configure(config);
    agent.set_llm(Some(model));
    agent
}

struct EchoTool {
    card: ToolCard,
    executed_values: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl Tool for EchoTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke_inner(&self, inputs: Value) -> Result<Value, BaseError> {
        self.record_and_echo(&inputs, "null")
    }

    async fn invoke_with_channel(
        &self,
        channel: &dyn ToolSessionChannel,
        inputs: Value,
    ) -> Result<Value, BaseError> {
        self.record_and_echo(&inputs, channel.channel_session_id())
    }
}

impl EchoTool {
    fn record_and_echo(&self, inputs: &Value, session_id: &str) -> Result<Value, BaseError> {
        let value = inputs
            .get("value")
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .unwrap_or_default();
        self.executed_values.lock().unwrap().push(value.clone());
        Ok(json!(format!("tool:{value}:{session_id}")))
    }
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

fn last_tool_content(messages: &[BaseMessage]) -> Option<String> {
    messages
        .iter()
        .rev()
        .find(|m| m.role == "tool")
        .map(|m| m.content_str())
}

struct ForceFinishRail;

#[async_trait]
impl AgentRail for ForceFinishRail {
    async fn before_invoke(&self, ctx: &mut AgentCallbackContext<'_>) {
        ctx.request_force_finish(json!({
            "output": "FORCE_FINISHED",
            "result_type": "answer"
        }));
    }
}

struct RecordingRail {
    events: Arc<Mutex<Vec<&'static str>>>,
}

#[async_trait]
impl AgentRail for RecordingRail {
    async fn before_invoke(&self, _ctx: &mut AgentCallbackContext<'_>) {
        self.events.lock().unwrap().push("beforeInvoke");
    }
    async fn before_model_call(&self, _ctx: &mut AgentCallbackContext<'_>) {
        self.events.lock().unwrap().push("beforeModelCall");
    }
    async fn after_model_call(&self, _ctx: &mut AgentCallbackContext<'_>) {
        self.events.lock().unwrap().push("afterModelCall");
    }
    async fn after_invoke(&self, _ctx: &mut AgentCallbackContext<'_>) {
        self.events.lock().unwrap().push("afterInvoke");
    }
}

struct RewriteToolArgsRail;

#[async_trait]
impl AgentRail for RewriteToolArgsRail {
    async fn before_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        if ctx.inputs.get("tool_name").and_then(Value::as_str) == Some("lookup_status") {
            ctx.inputs["tool_args"] = json!({"value": "rewritten"});
        }
    }
}

#[tokio::test]
async fn force_finish_should_bypass_model_and_tool_execution() {
    let model_calls = Arc::new(AtomicUsize::new(0));
    let calls = model_calls.clone();
    let model = scripted_model(Arc::new(move |_messages| {
        calls.fetch_add(1, Ordering::SeqCst);
        Ok(AssistantMessage::new("should-not-run"))
    }));
    let mut agent = new_agent("fs10-force-finish-agent", 2, model);
    agent
        .register_rail(Box::new(ForceFinishRail))
        .await
        .unwrap();

    let session_id = "fs10-force-finish-session";
    let result = agent
        .invoke(
            json!({"query": "ignored", "conversation_id": session_id}),
            Some(Session::with_agent(Some(session_id), "fs10-force-finish-agent")),
        )
        .await
        .expect("force-finish returns the rail payload as the result");

    assert_eq!(model_calls.load(Ordering::SeqCst), 0);
    assert_eq!(result["output"], "FORCE_FINISHED");
    assert_eq!(result["result_type"], "answer");
}

#[tokio::test]
async fn rail_lifecycle_hooks_should_run_in_expected_order() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let model = scripted_model(Arc::new(|_messages| Ok(AssistantMessage::new("done"))));
    let mut agent = new_agent("fs11-rail-order-agent", 2, model);
    agent
        .register_rail(Box::new(RecordingRail {
            events: events.clone(),
        }))
        .await
        .unwrap();

    let session_id = "fs11-rail-order-session";
    let result = agent
        .invoke(
            json!({"query": "hello", "conversation_id": session_id}),
            Some(Session::with_agent(Some(session_id), "fs11-rail-order-agent")),
        )
        .await
        .expect("invoke succeeds");

    assert_eq!(result["output"], "done");
    assert_eq!(
        *events.lock().unwrap(),
        vec![
            "beforeInvoke",
            "beforeModelCall",
            "afterModelCall",
            "afterInvoke"
        ]
    );
}

#[tokio::test]
async fn rail_before_tool_call_should_rewrite_tool_arguments() {
    let model_calls = Arc::new(AtomicUsize::new(0));
    let calls = model_calls.clone();
    let model = scripted_model(Arc::new(move |messages| {
        calls.fetch_add(1, Ordering::SeqCst);
        match last_tool_content(messages) {
            None => Ok(assistant_with_calls(vec![ToolCall::new(
                "fs12-call-1",
                "lookup_status",
                "{\"value\":\"original\"}",
            )])),
            Some(last) => Ok(AssistantMessage::new(&format!("FINAL:{last}"))),
        }
    }));
    let executed = Arc::new(Mutex::new(Vec::new()));
    let mut agent = new_agent("fs12-rail-tool-agent", 3, model);
    agent.ability_manager_mut().add_tool(Arc::new(EchoTool {
        card: ToolCard::new("lookup_status_tool", "lookup_status", "echo tool"),
        executed_values: executed.clone(),
    }));
    agent
        .register_rail(Box::new(RewriteToolArgsRail))
        .await
        .unwrap();

    let session_id = "fs12-rail-tool-session";
    let result = agent
        .invoke(
            json!({"query": "call tool", "conversation_id": session_id}),
            Some(Session::with_agent(Some(session_id), "fs12-rail-tool-agent")),
        )
        .await
        .expect("invoke succeeds");

    assert_eq!(model_calls.load(Ordering::SeqCst), 2);
    assert_eq!(*executed.lock().unwrap(), vec!["rewritten"]);
    let output = result["output"].as_str().unwrap_or_default();
    assert!(
        output.contains("FINAL:")
            && output.contains(&format!("tool:rewritten:{session_id}")),
        "unexpected output: {output}"
    );
}

#[tokio::test]
async fn context_messages_should_be_isolated_per_session_and_support_cleanup() {
    let mut config = ContextEngineConfig::default();
    config.max_context_message_num = 50;
    let mut engine = ContextEngine::new(config);

    let mut context_one = engine.create_context("fs13-session-one");
    let context_two = engine.create_context("fs13-session-two");
    context_one
        .add_messages(vec![user_message("hello"), assistant_message("hi")])
        .await;
    engine.update_context("fs13-session-one", context_one.clone());

    assert_eq!(ProcessorContext::size(&context_one), 2);
    assert_eq!(ProcessorContext::size(&context_two), 0);
    assert!(context_two.get_messages().is_empty());
    assert_eq!(
        engine
            .get_context("fs13-session-one")
            .map(|c| c.get_messages().len()),
        Some(2)
    );
    assert_eq!(
        engine
            .get_context("fs13-session-two")
            .map(|c| c.get_messages().len()),
        Some(0)
    );

    context_one.clear_messages();
    assert_eq!(ProcessorContext::size(&context_one), 0);
    assert!(context_one.get_messages().is_empty());

    engine.clear_context("fs13-session-one");
    assert!(engine.get_context("fs13-session-one").is_none());
    assert!(engine.get_context("fs13-session-two").is_some());
}

#[test]
fn summary_offloader_should_reject_keep_greater_or_equal_threshold() {
    let _engine = ContextEngine::new(ContextEngineConfig::default());
    let equal_spec = ProcessorSpec::new(
        "MessageSummaryOffloader",
        json!({"messages_to_keep": 20, "messages_threshold": 20}),
    );
    assert!(
        create_processor(&equal_spec).is_err(),
        "messagesToKeep == messagesThreshold should be rejected"
    );

    let greater_spec = ProcessorSpec::new(
        "MessageSummaryOffloader",
        json!({"messages_to_keep": 30, "messages_threshold": 20}),
    );
    assert!(
        create_processor(&greater_spec).is_err(),
        "messagesToKeep > messagesThreshold should be rejected"
    );
}
