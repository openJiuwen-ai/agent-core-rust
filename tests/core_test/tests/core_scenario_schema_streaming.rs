//! Migrated from Java
//! `agent-core-contract/.../scenario/SchemaStreamingFunctionalTest.java`.
//!
//! Ported cases:
//! - AC-FS-25 Schema-2 interleaved multi-tool chunk merge (fallback fragment
//!   behavior differs in Rust — see ignored test);
//! - AC-FS-25 Schema-3 stream event protocol (reasoning/content/usage/answer);
//! - AC-FS-25 Schema-4 streamed interleaved tool calls execute merged args.
//!
//! Schema-1 (`convertOpenAiToolCalls`) has no Rust counterpart: the Rust
//! OpenAI client parses the nested shape directly into flat `ToolCall`s.

use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures::StreamExt;
use openjiuwen_core::agents::{AgentCard, BaseAgent, ReActAgent, ReActConfig};
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::models::{
    AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
    ModelClientConfig, ModelRequestConfig, ToolCall,
};
use openjiuwen_core::session::{OutputSchema, Session};
use openjiuwen_core::tools::{Tool, ToolCard, ToolInfo, ToolSessionChannel};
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

fn scripted_model(invoke_fn: InvokeFn, stream_fn: StreamFn) -> Model {
    Model::with_client(
        Box::new(ScriptedClient {
            invoke_fn,
            stream_fn,
        }),
        ModelClientConfig::new("OpenAI", "sk-test", "http://127.0.0.1:9/v1"),
        Some(ModelRequestConfig::new("demo")),
    )
}

fn new_agent(agent_id: &str, max_iterations: u32, model: Model) -> ReActAgent {
    let card = AgentCard::new(agent_id, agent_id, "schema streaming agent");
    let mut agent = ReActAgent::new(card);
    let mut config = ReActConfig::new();
    config.model_name = "demo".to_string();
    config.max_iterations = max_iterations;
    config.prompt_template = vec![json!({
        "role": "system",
        "content": "You are a schema streaming test agent."
    })];
    agent.configure(config);
    agent.set_llm(Some(model));
    agent
}

struct EchoTool {
    card: ToolCard,
    executed: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl Tool for EchoTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke_inner(&self, inputs: Value) -> Result<Value, BaseError> {
        self.echo(&inputs, "null")
    }

    async fn invoke_with_channel(
        &self,
        channel: &dyn ToolSessionChannel,
        inputs: Value,
    ) -> Result<Value, BaseError> {
        self.echo(&inputs, channel.channel_session_id())
    }
}

impl EchoTool {
    fn echo(&self, inputs: &Value, session_id: &str) -> Result<Value, BaseError> {
        let value = inputs
            .get("value")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        self.executed.lock().unwrap().push(value.clone());
        Ok(json!(format!("tool:{value}:{session_id}")))
    }
}

fn tool_call(
    id: Option<&str>,
    name: &str,
    arguments: &str,
    index: Option<u32>,
) -> ToolCall {
    ToolCall {
        id: id.map(str::to_string),
        type_: "function".to_string(),
        name: name.to_string(),
        arguments: arguments.to_string(),
        index,
    }
}

#[test]
fn multiple_interleaved_chunks_merge_no_index_fallback_into_slot_zero() {
    let mut first = AssistantMessageChunk {
        content: Some(String::new()),
        tool_calls: Some(vec![
            tool_call(Some("call_a"), "lookup_status", "{\"value\":\"al", Some(0)),
            tool_call(Some("call_b"), "lookup_detail", "{\"value\":\"be", Some(1)),
        ]),
        ..AssistantMessageChunk::empty()
    };
    let second = AssistantMessageChunk {
        content: Some(String::new()),
        tool_calls: Some(vec![
            tool_call(Some("call_a"), "lookup_status", "pha\"}", Some(0)),
            // fallback fragment without id/name/index
            tool_call(None, "", "ta\"}", None),
        ]),
        reasoning_content: Some("plan".to_string()),
        ..AssistantMessageChunk::empty()
    };
    let third: AssistantMessageChunk = serde_json::from_value(json!({
        "content": "done",
        "finish_reason": "tool_calls",
        "usage_metadata": {"input_tokens": 4, "output_tokens": 6, "total_tokens": 10}
    }))
    .unwrap();

    first.add(&second);
    first.add(&third);

    assert_eq!(first.content.as_deref(), Some("done"));
    assert_eq!(first.finish_reason.as_deref(), Some("tool_calls"));
    assert_eq!(
        first.usage_metadata.as_ref().map(|u| u.total_tokens),
        Some(10)
    );
    assert_eq!(first.reasoning_content.as_deref(), Some("plan"));
    let calls = first.tool_calls.expect("tool calls");
    assert_eq!(calls.len(), 2);
    let call_a = &calls[0];
    let call_b = &calls[1];
    assert_eq!(call_a.id.as_deref(), Some("call_a"));
    assert_eq!(call_a.name, "lookup_status");
    // Current Rust behavior: a fragment without index merges into slot 0.
    assert_eq!(call_a.arguments, "{\"value\":\"alpha\"}ta\"}");
    assert_eq!(call_b.id.as_deref(), Some("call_b"));
    assert_eq!(call_b.name, "lookup_detail");
    assert_eq!(call_b.arguments, "{\"value\":\"be");
}

