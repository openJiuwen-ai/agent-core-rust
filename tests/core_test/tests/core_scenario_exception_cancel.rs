//! Migrated from Java
//! `agent-core-contract/.../scenario/ExceptionAndCancelFunctionalTest.java`.
//!
//! Ported cases:
//! - tool exception without retry becomes an error tool message and the loop
//!   continues to a final answer;
//! - model exception without retry propagates to the caller.
//!
//! Not ported: `closingStreamShouldInterruptBackgroundStreamThread`. Java's
//! `Iterator.close()` interrupts a background thread; the Rust `stream`
//! returns a `Stream<OutputSchema>` with no close/interrupt handle, so that
//! case has no public API equivalent (tracked in README).

use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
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
type StreamFn = Arc<
    dyn Fn(&[BaseMessage]) -> Vec<Result<AssistantMessageChunk, BaseError>> + Send + Sync,
>;

struct ScriptedClient {
    invoke_fn: InvokeFn,
    stream_fn: StreamFn,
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
        messages: &[BaseMessage],
        _tools: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn futures::Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        let chunks = (self.stream_fn)(messages);
        Box::pin(futures::stream::iter(chunks))
    }
}

fn scripted_model(invoke_fn: InvokeFn) -> Model {
    Model::with_client(
        Box::new(ScriptedClient {
            invoke_fn,
            stream_fn: Arc::new(|_| vec![]),
        }),
        ModelClientConfig::new("OpenAI", "sk-test", "http://127.0.0.1:9/v1"),
        Some(ModelRequestConfig::new("demo")),
    )
}

fn new_agent(agent_id: &str, model: Model) -> ReActAgent {
    let card = AgentCard::new(agent_id, agent_id, "exception functional agent");
    let mut agent = ReActAgent::new(card);
    let mut config = ReActConfig::new();
    config.model_name = "demo".to_string();
    config.max_iterations = 3;
    config.prompt_template = vec![json!({
        "role": "system",
        "content": "You are an exception test agent."
    })];
    agent.configure(config);
    agent.set_llm(Some(model));
    agent
}

struct FailingTool {
    card: ToolCard,
}

#[async_trait]
impl Tool for FailingTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke_inner(&self, _inputs: Value) -> Result<Value, BaseError> {
        Err(build_error(StatusCode::ToolExecutionError, "tool exploded"))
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

#[tokio::test]
async fn tool_exception_without_retry_should_become_error_tool_message_and_continue() {
    let model_calls = Arc::new(AtomicUsize::new(0));
    let calls = model_calls.clone();
    let model = scripted_model(Arc::new(move |messages| {
        let call = calls.fetch_add(1, Ordering::SeqCst) + 1;
        if call == 1 {
            return Ok(assistant_with_calls(vec![ToolCall::new(
                "fail-call-1",
                "failing_tool",
                "{\"value\":\"x\"}",
            )]));
        }
        let last = last_tool_content(messages).unwrap_or_default();
        Ok(AssistantMessage::new(&format!("FINAL:{last}")))
    }));

    let mut agent = new_agent("exception-tool-agent", model);
    agent.ability_manager_mut().add_tool(Arc::new(FailingTool {
        card: ToolCard::new("failing_tool_card", "failing_tool", "always fails"),
    }));

    let session_id = "exception-tool-session";
    let result = agent
        .invoke(
            json!({"query": "call failing tool", "conversation_id": session_id}),
            Some(Session::with_agent(Some(session_id), "exception-tool-agent")),
        )
        .await
        .expect("tool error should be fed back to the model");

    assert_eq!(model_calls.load(Ordering::SeqCst), 2);
    let output = result["output"].as_str().unwrap_or_default();
    assert!(output.contains("FINAL:"), "output={output}");
    assert!(output.contains("tool exploded"), "output={output}");
}

#[tokio::test]
async fn model_exception_without_retry_should_propagate_to_caller() {
    let model = scripted_model(Arc::new(|_messages| {
        Err(build_error(StatusCode::ModelCallFailed, "model exploded"))
    }));
    let mut agent = new_agent("exception-model-agent", model);

    let error = agent
        .invoke(
            json!({"query": "call failing model", "conversation_id": "exception-model-session"}),
            Some(Session::with_agent(
                Some("exception-model-session"),
                "exception-model-agent",
            )),
        )
        .await
        .expect_err("model error must propagate");

    assert!(
        error.message().contains("model exploded"),
        "unexpected error: {}",
        error.message()
    );
}
