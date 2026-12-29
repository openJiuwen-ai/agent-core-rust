//! External-consumer regressions: implementations use only the public `agents` facade.
use async_trait::async_trait;
use futures::{Stream, StreamExt};
use openjiuwen_core::{
    agents::{rail::AgentCallbackContext, AbilityManager, AgentCallback, BaseAbilityManager},
    common::exception::BaseError,
    context::{ModelContext, OffloadCapableContext, ProcessorContext, StatefulContext},
    models::{
        AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
        ModelClientConfig, ToolCall,
    },
    runner::Runner,
    store::checkpoint::SessionSnapshot,
    tools::{Tool, ToolCard, ToolInfo},
};
use serde_json::{json, Value};
use std::{collections::HashMap, pin::Pin, sync::Arc};

#[cfg(feature = "duplex_core")]
#[test]
fn duplex_session_and_voice_are_available_through_the_public_facade() {
    use openjiuwen_core::duplexagent::{
        session::{Agent, ReceiptBoundary, Session, SessionEngine},
        turns::DuplexTurnStartRequest,
        voice::{AudioFrame, VoiceTurnRuntime},
        DuplexReActAgent, Endpoint, SessionOutput,
    };
    fn send_sync<T: Send + Sync>() {}
    send_sync::<DuplexReActAgent>();
    send_sync::<Endpoint>();
    send_sync::<SessionOutput>();
    assert_eq!(ReceiptBoundary::default(), ReceiptBoundary::Commit);
    send_sync::<Agent>();
    send_sync::<Session>();
    send_sync::<SessionEngine>();
    send_sync::<VoiceTurnRuntime>();
    #[cfg(feature = "a2a_remote")]
    {
        use openjiuwen_core::duplexagent::protocol::{
            RemoteAgent, RemoteCall, RemoteMessage, RemoteResult,
        };
        send_sync::<RemoteAgent>();
        send_sync::<RemoteCall>();
        send_sync::<RemoteMessage>();
        send_sync::<RemoteResult>();
    }
    let frame = AudioFrame::new(vec![0; 320], 16_000, 1);
    assert_eq!(frame.pcm16.len(), 320);
    let input = DuplexTurnStartRequest::new("s", json!({"query":"测试"}));
    assert!(input.turn_id.is_none());
}

