//! Migrated from Java
//! `agent-core-contract/.../scenario/SessionControllerAndMcpFunctionalTest.java`.
//!
//! Ported cases: AC-FS-15 (context window/token), AC-FS-16 (session lifecycle),
//! AC-FS-18 (input event/output chunk), AC-FS-23 (AbilityManager add/list/
//! execute/remove and MCP server direct-call rejection).
//!
//! Not ported (crate-internal or API absent):
//! - AC-FS-17 `TaskManager` is not re-exported by the Rust controller facade.
//! - AC-FS-21 `McpServerConfigUtils` is crate-internal.
//! - AC-FS-22 `McpTool` construction is not re-exported by the tools facade.

use std::collections::HashMap;
use std::sync::Arc;

use openjiuwen_core::agents::rail::AgentCallbackContext;
use openjiuwen_core::agents::{Ability, AbilityManager, AgentCard, BaseAbilityManager};
use openjiuwen_core::context::{ContextEngine, ContextEngineConfig};
use openjiuwen_core::controller::{
    ControllerOutputChunk, ControllerOutputPayload, DataFrame, EventType, InputEvent,
};
use openjiuwen_core::models::ToolCall;
use openjiuwen_core::session::{AgentSessionApi, StreamMode};
use openjiuwen_core::store::checkpoint::SessionSnapshot;
use openjiuwen_core::tools::ToolCard;
use openjiuwen_agent_core_tests::{system_message, user_message};
use serde_json::json;

fn empty_snapshot() -> Arc<dyn Fn() -> SessionSnapshot + Send + Sync> {
    Arc::new(|| SessionSnapshot::from_messages(&[]))
}

#[tokio::test]
async fn context_token_counter_should_fallback_and_window_should_include_system_and_user_messages() {
    let mut config = ContextEngineConfig::default();
    config.default_window_message_num = Some(100);
    let mut engine = ContextEngine::new(config);
    let session_id = "fs15-token-session";
    let mut context = engine.create_context(session_id);
    context.add_messages(vec![user_message("hi")]).await;

    let mut kwargs = HashMap::new();
    let window = context
        .get_context_window(vec![], vec![], Some(10), Some(5), &mut kwargs)
        .await;
    assert_eq!(window.statistic.total_messages, 1);
    assert!(window.statistic.total_tokens > 0);
    assert_eq!(window.statistic.user_messages, 1);
    assert!(window.statistic.user_message_tokens > 0);
    assert!(window.statistic.total_tokens >= window.statistic.user_message_tokens);
    assert!(context.token_counter().is_some());

    let window = context
        .get_context_window(
            vec![system_message("system prompt")],
            vec![],
            Some(10),
            Some(5),
            &mut kwargs,
        )
        .await;
    let messages = window.get_messages();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].role, "system");
    assert_eq!(messages[1].role, "user");
}

#[tokio::test]
async fn session_lifecycle_should_support_state_stream_and_workflow_session() {
    let session_id = "fs16-session";
    let mut envs = HashMap::new();
    envs.insert("deviceId".to_string(), json!("dev-fs16"));
    let session = AgentSessionApi::with_envs_card_modes(
        Some(session_id),
        Some(&envs),
        Default::default(),
        Some(vec![StreamMode::Output, StreamMode::Custom]),
    );

    assert_eq!(session.session_id(), session_id);
    assert_eq!(session.get_env("deviceId"), Some(json!("dev-fs16")));
    assert_eq!(
        session.get_env_or("missing", json!("fallback")),
        json!("fallback")
    );

    assert!(session.pre_run(None).await.unwrap());
    assert!(!session.pre_run(None).await.unwrap());
    let mut state = HashMap::new();
    state.insert("result".to_string(), json!({"data": {"a": 1}}));
    session.update_state(state);
    let mut state = HashMap::new();
    state.insert("result".to_string(), json!({"data": {"b": 2}}));
    session.update_state(state);
    // Rust state update replaces the top-level key (Java deep-merges).
    assert_eq!(session.get_state("result"), Some(json!({"data": {"b": 2}})));
    assert!(session.dump_state().contains_key("result"));

    let mut first = HashMap::new();
    first.insert("seq".to_string(), json!(1));
    session.write_custom_stream(first).await.unwrap();
    let mut second = HashMap::new();
    second.insert("seq".to_string(), json!(2));
    session.write_custom_stream(second).await.unwrap();
    assert!(session.post_run(empty_snapshot()).await.unwrap());
    assert!(!session.post_run(empty_snapshot()).await.unwrap());

    let items = session.collect_stream_output().await;
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|item| !item.type_.is_empty()));
    assert_eq!(session.create_workflow_session().session_id(), session_id);
    session.reset_run_state();
}

