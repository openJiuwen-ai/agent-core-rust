//! Additional public-API contract tests for gaps in Rail/Tool-MCP/Runner/Store.
//! These tests use only `openjiuwen_core` public exports.

use std::collections::{BTreeMap, HashMap};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use futures::Stream;
use openjiuwen_core::agents::rail::{
    AgentCallbackContext, AgentCallbackEvent, AgentRail, InvocationContext,
};
use openjiuwen_core::agents::{
    agent_registry, apply_model_call_force_finish, apply_pending_extra, apply_pending_inputs,
    call_id_from_inputs, normalize_python_like_json, parse_tool_args, stash_extra, stash_inputs,
    stash_model_call_force_finish, AgentCallback, AgentCallbackManager, AgentCard, AgentResult,
    Artifact, BaseAbilityManager, BaseAgent, Part, PromptMode, PromptSection, ReActAgent,
    SystemPromptBuilder,
};
use openjiuwen_core::common::exception::{BaseError, StatusCode};
use openjiuwen_core::common::{schema::BaseCard, TagMatchStrategy};
use openjiuwen_core::runner::ResourceMgr;
use openjiuwen_core::session::{OutputSchema, Session};
use openjiuwen_core::store::{
    BaseMessageStore, InMemoryMessageStore, InMemoryVectorStore, MessageAdd, MessageFilter,
    VectorSearchRequest, BaseVectorStore,
};
use openjiuwen_core::tools::{
    with_tool_timeout, Cancellation, LocalFunction, McpToolCard, Tool, ToolCard,
};
use openjiuwen_agent_core_tests::user_message;
use serde_json::{json, Value};

// ---------- rail / agent support ----------

#[test]
fn agent_registry_register_get_take_and_remove() {
    let id = "extra-registry-agent";
    let agent = ReActAgent::new(AgentCard::new(id, id, "registry test"));
    let (instance_id, handle) = agent_registry::register_react_agent(id, agent).expect("register");
    assert!(agent_registry::get_react_agent(id).is_some());
    assert!(agent_registry::get_react_agent_instance(&instance_id).is_some());
    assert!(Arc::ptr_eq(
        &agent_registry::get_react_agent(id).unwrap(),
        &handle
    ));
    assert!(agent_registry::take_react_agent_instance(&instance_id).is_some());
    assert!(agent_registry::get_react_agent(id).is_none());
    // Re-register then remove via public id.
    let agent2 = ReActAgent::new(AgentCard::new(id, id, "registry test 2"));
    agent_registry::register_react_agent(id, agent2).expect("re-register");
    assert!(agent_registry::remove_react_agent(id));
    assert!(agent_registry::get_react_agent(id).is_none());
}

#[test]
fn agent_result_artifact_part_serde_contract() {
    let result = AgentResult {
        task_id: Some("t1".to_string()),
        session_id: Some("s1".to_string()),
        status: Some(openjiuwen_core::controller::TaskStatus::Completed),
        artifacts: vec![Artifact {
            artifact_id: Some("a1".to_string()),
            name: "answer".to_string(),
            description: "desc".to_string(),
            parts: vec![Part {
                type_: "text".to_string(),
                content: "hello".to_string(),
                metadata: Default::default(),
            }],
            metadata: Default::default(),
        }],
        metadata: [("k".to_string(), json!("v"))].into_iter().collect(),
    };
    let value = serde_json::to_value(&result).unwrap();
    assert_eq!(value["task_id"], "t1");
    assert_eq!(value["artifacts"][0]["parts"][0]["type"], "text");
    let restored: AgentResult = serde_json::from_value(value).unwrap();
    assert_eq!(restored, result);
}