struct LegacyTool(ToolCard);
#[async_trait]
impl Tool for LegacyTool {
    fn card(&self) -> &ToolCard {
        &self.0
    }
    async fn invoke_inner(&self, value: Value) -> Result<Value, BaseError> {
        Ok(value)
    }
}
struct LegacyCallback;
#[async_trait]
impl AgentCallback for LegacyCallback {
    async fn fire(&self, _: &AgentCallbackContext<'_>) {}
}
struct LegacyProcessor(Vec<BaseMessage>);
impl ProcessorContext for LegacyProcessor {
    fn messages(&self) -> &[BaseMessage] {
        &self.0
    }
    fn set_messages(&mut self, messages: Vec<BaseMessage>) {
        self.0 = messages;
    }
    fn session_id(&self) -> &str {
        "legacy"
    }
    fn workspace_dir(&self) -> &str {
        ""
    }
    fn as_offload_capable(&mut self) -> Option<&mut dyn OffloadCapableContext> {
        None
    }
}
struct LegacyClient;
#[async_trait]
impl BaseModelClient for LegacyClient {
    async fn invoke(
        &self,
        _: &str,
        _: &[BaseMessage],
        _: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        Ok(serde_json::from_value(json!({"content":"legacy"})).unwrap())
    }
    fn stream(
        &self,
        _: &str,
        _: &[BaseMessage],
        _: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        Box::pin(futures::stream::empty())
    }
}
#[test]
fn legacy_snapshot_literal_and_json_shape_are_unchanged() {
    let snapshot = SessionSnapshot {
        version: 1,
        messages: vec![],
    };
    assert_eq!(
        serde_json::to_value(&snapshot).unwrap(),
        json!({"version":1,"messages":[]})
    );
    let restored: SessionSnapshot =
        serde_json::from_value(json!({"version":1,"messages":[]})).unwrap();
    assert_eq!(restored.version, 1);
    assert!(restored.messages.is_empty());
}
#[test]
fn ordinary_model_context_state_remains_stateless() {
    let mut context = ModelContext::new("legacy", 100);
    context.load_state(&HashMap::from([(
        "todo".into(),
        json!(["old application data"]),
    )]));
    assert!(context.save_state().is_empty());
}
#[tokio::test]
async fn existing_trait_implementations_need_no_new_methods() {
    let tool: Arc<dyn Tool> = Arc::new(LegacyTool(ToolCard::new("t", "t", "")));
    assert_eq!(
        tool.invoke(json!({"old":true})).await.unwrap(),
        json!({"old":true})
    );
    let cb: Arc<dyn AgentCallback> = Arc::new(LegacyCallback);
    cb.fire(&AgentCallbackContext::new()).await;
    let processor: Box<dyn ProcessorContext> = Box::new(LegacyProcessor(vec![]));
    assert_eq!(processor.size(), 0);
    let model = Model::with_client(
        Box::new(LegacyClient),
        ModelClientConfig::new("OpenAI", "legacy", "http://localhost"),
        None,
    );
    assert_eq!(
        model.invoke("legacy", &[], None).await.unwrap().content,
        json!("legacy")
    );
    assert!(model.stream("legacy", &[], None).next().await.is_none());
}
#[tokio::test]
async fn default_manager_retains_global_lookup_without_local_metadata() {
    let name = "legacy_api_global_echo";
    Runner::global()
        .write()
        .await
        .add_tool(Arc::new(LegacyTool(ToolCard::new(name, name, ""))), false);
    let manager = BaseAbilityManager::new();
    let result = manager
        .execute(
            &AgentCallbackContext::new(),
            &[ToolCall::new("c", name, "{\"value\":42}")],
            None,
            None,
        )
        .await;
    assert_eq!(result[0].result["value"], 42);
}
#[tokio::test]
async fn ordinary_parameter_parsing_retains_both_legacy_modes() {
    let mut manager = BaseAbilityManager::new();
    manager.add_tool(Arc::new(LegacyTool(ToolCard::new("echo", "echo", ""))));
    let call = ToolCall::new("c", "echo", "{'enabled': True, 'value': None}");
    let single = manager
        .execute_single_tool_call(&call, None, None)
        .await
        .unwrap();
    assert_eq!(single.result["enabled"], true);
    assert!(single.result["value"].is_null());
    let batch = manager
        .execute(&AgentCallbackContext::new(), &[call], None, None)
        .await;
    assert!(batch[0].result.get("enabled").is_none()); // legacy batch parser falls back to {}
    let array = manager
        .execute(
            &AgentCallbackContext::new(),
            &[ToolCall::new("a", "echo", "[1,2]")],
            None,
            None,
        )
        .await;
    assert_eq!(array[0].result, json!([1, 2]));
}
#[tokio::test]
async fn isolated_runtime_manager_still_rejects_non_object_arguments() {
    let mut manager = BaseAbilityManager::new();
    manager.allow_global_tools(false);
    manager.add_tool(Arc::new(LegacyTool(ToolCard::new("echo", "echo", ""))));
    assert!(manager
        .execute_single_tool_call(&ToolCall::new("c", "echo", "[1,2]"), None, None)
        .await
        .is_err());
}

#[tokio::test]
async fn ordinary_provider_errors_keep_legacy_messages_and_runtime_is_opt_in() {
    use openjiuwen_core::models::{ModelRequestConfig, OpenAIModelClient};
    let mut client = OpenAIModelClient::new(
        ModelRequestConfig::default(),
        ModelClientConfig::new("OpenAI", "test-only", "http://127.0.0.1:9"),
    )
    .unwrap();
    let error = client.invoke("legacy", &[], None).await.unwrap_err();
    assert!(
        error.message().starts_with("LLM invoke request failed:"),
        "{}",
        error.message()
    );
    let error = client
        .stream("legacy", &[], None)
        .next()
        .await
        .unwrap()
        .unwrap_err();
    assert!(error.message().starts_with("LLM stream request failed:"));
    client.enable_runtime_diagnostics();
    let error = client.invoke("legacy", &[], None).await.unwrap_err();
    assert_eq!(error.message(), "LLM transport failed");
}
