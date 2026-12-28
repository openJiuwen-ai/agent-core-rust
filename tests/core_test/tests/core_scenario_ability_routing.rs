//! Migrated from Java
//! `agent-core-contract/.../scenario/AbilityManagerRoutingFunctionalTest.java`.
//!
//! Ported case: MCP tool resolved from the global `ResourceMgr` and executed
//! through `AbilityManager::execute`.
//!
//! Not ported: direct Agent / Workflow card dispatch. Rust's
//! `BaseAbilityManager::execute` docs state the agent/workflow/mcp branches
//! fall through to tool resolution; workflow execution via `Runner` is also a
//! blocked stub in Rust core.

use std::sync::Arc;

use openjiuwen_core::agents::rail::AgentCallbackContext;
use openjiuwen_core::agents::{Ability, AbilityManager, BaseAbilityManager};
use openjiuwen_core::common::TagMatchStrategy;
use openjiuwen_core::models::ToolCall;
use openjiuwen_core::runner::Runner;
use openjiuwen_core::tools::{LocalFunction, ToolCard};
use serde_json::{json, Value};

#[tokio::test]
async fn ability_manager_should_resolve_and_execute_mcp_tool_from_resource_mgr() {
    let server = json!({
        "serverId": "p0-mcp-route-srv",
        "serverName": "p0_route_mcp",
        "serverPath": "http://127.0.0.1:8999/mcp",
        "clientType": "sse"
    });
    let mut manager = BaseAbilityManager::new();
    manager.add_mcp_server(server);
    assert!(matches!(
        manager.get_ability("p0_route_mcp"),
        Some(Ability::Mcp(_))
    ));

    let tool_id = "p0-mcp-route-srv.p0_route_mcp.echo_tool";
    let card = ToolCard::new(tool_id, "echo_tool", "mcp routed echo");
    let tool = Arc::new(LocalFunction::new(card, |inputs: Value| {
        let value = inputs
            .get("value")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        Ok(json!(format!("mcp:{value}")))
    }));
    let mgr = Runner::resource_mgr();
    mgr.write().await.add_tool(tool, false);

    let ctx = AgentCallbackContext::new();
    let results = AbilityManager::execute(
        &manager,
        &ctx,
        &[ToolCall::new("mcp-call-1", "echo_tool", "{\"value\":\"hi\"}")],
        None,
        None,
    )
    .await;

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].result, json!("mcp:hi"));
    let tool_msg = results[0].tool_message.as_ref().expect("tool message");
    assert!(
        tool_msg
            .content
            .as_str()
            .unwrap_or_default()
            .contains("mcp:hi"),
        "content={:?}",
        tool_msg.content
    );

    // Clean up the global tool registration (`add_tool` keys by card name).
    let mut guard = mgr.write().await;
    let _ = guard.remove_tool("echo_tool", &[], TagMatchStrategy::All, true);
}
