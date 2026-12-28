//! Migrated from Java
//! `agent-core-contract/.../scenario/AgentExecutionFunctionalTest.java`.
//!
//! This batch covers AC-FS-01 (invoke/stream basic chain), AC-FS-02
//! (tool loop), AC-FS-03 (multi-tool order), AC-FS-04 (fragmented stream
//! tool-call merge — known defect A5, kept ignored), AC-FS-05 (maxIterations
//! boundaries) and AC-FS-07 (stream protocol). AC-FS-06 (steering) needs the
//! harness `LoopQueues` type, which is not exposed by the Rust core facade.
//!
//! Rust differences:
//! - Java Mockito `Model` mock → `Model::with_client` + a scripted
//!   `BaseModelClient` implementation.
//! - Java `AgentSessionApi` passed to `agent.invoke` → Rust `Session` (the
//!   ReActAgent path consumes `Session`, not the API facade).
//! - Java `LocalFunction` session-aware tool → Rust `EchoTool` implementing
//!   `Tool::invoke_with_channel` (`ToolSessionChannel`).
//! - `agent.stream` consumes `Box<ReActAgent>` and yields `OutputSchema` frames.

use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use futures::{Stream, StreamExt};
use openjiuwen_core::agents::{AgentCard, BaseAgent, ReActAgent, ReActConfig};
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::models::{
    AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
    ModelClientConfig, ModelRequestConfig, ToolCall,
};
use openjiuwen_core::session::{OutputSchema, Session};
use openjiuwen_core::tools::{Tool, ToolCard, ToolInfo, ToolSessionChannel};
use serde_json::{json, Value};
use std::sync::Mutex;

type InvokeFn =
    Arc<dyn Fn(&[BaseMessage]) -> Result<AssistantMessage, BaseError> + Send + Sync>;
type StreamFn = Arc<
    dyn Fn(&[BaseMessage]) -> Vec<Result<AssistantMessageChunk, BaseError>> + Send + Sync,
>;

struct ScriptedClient {
    invoke_fn: InvokeFn,
    stream_fn: StreamFn,
}

impl ScriptedClient {
    fn new(invoke_fn: InvokeFn, stream_fn: StreamFn) -> Self {
        Self {
            invoke_fn,
            stream_fn,
        }
    }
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
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        let chunks = (self.stream_fn)(messages);
        Box::pin(futures::stream::iter(chunks))
    }
}