#[test]
fn input_event_and_controller_output_chunk_should_keep_typed_payload_consistent() {
    let text_event = InputEvent::from_user_input(json!("hello")).unwrap();
    assert_eq!(text_event.base.event_type, EventType::Input);
    assert_eq!(text_event.input_data, vec![DataFrame::text("hello")]);

    let map_event = InputEvent::from_user_input(json!({"key": "value"})).unwrap();
    assert_eq!(map_event.base.event_type, EventType::Input);
    assert_eq!(map_event.input_data.len(), 1);
    assert_eq!(map_event.input_data[0].type_name(), "json");
    assert_eq!(map_event.input_data[0], DataFrame::json(json!({"key": "value"})));
    assert!(InputEvent::from_user_input(json!(42)).is_err());

    let mut payload = ControllerOutputPayload::task_completion(vec![DataFrame::text("done")]);
    payload.metadata = Some(json!({"source": "fs18"}));
    let chunk = ControllerOutputChunk::new(0, payload).with_last_chunk();
    assert_eq!(chunk.type_, ControllerOutputChunk::CONTROLLER_OUTPUT_TYPE);
    assert_eq!(chunk.index, 0);
    assert!(chunk.last_chunk);
    assert_eq!(chunk.controller_payload.type_, "task_completion");
    assert_eq!(
        chunk.controller_payload.metadata.as_ref().unwrap()["source"],
        "fs18"
    );
}

#[tokio::test]
async fn ability_manager_should_register_abilities_and_return_entry_for_missing_tool() {
    let mut manager = BaseAbilityManager::new();
    let tool_card = ToolCard::new("fs23_tool", "echo_tool", "echo");
    let agent_card = AgentCard::new("fs23_agent", "helper_agent", "helper");

    manager.add(tool_card.clone());
    manager.add_agent(agent_card);
    assert!(matches!(
        manager.get_ability("echo_tool"),
        Some(Ability::Tool(card)) if card.name() == "echo_tool"
    ));
    let names: Vec<String> = manager
        .list_tool_info()
        .into_iter()
        .map(|info| info.name)
        .collect();
    assert!(names.contains(&"echo_tool".to_string()), "names={names:?}");
    assert!(names.contains(&"helper_agent".to_string()), "names={names:?}");

    let ctx = AgentCallbackContext::new();
    let results = AbilityManager::execute(
        &manager,
        &ctx,
        &[ToolCall::new("fs23-call", "missing_tool", "{}")],
        None,
        None,
    )
    .await;
    assert_eq!(results.len(), 1);

    assert!(manager.remove("echo_tool"));
    assert!(manager.get_ability("echo_tool").is_none());
}

#[tokio::test]
async fn ability_manager_returns_tool_not_found_for_mcp_server_name_and_prefers_tool_routing() {
    let mut manager = BaseAbilityManager::new();
    manager.add_mcp_server(json!({
        "serverId": "fs23-mcp-route-id",
        "serverName": "fs23_mcp_server",
        "serverPath": "http://127.0.0.1:9000/mcp",
        "clientType": "sse"
    }));

    let ctx = AgentCallbackContext::new();
    let results = AbilityManager::execute(
        &manager,
        &ctx,
        &[ToolCall::new("fs23-mcp-direct-call", "fs23_mcp_server", "{}")],
        None,
        None,
    )
    .await;
    assert_eq!(results.len(), 1);
    let msg = results[0]
        .tool_message
        .as_ref()
        .expect("missing MCP server call should return a tool message");
    let content = msg.content.as_str().unwrap_or_default();
    // Current Rust behavior: MCP server names are not special-cased and fall
    // through to normal tool resolution.
    assert!(
        content.contains("Tool 'fs23_mcp_server' not found"),
        "content={content}"
    );

    let same_name_tool = ToolCard::new("fs23-same-name-tool", "fs23_mcp_server", "tool");
    manager.add(same_name_tool);
    assert!(matches!(
        manager.get_ability("fs23_mcp_server"),
        Some(Ability::Tool(card)) if card.name() == "fs23_mcp_server"
    ));
}