#[test]
fn system_prompt_builder_sections_modes_and_rendering() {
    let mut builder = SystemPromptBuilder::with_language_mode("en", "minimal");
    assert_eq!(builder.mode(), PromptMode::Minimal);
    builder.add_section(PromptSection::single("en", "identity", "you are helper", 20));
    builder.add_section(PromptSection::single("en", "tools", "tool list", 10));
    builder.add_section(PromptSection::single("en", "other", "hidden in minimal", 1));
    assert!(builder.has_section("identity"));
    let prompt = builder.build();
    assert!(prompt.contains("tool list"));
    assert!(prompt.contains("you are helper"));
    assert!(!prompt.contains("hidden in minimal"));
    assert!(prompt.find("tool list").unwrap() < prompt.find("you are helper").unwrap());
    builder.remove_section("tools");
    assert!(!builder.has_section("tools"));
    assert_eq!(PromptMode::normalize("none"), PromptMode::None);
    assert_eq!(PromptMode::normalize("unknown"), PromptMode::Full);
}

#[test]
fn parse_tool_args_and_python_like_json_normalization() {
    assert_eq!(normalize_python_like_json(""), "");
    assert_eq!(
        normalize_python_like_json("{'a': True, 'b': None, 'c': False}"),
        "{\"a\": true, \"b\": null, \"c\": false}"
    );
    assert_eq!(parse_tool_args(""), json!({}));
    assert_eq!(parse_tool_args("{\"a\":1}"), json!({"a": 1}));
    assert_eq!(parse_tool_args("{'a': True}"), json!({"a": true}));
    assert_eq!(parse_tool_args("not json"), json!({}));
}

#[test]
fn rail_writeback_inputs_extra_force_finish_and_call_id() {
    let mut ctx = AgentCallbackContext::new();
    stash_inputs(json!({"query": "from-writeback"}));
    apply_pending_inputs(&mut ctx);
    assert_eq!(ctx.inputs["query"], "from-writeback");

    let mut extra = HashMap::new();
    extra.insert("_marker".to_string(), json!(true));
    stash_extra(extra);
    apply_pending_extra(&mut ctx);
    assert_eq!(ctx.extra.get("_marker"), Some(&json!(true)));

    stash_model_call_force_finish(json!({"result_type": "interrupt"}));
    apply_model_call_force_finish(&mut ctx);
    let ff = ctx.consume_force_finish().expect("force finish applied");
    assert_eq!(ff.result["result_type"], "interrupt");

    assert_eq!(call_id_from_inputs(&json!({"tool_call": {"id": "c1"}})), "c1");
    assert_eq!(call_id_from_inputs(&json!({"tool_call_id": "c2"})), "c2");
    assert_eq!(call_id_from_inputs(&json!({})), "");
}

struct RecordingCallback {
    name: &'static str,
    events: Arc<Mutex<Vec<&'static str>>>,
}

#[async_trait]
impl AgentCallback for RecordingCallback {
    async fn fire(&self, _ctx: &AgentCallbackContext<'_>) {
        self.events.lock().unwrap().push(self.name);
    }
}

#[tokio::test]
async fn agent_callback_manager_priority_unregister_and_clear() {
    let mut manager = AgentCallbackManager::new("extra-cb-agent");
    let events = Arc::new(Mutex::new(Vec::new()));
    let low: Arc<dyn AgentCallback> = Arc::new(RecordingCallback {
        name: "low",
        events: events.clone(),
    });
    let high: Arc<dyn AgentCallback> = Arc::new(RecordingCallback {
        name: "high",
        events: events.clone(),
    });
    manager.register_callback(AgentCallbackEvent::BeforeInvoke, low.clone(), 10);
    manager.register_callback_default(AgentCallbackEvent::BeforeInvoke, high.clone());
    assert!(manager.has_hooks(AgentCallbackEvent::BeforeInvoke));
    assert!(!manager.has_hooks(AgentCallbackEvent::AfterInvoke));

    let mut ctx = AgentCallbackContext::new();
    manager
        .execute(AgentCallbackEvent::BeforeInvoke, &mut ctx)
        .await;
    assert_eq!(*events.lock().unwrap(), vec!["high", "low"]);

    manager.unregister_callback(AgentCallbackEvent::BeforeInvoke, &high);
    assert!(!manager.has_hooks(AgentCallbackEvent::AfterInvoke));
    let mut ctx = AgentCallbackContext::new();
    manager
        .execute(AgentCallbackEvent::BeforeInvoke, &mut ctx)
        .await;
    assert_eq!(*events.lock().unwrap(), vec!["high", "low", "low"]);

    manager.clear(Some(AgentCallbackEvent::BeforeInvoke));
    assert!(!manager.has_hooks(AgentCallbackEvent::BeforeInvoke));
}