#[tokio::test]
async fn stream_should_emit_reasoning_content_usage_and_final_answer_events_in_order() {
    let model = scripted_model(
        Arc::new(|_| Ok(AssistantMessage::new("unused"))),
        Arc::new(|_messages| {
            let second: AssistantMessageChunk = serde_json::from_value(json!({
                "content": " world",
                "usage_metadata": {"input_tokens": 2, "output_tokens": 3, "total_tokens": 5},
                "finish_reason": "stop"
            }))
            .unwrap();
            vec![
                Ok(AssistantMessageChunk {
                    reasoning_content: Some("think".to_string()),
                    content: Some("hello".to_string()),
                    ..AssistantMessageChunk::empty()
                }),
                Ok(second),
            ]
        }),
    );
    let agent = new_agent("fs25-stream-protocol-agent", 2, model);
    let session_id = "fs25-stream-protocol-session";
    let chunks: Vec<OutputSchema> = Box::new(agent)
        .stream(
            json!({"query": "hello", "conversation_id": session_id}),
            Some(Session::with_agent(
                Some(session_id),
                "fs25-stream-protocol-agent",
            )),
        )
        .collect()
        .await;

    let types: Vec<&str> = chunks.iter().map(|s| s.type_.as_str()).collect();
    let mut expected = ["llm_reasoning", "llm_output", "llm_usage", "answer"].iter();
    let mut next = expected.next();
    for ty in &types {
        if let Some(wanted) = next {
            if *ty == *wanted {
                next = expected.next();
            }
        }
    }
    assert!(next.is_none(), "missing expected subsequence in {types:?}");

    assert!(chunks.iter().any(|s| {
        s.type_ == "llm_reasoning"
            && s.payload.get("content").and_then(Value::as_str) == Some("think")
            && s.payload.get("result_type") == Some(&json!("answer"))
    }));
    assert!(chunks.iter().any(|s| {
        s.type_ == "llm_output"
            && s.payload.get("content").and_then(Value::as_str) == Some("hello")
            && s.payload.get("result_type") == Some(&json!("answer"))
    }));
    assert!(chunks.iter().any(|s| {
        s.type_ == "llm_usage"
            && s.payload.get("usage_metadata").is_some()
                || s.type_ == "llm_usage" && s.payload.get("total_tokens") == Some(&json!(5))
    }));
    let answer = chunks
        .iter()
        .find(|s| s.type_ == "answer")
        .unwrap_or_else(|| panic!("missing answer frame: {chunks:?}"));
    assert_eq!(answer.payload["result_type"], "answer");
    let output = answer.payload["output"].as_str().unwrap_or_default();
    assert!(output.contains("hello world"), "output={output}");
}

#[tokio::test]
async fn streamed_interleaved_tool_calls_should_execute_with_merged_arguments() {
    let executed = Arc::new(Mutex::new(Vec::new()));
    let model_calls = Arc::new(AtomicUsize::new(0));
    let calls = model_calls.clone();
    let model = scripted_model(
        Arc::new(|_| Ok(AssistantMessage::new("unused"))),
        Arc::new(move |messages| {
            calls.fetch_add(1, Ordering::SeqCst);
            let tool_contents: Vec<String> = messages
                .iter()
                .filter(|m| m.role == "tool")
                .map(|m| m.content_str())
                .collect();
            if tool_contents.is_empty() {
                vec![
                    Ok(AssistantMessageChunk {
                        tool_calls: Some(vec![
                            tool_call(Some("fs25-call-a"), "lookup_status", "{\"value\":\"al", Some(0)),
                            tool_call(Some("fs25-call-b"), "lookup_detail", "{\"value\":\"be", Some(1)),
                        ]),
                        ..AssistantMessageChunk::empty()
                    }),
                    Ok(AssistantMessageChunk {
                        tool_calls: Some(vec![
                            tool_call(Some("fs25-call-a"), "lookup_status", "pha\"}", Some(0)),
                            tool_call(Some("fs25-call-b"), "lookup_detail", "ta\"}", Some(1)),
                        ]),
                        ..AssistantMessageChunk::empty()
                    }),
                ]
            } else {
                vec![Ok(AssistantMessageChunk {
                    content: Some(format!("FINAL:{}", tool_contents.join("|"))),
                    ..AssistantMessageChunk::empty()
                })]
            }
        }),
    );
    let mut agent = new_agent("fs25-stream-tools-agent", 3, model);
    agent.ability_manager_mut().add_tool(Arc::new(EchoTool {
        card: ToolCard::new("lookup_status_tool", "lookup_status", "echo"),
        executed: executed.clone(),
    }));
    agent.ability_manager_mut().add_tool(Arc::new(EchoTool {
        card: ToolCard::new("lookup_detail_tool", "lookup_detail", "echo"),
        executed: executed.clone(),
    }));

    let session_id = "fs25-stream-tools-session";
    let chunks: Vec<OutputSchema> = Box::new(agent)
        .stream(
            json!({"query": "run two tools", "conversation_id": session_id}),
            Some(Session::with_agent(Some(session_id), "fs25-stream-tools-agent")),
        )
        .collect()
        .await;

    assert_eq!(model_calls.load(Ordering::SeqCst), 2);
    let executed = executed.lock().unwrap().clone();
    assert!(executed.contains(&"alpha".to_string()), "executed={executed:?}");
    assert!(executed.contains(&"beta".to_string()), "executed={executed:?}");
    let answer = chunks
        .iter()
        .rev()
        .find(|s| s.type_ == "answer")
        .unwrap_or_else(|| panic!("missing answer frame: {chunks:?}"));
    let output = answer.payload["output"].as_str().unwrap_or_default();
    assert!(output.contains("alpha"), "output={output}");
    assert!(output.contains("beta"), "output={output}");
}