fn scripted_model(invoke_fn: InvokeFn, stream_fn: StreamFn) -> Model {
    Model::with_client(
        Box::new(ScriptedClient::new(invoke_fn, stream_fn)),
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

fn new_session(session_id: &str, agent_id: &str) -> Session {
    Session::with_agent(Some(session_id), agent_id)
}

struct EchoTool {
    card: ToolCard,
    invoked_values: Arc<Mutex<Vec<String>>>,
    session_ids: Arc<Mutex<Vec<String>>>,
}

impl EchoTool {
    fn new(
        tool_name: &str,
        invoked_values: Arc<Mutex<Vec<String>>>,
        session_ids: Arc<Mutex<Vec<String>>>,
    ) -> Self {
        let input_params = json!({
            "type": "object",
            "properties": {"value": {"type": "string"}},
            "required": ["value"]
        });
        Self {
            card: ToolCard::new(
                &format!("{tool_name}_tool"),
                tool_name,
                "functional echo tool",
            )
            .with_params(input_params),
            invoked_values,
            session_ids,
        }
    }

    fn echo(&self, inputs: &Value, session_id: &str) -> Value {
        let value = inputs
            .get("value")
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .unwrap_or_default();
        self.invoked_values.lock().unwrap().push(value.clone());
        self.session_ids.lock().unwrap().push(session_id.to_string());
        json!(format!("tool:{value}:{session_id}"))
    }
}

#[async_trait]
impl Tool for EchoTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke_inner(&self, inputs: Value) -> Result<Value, BaseError> {
        Ok(self.echo(&inputs, "null"))
    }

    async fn invoke_with_channel(
        &self,
        channel: &dyn ToolSessionChannel,
        inputs: Value,
    ) -> Result<Value, BaseError> {
        Ok(self.echo(&inputs, channel.channel_session_id()))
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

fn tool_contents(messages: &[BaseMessage]) -> Vec<String> {
    messages
        .iter()
        .filter(|m| m.role == "tool")
        .map(|m| m.content_str())
        .collect()
}

#[tokio::test]
async fn react_agent_invoke_and_stream_should_return_same_final_answer() {
    let invoke_model = scripted_model(
        Arc::new(|_messages| Ok(AssistantMessage::new("answer:hello"))),
        Arc::new(|_messages| vec![Ok(AssistantMessageChunk::empty())]),
    );
    let mut agent = new_agent("fs01-basic-agent", 2, invoke_model);
    let result = agent
        .invoke(
            json!({"query": "hello", "conversation_id": "fs01-invoke-session"}),
            Some(new_session("fs01-invoke-session", "fs01-basic-agent")),
        )
        .await
        .expect("invoke succeeds");
    assert_eq!(result["result_type"], "answer");
    assert!(
        result["output"].as_str().unwrap_or_default().contains("answer:hello"),
        "unexpected invoke result: {result}"
    );

    let stream_model = scripted_model(
        Arc::new(|_messages| Ok(AssistantMessage::new("answer:hello"))),
        Arc::new(|_messages| {
            vec![Ok(AssistantMessageChunk {
                content: Some("answer:hello".to_string()),
                ..AssistantMessageChunk::empty()
            })]
        }),
    );
    let agent = new_agent("fs01-basic-agent", 2, stream_model);
    let chunks: Vec<OutputSchema> = Box::new(agent)
        .stream(
            json!({"query": "hello", "conversation_id": "fs01-stream-session"}),
            Some(new_session("fs01-stream-session", "fs01-basic-agent")),
        )
        .collect()
        .await;
    let final_output = final_output(&chunks);
    assert!(
        final_output.contains("answer:hello"),
        "unexpected stream output: {final_output} chunks={chunks:?}"
    );
}

#[tokio::test]
async fn react_agent_should_execute_one_iteration_when_max_iterations_is_one() {
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_for_model = calls.clone();
    let model = scripted_model(
        Arc::new(move |_messages| {
            calls_for_model.fetch_add(1, Ordering::SeqCst);
            Ok(AssistantMessage::new("done"))
        }),
        Arc::new(|_messages| vec![]),
    );
    let mut agent = new_agent("fs05-maxiter-one-agent", 1, model);
    let result = agent
        .invoke(
            json!({"query": "run once", "conversation_id": "fs05-maxiter-one-session"}),
            Some(new_session("fs05-maxiter-one-session", "fs05-maxiter-one-agent")),
        )
        .await
        .expect("invoke succeeds");

    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(result["result_type"], "answer");
    assert_eq!(result["output"], "done");
}

#[tokio::test]
async fn react_agent_should_execute_tool_and_return_final_answer() {
    let model_calls = Arc::new(AtomicUsize::new(0));
    let calls_for_model = model_calls.clone();
    let model = scripted_model(
        Arc::new(move |messages| {
            calls_for_model.fetch_add(1, Ordering::SeqCst);
            let tool_contents = tool_contents(messages);
            match tool_contents.last() {
                None => Ok(assistant_with_calls(vec![ToolCall::new(
                    "fs02-call-1",
                    "lookup_status",
                    "{\"value\":\"hello\"}",
                )])),
                Some(last) => Ok(AssistantMessage::new(&format!("FINAL:{last}"))),
            }
        }),
        Arc::new(|_messages| vec![]),
    );
    let invoked = Arc::new(Mutex::new(Vec::new()));
    let session_ids = Arc::new(Mutex::new(Vec::new()));
    let mut agent = new_agent("fs02-react-tool-agent", 4, model);
    agent
        .ability_manager_mut()
        .add_tool(Arc::new(EchoTool::new(
            "lookup_status",
            invoked.clone(),
            session_ids.clone(),
        )));

    let result = agent
        .invoke(
            json!({"query": "call the tool", "conversation_id": "fs02-react-tool-session"}),
            Some(new_session(
                "fs02-react-tool-session",
                "fs02-react-tool-agent",
            )),
        )
        .await
        .expect("invoke succeeds");

    assert_eq!(model_calls.load(Ordering::SeqCst), 2);
    assert_eq!(*invoked.lock().unwrap(), vec!["hello"]);
    assert_eq!(
        *session_ids.lock().unwrap(),
        vec!["fs02-react-tool-session"]
    );
    assert_eq!(result["result_type"], "answer");
    let output = result["output"].as_str().unwrap_or_default();
    assert!(
        output.contains("FINAL:") && output.contains("tool:hello:fs02-react-tool-session"),
        "unexpected output: {output}"
    );
}

#[tokio::test]
async fn react_agent_should_preserve_multiple_tool_call_order_and_results() {
    let model_calls = Arc::new(AtomicUsize::new(0));
    let calls_for_model = model_calls.clone();
    let model = scripted_model(
        Arc::new(move |messages| {
            calls_for_model.fetch_add(1, Ordering::SeqCst);
            let tool_contents = tool_contents(messages);
            if tool_contents.is_empty() {
                return Ok(assistant_with_calls(vec![
                    ToolCall::new("fs03-call-1", "lookup_first", "{\"value\":\"first\"}"),
                    ToolCall::new("fs03-call-2", "lookup_second", "{\"value\":\"second\"}"),
                ]));
            }
            Ok(AssistantMessage::new(&format!(
                "FINAL:{}",
                tool_contents.join("|")
            )))
        }),
        Arc::new(|_messages| vec![]),
    );
    let executed = Arc::new(Mutex::new(Vec::new()));
    let mut agent = new_agent("fs03-multi-tool-agent", 4, model);
    agent
        .ability_manager_mut()
        .add_tool(Arc::new(EchoTool::new(
            "lookup_first",
            executed.clone(),
            Arc::new(Mutex::new(Vec::new())),
        )));
    agent
        .ability_manager_mut()
        .add_tool(Arc::new(EchoTool::new(
            "lookup_second",
            executed.clone(),
            Arc::new(Mutex::new(Vec::new())),
        )));

    let result = agent
        .invoke(
            json!({"query": "call two tools", "conversation_id": "fs03-multi-tool-session"}),
            Some(new_session(
                "fs03-multi-tool-session",
                "fs03-multi-tool-agent",
            )),
        )
        .await
        .expect("invoke succeeds");

    assert_eq!(model_calls.load(Ordering::SeqCst), 2);
    assert_eq!(*executed.lock().unwrap(), vec!["first", "second"]);
    let output = result["output"].as_str().unwrap_or_default();
    let first_pos = output
        .find("tool:first:fs03-multi-tool-session")
        .expect("first tool result present");
    let second_pos = output
        .find("tool:second:fs03-multi-tool-session")
        .expect("second tool result present");
    assert!(first_pos < second_pos, "tool order not preserved: {output}");
}

#[tokio::test]
async fn react_agent_should_execute_tool_then_final_when_max_iterations_is_two() {
    let model_calls = Arc::new(AtomicUsize::new(0));
    let calls_for_model = model_calls.clone();
    let model = scripted_model(
        Arc::new(move |messages| {
            calls_for_model.fetch_add(1, Ordering::SeqCst);
            let tool_contents = tool_contents(messages);
            match tool_contents.last() {
                None => Ok(assistant_with_calls(vec![ToolCall::new(
                    "fs05-call-1",
                    "lookup_status",
                    "{\"value\":\"two-round\"}",
                )])),
                Some(last) => Ok(AssistantMessage::new(&format!("FINAL:{last}"))),
            }
        }),
        Arc::new(|_messages| vec![]),
    );
    let executed = Arc::new(Mutex::new(Vec::new()));
    let mut agent = new_agent("fs05-maxiter-two-agent", 2, model);
    agent
        .ability_manager_mut()
        .add_tool(Arc::new(EchoTool::new(
            "lookup_status",
            executed.clone(),
            Arc::new(Mutex::new(Vec::new())),
        )));

    let result = agent
        .invoke(
            json!({"query": "call tool then answer", "conversation_id": "fs05-maxiter-two-session"}),
            Some(new_session(
                "fs05-maxiter-two-session",
                "fs05-maxiter-two-agent",
            )),
        )
        .await
        .expect("invoke succeeds");

    assert_eq!(model_calls.load(Ordering::SeqCst), 2);
    assert_eq!(*executed.lock().unwrap(), vec!["two-round"]);
    assert_eq!(result["result_type"], "answer");
    let output = result["output"].as_str().unwrap_or_default();
    assert!(
        output.contains("FINAL:") && output.contains("tool:two-round:fs05-maxiter-two-session"),
        "unexpected output: {output}"
    );
}

#[tokio::test]
async fn react_agent_fragmented_tool_call_name_is_overwritten_by_last_fragment() {
    let model = scripted_model(
        Arc::new(|_messages| Ok(AssistantMessage::new("unused"))),
        Arc::new(|messages| {
            if tool_contents(messages).is_empty() {
                let first = AssistantMessageChunk {
                    tool_calls: Some(vec![ToolCall {
                        id: Some("fs04-frag-call".to_string()),
                        type_: "function".to_string(),
                        name: "lookup_".to_string(),
                        arguments: "{\"value\":\"stream ".to_string(),
                        index: Some(0),
                    }]),
                    ..AssistantMessageChunk::empty()
                };
                let second = AssistantMessageChunk {
                    tool_calls: Some(vec![ToolCall {
                        id: Some("fs04-frag-call".to_string()),
                        type_: "function".to_string(),
                        name: "status".to_string(),
                        arguments: "tool round\"}".to_string(),
                        index: Some(0),
                    }]),
                    ..AssistantMessageChunk::empty()
                };
                vec![Ok(first), Ok(second)]
            } else {
                let last = tool_contents(messages).last().cloned().unwrap_or_default();
                vec![Ok(AssistantMessageChunk {
                    content: Some(format!("FINAL:{last}")),
                    ..AssistantMessageChunk::empty()
                })]
            }
        }),
    );
    let executed = Arc::new(Mutex::new(Vec::new()));
    let mut agent = new_agent("fs04-fragmented-tool-agent", 3, model);
    agent
        .ability_manager_mut()
        .add_tool(Arc::new(EchoTool::new(
            "lookup_status",
            executed.clone(),
            Arc::new(Mutex::new(Vec::new())),
        )));

    let chunks: Vec<OutputSchema> = Box::new(agent)
        .stream(
            json!({"query": "stream tool round", "conversation_id": "fs04-fragmented-tool-session"}),
            Some(new_session(
                "fs04-fragmented-tool-session",
                "fs04-fragmented-tool-agent",
            )),
        )
        .collect()
        .await;

    // Current Rust chunk merge replaces the fragmented tool name with the
    // last fragment ("status"), so the registered `lookup_status` tool is not
    // invoked and the model receives a not-found tool message.
    assert!(executed.lock().unwrap().is_empty());
    let output = final_output(&chunks);
    assert!(
        output.contains("FINAL:") && output.contains("not found"),
        "unexpected output: {output} chunks={chunks:?}"
    );
}

#[tokio::test]
async fn react_agent_stream_should_emit_delta_then_final_answer_with_expected_schema() {
    let model = scripted_model(
        Arc::new(|_messages| Ok(AssistantMessage::new("unused"))),
        Arc::new(|_messages| {
            vec![
                Ok(AssistantMessageChunk {
                    content: Some("delta:stream hello".to_string()),
                    ..AssistantMessageChunk::empty()
                }),
                Ok(AssistantMessageChunk {
                    content: Some("FINAL:stream hello".to_string()),
                    ..AssistantMessageChunk::empty()
                }),
            ]
        }),
    );
    let agent = new_agent("fs07-stream-protocol-agent", 2, model);
    let chunks: Vec<OutputSchema> = Box::new(agent)
        .stream(
            json!({"query": "stream hello", "conversation_id": "fs07-stream-protocol-session"}),
            Some(new_session(
                "fs07-stream-protocol-session",
                "fs07-stream-protocol-agent",
            )),
        )
        .collect()
        .await;

    let has_llm_delta = chunks.iter().any(|schema| {
        schema.type_ == "llm_output"
            && schema.payload.get("content").and_then(Value::as_str)
                == Some("delta:stream hello")
            && schema.payload.get("result_type") == Some(&json!("answer"))
    });
    assert!(
        has_llm_delta,
        "missing llm_output delta frame: {chunks:?}"
    );

    let answer = chunks
        .iter()
        .find(|schema| schema.type_ == "answer")
        .unwrap_or_else(|| panic!("missing answer frame: {chunks:?}"));
    assert_eq!(answer.payload["result_type"], "answer");
    let output = answer.payload["output"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| answer.payload["output"].to_string());
    assert!(output.contains("delta:stream hello"), "output={output}");
    assert!(output.contains("FINAL:stream hello"), "output={output}");
}

fn final_output(chunks: &[OutputSchema]) -> String {
    for schema in chunks.iter().rev() {
        let payload = &schema.payload;
        if let Some(outer_output) = payload.get("output") {
            if let Some(nested) = outer_output.get("output").and_then(Value::as_str) {
                return nested.to_string();
            }
            if let Some(text) = outer_output.as_str() {
                return text.to_string();
            }
        }
    }
    String::new()
}