#[test]
fn invocation_context_extension_roundtrip() {
    let mut invocation = InvocationContext::default();
    invocation.query = Some("q".to_string());
    invocation.insert("num", Arc::new(42u32));
    assert_eq!(invocation.get::<u32>("num").map(|v| *v), Some(42));
    assert!(invocation.get::<String>("num").is_none());
}

// ---------- Tool / MCP contracts ----------

#[tokio::test]
async fn tool_card_and_local_function_contract() {
    let card = ToolCard::new("t-extra", "echo_tool", "echo")
        .with_params(json!({"type":"object","properties":{"value":{"type":"string"}}}));
    assert_eq!(card.id(), "t-extra");
    assert_eq!(card.name(), "echo_tool");
    assert_eq!(card.tool_info().name, "echo_tool");
    let tool = LocalFunction::new(card, |inputs: Value| {
        Ok(json!(format!("echo:{}", inputs["value"].as_str().unwrap_or(""))))
    });
    assert_eq!(tool.card().name(), "echo_tool");
    assert_eq!(tool.invoke(json!({"value": "x"})).await.unwrap(), json!("echo:x"));
}

#[test]
fn mcp_tool_card_fields_and_json_contract() {
    let card = McpToolCard {
        base: BaseCard::with_id("srv.tool", "tool", "desc"),
        server_id: "srv".to_string(),
        server_name: "server".to_string(),
        input_params: json!({"type":"object"}),
    };
    assert_eq!(card.id(), "srv.tool");
    assert_eq!(card.name(), "tool");
    let value = serde_json::to_value(&card).unwrap();
    assert_eq!(value["name"], "tool");
    assert_eq!(value["server_id"], "srv");
    assert_eq!(value["input_params"]["type"], "object");
}

#[tokio::test]
async fn tool_timeout_and_cancellation_contract() {
    let err = with_tool_timeout(
        Some(Duration::from_millis(10)),
        "slow",
        async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            Ok::<_, BaseError>(())
        },
    )
    .await
    .expect_err("timeout expected");
    assert_eq!(err.status(), StatusCode::ToolExecutionTimeout);

    let cancellation = Cancellation::default();
    assert!(!cancellation.is_cancelled());
    cancellation.cancel();
    assert!(cancellation.is_cancelled());
    tokio::time::timeout(Duration::from_secs(1), cancellation.cancelled())
        .await
        .expect("cancelled resolves promptly");
}

// ---------- Runner / Store contracts ----------

struct TaggedAgent {
    card: AgentCard,
    ability: BaseAbilityManager,
    prompt: SystemPromptBuilder,
}

#[async_trait]
impl BaseAgent for TaggedAgent {
    fn card(&self) -> &AgentCard { &self.card }
    fn ability_manager(&self) -> &BaseAbilityManager { &self.ability }
    fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager { &mut self.ability }
    fn prompt_builder(&self) -> &SystemPromptBuilder { &self.prompt }
    fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder { &mut self.prompt }
    async fn register_rail(&mut self, _rail: Box<dyn AgentRail>) -> Result<(), BaseError> { Ok(()) }
    async fn invoke(&mut self, _inputs: Value, _session: Option<Session>) -> Result<Value, BaseError> { Ok(Value::Null) }
    fn stream(self: Box<Self>, _inputs: Value, _session: Option<Session>) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
        drop(self);
        Box::pin(futures::stream::empty())
    }
}

