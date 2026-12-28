//! Migrated from Java
//! `agent-core-contract/.../scenario/InterruptAndSessionFunctionalTest.java`.
//!
//! Ported case: AC-FS-09 checkpoint restore across a fresh agent instance and
//! isolation between sessions.
//!
//! Not ported: AC-FS-08 interrupt/resume cases. Java's `BaseInterruptRail` /
//! `InterruptDecision` live in the Java harness module; Rust core exposes
//! `InterruptRequest`/`InteractiveInput` primitives but not the equivalent
//! public interrupt rail contract used by this suite.

use std::pin::Pin;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures::StreamExt;
use openjiuwen_core::agents::{AgentCard, BaseAgent, ReActAgent, ReActConfig};
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::models::{
    AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
    ModelClientConfig, ModelRequestConfig,
};
use openjiuwen_core::session::{OutputSchema, Session};
use openjiuwen_core::tools::ToolInfo;
use serde_json::{json, Value};

struct EchoStreamClient {
    recorded: Arc<Mutex<Vec<Vec<String>>>>,
}

#[async_trait]
impl BaseModelClient for EchoStreamClient {
    async fn invoke(
        &self,
        _model: &str,
        _messages: &[BaseMessage],
        _tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        unimplemented!("stream-only test client")
    }

    fn stream(
        &self,
        _model: &str,
        messages: &[BaseMessage],
        _tools: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn futures::Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        let contents: Vec<String> = messages.iter().map(|m| m.content_str()).collect();
        self.recorded.lock().unwrap().push(contents);
        let query = messages
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .map(|m| m.content_str())
            .unwrap_or_default();
        let chunk = AssistantMessageChunk {
            content: Some(format!("answer:{query}")),
            ..AssistantMessageChunk::empty()
        };
        Box::pin(futures::stream::iter(vec![Ok(chunk)]))
    }
}

fn new_agent(agent_id: &str, model: Model) -> ReActAgent {
    let card = AgentCard::new(agent_id, agent_id, "checkpoint functional agent");
    let mut agent = ReActAgent::new(card);
    let mut config = ReActConfig::new();
    config.model_name = "demo".to_string();
    config.max_iterations = 3;
    config.prompt_template = vec![json!({
        "role": "system",
        "content": "You are a checkpoint test agent."
    })];
    agent.configure(config);
    agent.set_llm(Some(model));
    agent
}

fn model_with(recorded: Arc<Mutex<Vec<Vec<String>>>>) -> Model {
    Model::with_client(
        Box::new(EchoStreamClient { recorded }),
        ModelClientConfig::new("OpenAI", "sk-test", "http://127.0.0.1:9/v1"),
        Some(ModelRequestConfig::new("demo")),
    )
}

fn final_output(chunks: &[OutputSchema]) -> String {
    for schema in chunks.iter().rev() {
        let payload = &schema.payload;
        if let Some(outer) = payload.get("output") {
            if let Some(nested) = outer.get("output").and_then(Value::as_str) {
                return nested.to_string();
            }
            if let Some(text) = outer.as_str() {
                return text.to_string();
            }
        }
    }
    String::new()
}

#[tokio::test]
async fn checkpoint_restore_should_continue_same_session_and_isolate_other_sessions() {
    let recorded = Arc::new(Mutex::new(Vec::new()));
    let agent_id = "fs09-checkpoint-agent";
    let session_one = "fs09-session-one";
    let session_two = "fs09-session-two";

    let agent1 = new_agent(agent_id, model_with(recorded.clone()));
    let chunks: Vec<OutputSchema> = Box::new(agent1)
        .stream(
            json!({"query": "alpha", "conversation_id": session_one}),
            Some(Session::with_agent(Some(session_one), agent_id)),
        )
        .collect()
        .await;
    assert!(final_output(&chunks).contains("answer:alpha"));

    let agent2 = new_agent(agent_id, model_with(recorded.clone()));
    let chunks: Vec<OutputSchema> = Box::new(agent2)
        .stream(
            json!({"query": "beta", "conversation_id": session_one}),
            Some(Session::with_agent(Some(session_one), agent_id)),
        )
        .collect()
        .await;
    assert!(final_output(&chunks).contains("answer:beta"));

    {
        let calls = recorded.lock().unwrap();
        assert!(calls.len() >= 2, "recorded calls: {calls:?}");
        let second_turn_context = calls[1].join("\n");
        assert!(second_turn_context.contains("alpha"));
        assert!(second_turn_context.contains("answer:alpha"));
        assert!(second_turn_context.contains("beta"));
    }

    let agent3 = new_agent(agent_id, model_with(recorded.clone()));
    let chunks: Vec<OutputSchema> = Box::new(agent3)
        .stream(
            json!({"query": "gamma", "conversation_id": session_two}),
            Some(Session::with_agent(Some(session_two), agent_id)),
        )
        .collect()
        .await;
    assert!(final_output(&chunks).contains("answer:gamma"));

    let calls = recorded.lock().unwrap();
    let third_turn_context = calls[2].join("\n");
    assert!(third_turn_context.contains("gamma"));
    assert!(!third_turn_context.contains("alpha"));
    assert!(!third_turn_context.contains("answer:alpha"));
}
