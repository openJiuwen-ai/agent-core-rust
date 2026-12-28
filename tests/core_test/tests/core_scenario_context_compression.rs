//! Migrated from Java
//! `agent-core-contract/.../scenario/ContextCompressionFunctionalTest.java`.
//!
//! Ported cases:
//! - MessageOffloader shrinks a large tool result before the next model call;
//! - ToolResultBudgetProcessor replaces an oversized tool result in context.
//!
//! Not ported: `offloadedToolMessageShouldReloadOriginalContentThroughReloaderTool`
//! — Rust `ModelContext` has no public `reloaderTool()`; offloaded messages are
//! read back via `get_offloaded_messages(handle)` instead.

use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use openjiuwen_core::agents::{AgentCard, BaseAgent, ReActAgent, ReActConfig};
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::context::{ContextEngine, ContextEngineConfig, ProcessorContext, ProcessorSpec};
use openjiuwen_core::models::{
    AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
    ModelClientConfig, ModelRequestConfig, ToolCall,
};
use openjiuwen_core::session::Session;
use openjiuwen_core::tools::{LocalFunction, ToolCard, ToolInfo};
use openjiuwen_agent_core_tests::{assistant_message, tool_message, user_message};
use serde_json::json;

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

#[tokio::test]
async fn message_offloader_should_shrink_tool_result_before_next_model_call() {
    let model_calls = Arc::new(AtomicUsize::new(0));
    let second_messages = Arc::new(Mutex::new(Vec::<BaseMessage>::new()));
    let calls = model_calls.clone();
    let recorded = second_messages.clone();
    let model = scripted_model(Arc::new(move |messages| {
        let call = calls.fetch_add(1, Ordering::SeqCst) + 1;
        if call == 1 {
            return Ok(assistant_with_calls(vec![ToolCall::new(
                "big-call-1",
                "big_tool",
                "{\"value\":\"x\"}",
            )]));
        }
        if call == 2 {
            *recorded.lock().unwrap() = messages.to_vec();
        }
        Ok(AssistantMessage::new("done"))
    }));

    let offloader_config = json!({
        "messages_threshold": 2,
        "messages_to_keep": null,
        "tokens_threshold": 100000,
        "large_message_threshold": 30,
        "trim_size": 10,
        "offload_message_type": ["tool"],
        "protected_tool_names": ["reload_original_context_messages"],
        "keep_last_round": false
    });
    let card = AgentCard::new(
        "p0-context-offload-agent",
        "p0-context-offload-agent",
        "context offload functional agent",
    );
    let mut agent = ReActAgent::new(card);
    let mut config = ReActConfig::new();
    config.model_name = "demo".to_string();
    config.max_iterations = 3;
    config.prompt_template = vec![json!({
        "role": "system",
        "content": "You are a context offload test agent."
    })];
    config.context_processors = vec![ProcessorSpec::new("MessageOffloader", offloader_config)];
    agent.configure(config);
    agent.set_llm(Some(model));

    let tool_card = ToolCard::new("big_tool_tool", "big_tool", "big result tool");
    let big_result = "y".repeat(200);
    agent.ability_manager_mut().add_tool(Arc::new(LocalFunction::new(
        tool_card,
        move |_inputs| Ok(json!(big_result)),
    )));

    let session_id = "p0-context-offload-session";
    let result = agent
        .invoke(
            json!({"query": "run big tool", "conversation_id": session_id}),
            Some(Session::with_agent(Some(session_id), "p0-context-offload-agent")),
        )
        .await
        .expect("invoke succeeds");

    assert_eq!(result["output"], "done");
    assert_eq!(model_calls.load(Ordering::SeqCst), 2);
    let messages = second_messages.lock().unwrap();
    let offloaded = messages
        .iter()
        .find(|m| m.role == "tool" && m.content_str().contains("[[OFFLOAD:"))
        .unwrap_or_else(|| panic!("second model call should see offloaded tool message: {messages:?}"));
    assert!(offloaded.content_str().contains("[[OFFLOAD:"));
    assert!(!offloaded.content_str().contains(&"yyyyyyyyyy".repeat(5)));
    assert!(offloaded.content_str().len() < 200);
}

#[tokio::test]
async fn tool_result_budget_processor_should_replace_oversized_tool_result_in_context() {
    let mut config = ContextEngineConfig::default();
    config.default_window_message_num = Some(100);
    let mut engine = ContextEngine::new(config);
    engine.set_processor_specs(vec![ProcessorSpec::new(
        "ToolResultBudgetProcessor",
        json!({
            "tokens_threshold": 100,
            "large_message_threshold": 50,
            "trim_size": 20,
            "tool_name_allowlist": null,
            "offload_message_type": ["tool"],
            "offload_file_prefix": "ToolResultBudgetProcessor",
            "messages_threshold": null,
            "messages_to_keep": null
        }),
    )]);
    let mut context = engine.create_context("p0-budget-ctx");

    let large_content = format!("LARGE_TOOL_RESULT_{}_END", "z".repeat(500));
    context
        .add_messages(vec![
            user_message("run grep"),
            assistant_message(""),
            tool_message(&large_content, "tc-1", "grep"),
            assistant_message("done"),
        ])
        .await;

    let messages = context.get_messages();
    let tool_msg = messages
        .iter()
        .find(|m| m.role == "tool")
        .unwrap_or_else(|| panic!("tool message missing: {messages:?}"));
    let content = tool_msg.content_str();
    assert!(content.starts_with("<persisted-output>"), "content={content}");
    assert!(content.contains("[[OFFLOAD:"), "content={content}");
    assert!(!content.contains(&"z".repeat(100)), "content should be trimmed");
    assert_eq!(ProcessorContext::size(&context), 4);
}