#[tokio::test]
async fn resource_mgr_tag_matching_and_tool_registration_contract() {
    let mut mgr = ResourceMgr::new();
    let card = AgentCard::new("tag-agent", "tag-agent", "");
    mgr.add_agent(
        card,
        Arc::new(|| Box::new(TaggedAgent {
            card: AgentCard::new("tag-agent", "tag-agent", ""),
            ability: BaseAbilityManager::new(),
            prompt: SystemPromptBuilder::new(),
        }) as Box<dyn BaseAgent>),
        "v1",
    );
    assert!(mgr.get_agent_by_id("tag-agent").is_some());
    assert!(mgr
        .get_agent("tag-agent", &["v1".to_string()], TagMatchStrategy::All)
        .is_some());
    assert!(mgr
        .get_agent("tag-agent", &["v2".to_string()], TagMatchStrategy::Any)
        .is_none());
    assert!(mgr
        .remove_agent("tag-agent", &["v1".to_string()], TagMatchStrategy::All, false)
        .unwrap()
        .is_some());

    let tool = Arc::new(LocalFunction::new(ToolCard::new("t1", "tool_one", ""), |_| Ok(json!(1))));
    mgr.add_tool_with_tag(tool, "t1");
    assert!(mgr.get_tool_with_tag("tool_one", &["t1".to_string()], TagMatchStrategy::All).is_some());
    assert!(mgr.get_tool_with_tag("tool_one", &["t2".to_string()], TagMatchStrategy::All).is_none());
    assert!(mgr
        .remove_tool("tool_one", &["t1".to_string()], TagMatchStrategy::All, false)
        .unwrap()
        .is_some());
}

#[tokio::test]
async fn in_memory_message_store_add_get_count_delete_contract() {
    let store = InMemoryMessageStore::new();
    let add = MessageAdd {
        message: user_message("hello store"),
        user_id: "u1".to_string(),
        scope_id: "s1".to_string(),
        session_id: Some("sess1".to_string()),
        timestamp: None,
    };
    let id = store.add_message(&add).await.unwrap();
    assert!(!id.is_empty());
    assert_eq!(store.count_messages(&MessageFilter::default()).await.unwrap(), 1);
    let (message, metadata) = store.get_message_by_id(&id).await.unwrap();
    assert_eq!(message.content_str(), "hello store");
    assert_eq!(metadata.user_id, "u1");
    let all = store.get_messages(&MessageFilter::default(), 10, None, None).await.unwrap();
    assert_eq!(all.len(), 1);
    assert!(store.delete_message_by_id(&id).await.unwrap());
    assert_eq!(store.count_messages(&MessageFilter::default()).await.unwrap(), 0);
}

#[tokio::test]
async fn in_memory_vector_store_collection_add_search_delete_contract() {
    let store = InMemoryVectorStore::new();
    let schema: openjiuwen_core::store::CollectionSchema = serde_json::from_value(json!({
        "fields": [
            {"name": "id", "dtype": "VARCHAR", "is_primary": true},
            {"name": "embedding", "dtype": "FLOAT_VECTOR", "dim": 2}
        ]
    }))
    .unwrap();
    store.create_collection("mem", &schema).await.unwrap();
    assert!(store.collection_exists("mem").await.unwrap());
    store
        .add_docs(
            "mem",
            &[
                json!({"id": "a", "embedding": [1.0, 0.0]}),
                json!({"id": "b", "embedding": [0.0, 1.0]}),
            ],
        )
        .await
        .unwrap();
    assert_eq!(store.doc_count("mem"), Some(2));
    let mut filters = BTreeMap::new();
    let results = store
        .search(VectorSearchRequest {
            collection_name: "mem",
            query_vector: &[1.0, 0.0],
            vector_field: "embedding",
            top_k: 1,
            filters: Some(&filters),
        })
        .await
        .unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].fields.get("id").and_then(Value::as_str), Some("a"));
    filters.clear();
    store.delete_collection("mem").await.unwrap();
    assert!(!store.collection_exists("mem").await.unwrap());
}
