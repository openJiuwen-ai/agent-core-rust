//! Migrated from Java
//! `extension-contract/.../foundation/tool/mcp/task/McpTaskScenarioTest.java`.
//!
//! Ported case: `taskMetadataStatusAndToolCardsShouldExposeTaskSupport`
//! (taskSupport metadata parsing + tool-card upgrade).
//!
//! Not ported: the two `McpTaskRpcSteps` cases — Rust's `McpTaskRpcSteps`
//! equivalent is crate-internal (`tools::mcp::task::mcp_task_rpc_steps`), not
//! exposed through the `tools` facade.

use openjiuwen_core::common::schema::BaseCard;
use openjiuwen_core::tools::{
    register_task_support, task_support_from_tool_map, upgrade, McpTaskSupportMode, McpToolCard,
};
use serde_json::json;

#[test]
fn task_metadata_and_tool_cards_should_expose_task_support() {
    assert_eq!(
        task_support_from_tool_map(&serde_json::Value::Null),
        McpTaskSupportMode::Forbidden
    );
    assert_eq!(
        task_support_from_tool_map(&json!({})),
        McpTaskSupportMode::Forbidden
    );
    assert_eq!(
        task_support_from_tool_map(&json!({"execution": {"taskSupport": "required"}})),
        McpTaskSupportMode::Required
    );
    assert_eq!(
        task_support_from_tool_map(&json!({"execution": {"task_support": "OPTIONAL"}})),
        McpTaskSupportMode::Optional
    );
    assert_eq!(
        task_support_from_tool_map(&json!({"_meta": {"execution": {"taskSupport": "required"}}})),
        McpTaskSupportMode::Required
    );
    assert_eq!(
        task_support_from_tool_map(&json!({"execution": {"taskSupport": "unknown"}})),
        McpTaskSupportMode::Forbidden
    );

    register_task_support("tool-task", "required");
    let base = McpToolCard {
        base: BaseCard::with_id("tool-task", "navigate", "nav"),
        server_id: "server-1".to_string(),
        server_name: "nav-server".to_string(),
        input_params: json!({"type": "object"}),
    };
    let upgraded = upgrade(base);
    assert_eq!(upgraded.base.id(), "tool-task");
    assert_eq!(upgraded.base.name(), "navigate");
    assert_eq!(upgraded.base.description(), "nav");
    assert_eq!(upgraded.base.server_id, "server-1");
    assert_eq!(upgraded.base.server_name, "nav-server");
    assert_eq!(upgraded.task_support.as_deref(), Some("required"));

    let regular = McpToolCard {
        base: BaseCard::with_id("tool-regular", "other", ""),
        server_id: String::new(),
        server_name: String::new(),
        input_params: json!({"type": "object"}),
    };
    assert!(upgrade(regular).task_support.is_none());
}
