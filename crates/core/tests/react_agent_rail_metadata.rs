//! ReActAgent rail metadata must remain stable for the whole invocation.
//!
//! These tests deliberately exercise the public `BaseAgent` entry points. A
//! rail receives the request metadata at `BeforeInvoke` and must see the same
//! values again at `InvokeCompleted`, regardless of whether the invocation is
//! batch or streaming.

#![cfg(feature = "react_agent")]

use std::{
    pin::Pin,
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use futures::{Stream, StreamExt};
use openjiuwen_core::{
    agents::{
        rail::{AgentCallbackContext, AgentCallbackEvent, AgentRail},
        AgentCard, BaseAgent, ReActAgent,
    },
    common::exception::{build_error, BaseError, StatusCode},
    models::{
        AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
        ModelClientConfig,
    },
    session::OutputSchema,
};
use serde_json::{json, Value};

struct FixedModel {
    reply: String,
}

impl FixedModel {
    fn new(reply: impl Into<String>) -> Self {
        Self {
            reply: reply.into(),
        }
    }
}

#[async_trait]
impl BaseModelClient for FixedModel {
    async fn invoke(
        &self,
        _: &str,
        _: &[BaseMessage],
        _: Option<&[openjiuwen_core::tools::ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        Ok(AssistantMessage::new(&self.reply))
    }

    fn stream(
        &self,
        _: &str,
        _: &[BaseMessage],
        _: Option<&[openjiuwen_core::tools::ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        let mut chunk = AssistantMessageChunk::empty();
        chunk.content = Some(self.reply.clone());
        Box::pin(futures::stream::once(async move { Ok(chunk) }))
    }
}

fn agent() -> ReActAgent {
    let mut agent = ReActAgent::new(AgentCard::new("rail-metadata", "test", ""));
    agent.set_llm(Some(Model::with_client(
        Box::new(FixedModel::new("fixed answer")),
        ModelClientConfig::new("OpenAI", "unused", "https://unused.invalid/v1"),
        None,
    )));
    agent
}

#[derive(Debug, Clone, PartialEq)]
struct InvocationMetadata {
    query: Option<String>,
    conversation_id: Option<String>,
    query_payload: Option<Value>,
}

impl InvocationMetadata {
    fn from(ctx: &AgentCallbackContext<'_>) -> Self {
        Self {
            query: ctx.invocation.query.clone(),
            conversation_id: ctx.invocation.conversation_id.clone(),
            query_payload: ctx.invocation.query_payload.clone(),
        }
    }
}

#[derive(Default)]
struct MetadataObservations {
    before: Mutex<Option<InvocationMetadata>>,
    completed: Mutex<Vec<InvocationMetadata>>,
}

struct MetadataRail {
    observations: Arc<MetadataObservations>,
}

#[async_trait]
impl AgentRail for MetadataRail {
    async fn fire_mut(
        &self,
        event: AgentCallbackEvent,
        ctx: &mut AgentCallbackContext<'_>,
    ) -> Result<(), BaseError> {
        match event {
            AgentCallbackEvent::BeforeInvoke => {
                *self.observations.before.lock().unwrap() = Some(InvocationMetadata::from(ctx));
            }
            AgentCallbackEvent::InvokeCompleted => {
                let current = InvocationMetadata::from(ctx);
                let expected = self
                    .observations
                    .before
                    .lock()
                    .unwrap()
                    .clone()
                    .expect("BeforeInvoke must run before InvokeCompleted");
                assert_eq!(current, expected);
                self.observations.completed.lock().unwrap().push(current);
            }
            _ => {}
        }
        Ok(())
    }
}

fn request() -> Value {
    json!({
        "query": "hello rail",
        "user_id": "alice",
        "conversation_id": "conversation-42",
        "query_payload": {"caller": "test"},
        "nested": [1, true, "payload"]
    })
}

#[tokio::test]
async fn base_agent_invoke_preserves_invocation_metadata_until_completion() {
    let observations = Arc::new(MetadataObservations::default());
    let mut agent = agent();
    BaseAgent::register_rail(
        &mut agent,
        Box::new(MetadataRail {
            observations: observations.clone(),
        }),
    )
    .await
    .unwrap();

    let inputs = request();
    let result = BaseAgent::invoke(&mut agent, inputs.clone(), None)
        .await
        .unwrap();

    assert_eq!(result["output"], "fixed answer");
    let expected = InvocationMetadata {
        query: Some("hello rail".into()),
        conversation_id: Some("conversation-42".into()),
        query_payload: Some(inputs),
    };
    assert_eq!(
        observations.before.lock().unwrap().as_ref(),
        Some(&expected)
    );
    assert_eq!(
        observations.completed.lock().unwrap().as_slice(),
        &[expected]
    );
}

#[tokio::test]
async fn boxed_base_agent_stream_preserves_invocation_metadata_until_completion() {
    let observations = Arc::new(MetadataObservations::default());
    let mut agent = agent();
    BaseAgent::register_rail(
        &mut agent,
        Box::new(MetadataRail {
            observations: observations.clone(),
        }),
    )
    .await
    .unwrap();

    let inputs = request();
    let frames: Vec<OutputSchema> =
        BaseAgent::stream(Box::new(agent) as Box<dyn BaseAgent>, inputs.clone(), None)
            .collect()
            .await;

    assert!(
        frames.iter().any(|frame| frame.type_ == "answer"),
        "stream should contain the final answer frame: {frames:?}"
    );
    let expected = InvocationMetadata {
        query: Some("hello rail".into()),
        conversation_id: Some("conversation-42".into()),
        query_payload: Some(inputs),
    };
    assert_eq!(
        observations.before.lock().unwrap().as_ref(),
        Some(&expected)
    );
    assert_eq!(
        observations.completed.lock().unwrap().as_slice(),
        &[expected]
    );
}

struct RejectBeforeInvokeRail;

#[async_trait]
impl AgentRail for RejectBeforeInvokeRail {
    async fn fire_mut(
        &self,
        event: AgentCallbackEvent,
        _ctx: &mut AgentCallbackContext<'_>,
    ) -> Result<(), BaseError> {
        if event == AgentCallbackEvent::BeforeInvoke {
            return Err(build_error(StatusCode::Error, "before invoke rejected"));
        }
        Ok(())
    }
}

#[derive(Default)]
struct CancelDuringCleanup {
    events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
}

#[async_trait]
impl AgentRail for CancelDuringCleanup {
    async fn fire_mut(
        &self,
        event: AgentCallbackEvent,
        ctx: &mut AgentCallbackContext<'_>,
    ) -> Result<(), BaseError> {
        if event == AgentCallbackEvent::AfterInvoke {
            ctx.invocation.cancellation_token().cancel();
        }
        if matches!(
            event,
            AgentCallbackEvent::AfterInvoke | AgentCallbackEvent::InvokeCompleted
        ) {
            self.events.lock().unwrap().push(event);
        }
        Ok(())
    }
}

#[tokio::test]
async fn cancellation_inside_after_invoke_suppresses_completion_in_both_loops() {
    use openjiuwen_core::agents::rail::InvocationContext;
    use openjiuwen_core::session::create_agent_session;

    for streaming in [false, true] {
        let mut agent = agent();
        let rail = CancelDuringCleanup::default();
        let events = rail.events.clone();
        BaseAgent::register_rail(&mut agent, Box::new(rail))
            .await
            .unwrap();
        let session = create_agent_session(None, Some("rail-metadata"));
        let invocation = InvocationContext::default();
        let result = if streaming {
            agent
                .react_loop_stream_shared_session(&session, "stop", invocation)
                .await
        } else {
            agent
                .react_loop_invoke_shared_session(&session, "stop", invocation)
                .await
        };
        assert!(result.unwrap_err().is_termination());
        assert_eq!(*events.lock().unwrap(), [AgentCallbackEvent::AfterInvoke]);
        session
            .checkpointer()
            .unwrap()
            .release(session.get_session_id())
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn boxed_base_agent_stream_emits_error_frame_when_before_invoke_fails() {
    let mut agent = agent();
    BaseAgent::register_rail(&mut agent, Box::new(RejectBeforeInvokeRail))
        .await
        .unwrap();

    let frames: Vec<OutputSchema> =
        BaseAgent::stream(Box::new(agent) as Box<dyn BaseAgent>, request(), None)
            .collect()
            .await;

    let error = frames
        .iter()
        .find(|frame| frame.type_ == "error")
        .expect("stream must expose a rail failure as an error frame");
    assert_eq!(error.payload["result_type"], "error");
    assert_eq!(error.payload["output"], "before invoke rejected");
}

#[tokio::test]
async fn cancelled_request_keeps_prior_context_and_session_edits_survive_reload() {
    use openjiuwen_core::agents::rail::InvocationContext;
    use openjiuwen_core::session::create_agent_session;

    let mut agent = agent();
    let session = create_agent_session(None, Some("rail-metadata"));
    let id = session.get_session_id();
    assert!(agent.session_context_mut(id).is_none());
    agent
        .react_loop_invoke_shared_session(&session, "first", InvocationContext::default())
        .await
        .unwrap();
    let context = agent.session_context_mut(id).unwrap();
    let mut messages = context.get_messages().to_vec();
    messages.last_mut().unwrap().content = json!("edited");
    context.set_messages(messages);
    agent.save_session_context(&session).await.unwrap();
    agent.clear_session_context(id);
    assert!(agent.session_context_mut(id).is_none());

    let mut invocation = InvocationContext::default();
    let cancellation = invocation.cancellation_token();
    let pending = invocation.clone();
    cancellation.cancel();
    let error = agent
        .react_loop_invoke_shared_session(&session, "cancel before admission", pending)
        .await
        .unwrap_err();
    assert!(error.is_termination());
    let history = agent.session_context_mut(id).unwrap().get_messages();
    assert_eq!(history.len(), 2);
    assert_eq!(history[1].content_str(), "edited");
    session.checkpointer().unwrap().release(id).await.unwrap();
}
