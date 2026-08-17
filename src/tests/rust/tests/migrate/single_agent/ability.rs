//! 迁移自 Java `singleagent/AbilityManagerTest.java`、`AbilityManagerSupplementTest.java`、
//! `AbilityExecutionErrorTest.java`。
//!
//! 行为差异：
//! - `BaseAbilityManager.add`：Java 同名覆盖，Rust 对重复名返回 `added:false`（不覆盖）；
//!   覆盖语义由 `add_ability`/`add_agent`/`add_workflow`/`add_mcp_server` 提供。
//! - `list_tool_info`：Rust 仅列出 `Tool` 能力（Java 会聚合 workflow/agent/mcp），
//!   因此 workflow/agent 的 toolInfo 列表演示在 Rust 侧不成立，跳过。
//! - `set_tool_description`：Rust 为文档化空操作（`ToolCard` 不可变），仅验证不可变
//!   （调用不 panic，且 description 不变）。
//! - MCP 客户端 / `Runner.resourceMgr` 全局注册表等集成场景不迁移。

use openjiuwen_core::foundation::llm::message::ToolMessage;
use openjiuwen_core::foundation::llm::tool_call::ToolCall;
use openjiuwen_core::foundation::tool::tool_card::ToolCard;
use openjiuwen_core::single_agent::ability::{
    normalize_python_like_json, parse_tool_args, Ability, AbilityManager, BaseAbilityManager,
};
use openjiuwen_core::single_agent::ability_execution_error::AbilityExecutionError;
use openjiuwen_core::single_agent::agent_card::AgentCard;
use openjiuwen_core::single_agent::rail::AgentCallbackContext;
use openjiuwen_core::common::exception::StatusCode;

// ==================== AbilityManagerTest ====================

#[test]
fn add_and_get_tool_card() {
    // Java `testAddAndGetToolCard`。
    let mut mgr = BaseAbilityManager::new();
    let tc = ToolCard::new("t1", "add", "addition tool");
    let r = mgr.add(tc);
    assert!(r.added);
    assert!(matches!(mgr.get_ability("add"), Some(Ability::Tool(c)) if c.name() == "add"));
}

#[test]
fn add_and_get_agent_card() {
    // Java `testAddAndGetAgentCard`。
    let mut mgr = BaseAbilityManager::new();
    let r = mgr.add_agent(AgentCard::new("a1", "sub-agent", "a sub agent"));
    assert!(r.added);
    assert!(matches!(mgr.get_ability("sub-agent"), Some(Ability::Agent(_))));
}

#[test]
fn add_multiple_tools() {
    // Java `testAddList`（Rust 一次 add 一个）。
    let mut mgr = BaseAbilityManager::new();
    mgr.add(ToolCard::new("1", "tool1", ""));
    mgr.add(ToolCard::new("2", "tool2", ""));
    assert!(mgr.get_ability("tool1").is_some());
    assert!(mgr.get_ability("tool2").is_some());
}

#[test]
fn get_nonexistent_returns_none() {
    // Java `testGetNonExistent`。
    let mgr = BaseAbilityManager::new();
    assert!(mgr.get_ability("nonexistent").is_none());
}

#[test]
fn list_all_has_two() {
    // Java `testListAll`。
    let mut mgr = BaseAbilityManager::new();
    mgr.add(ToolCard::new("1", "t1", ""));
    mgr.add_agent(AgentCard::new("2", "a1", ""));
    assert_eq!(mgr.list_all().len(), 2);
}

#[test]
fn list_all_empty() {
    // Java `testListEmpty`。
    let mgr = BaseAbilityManager::new();
    assert!(mgr.list_all().is_empty());
}

#[test]
fn remove_tool() {
    // Java `testRemoveTool`。
    let mut mgr = BaseAbilityManager::new();
    mgr.add(ToolCard::new("1", "removable", ""));
    assert!(mgr.remove_ability("removable"));
    assert!(mgr.get_ability("removable").is_none());
}

#[test]
fn remove_nonexistent_returns_false() {
    // Java `testRemoveNonExistent`。
    let mut mgr = BaseAbilityManager::new();
    assert!(!mgr.remove_ability("does_not_exist"));
}

#[test]
fn list_tool_info() {
    // Java `testListToolInfo`。
    let mut mgr = BaseAbilityManager::new();
    mgr.add(ToolCard::new("1", "calc", "calculator").with_params(serde_json::json!({"type": "object"})));
    let infos = mgr.list_tool_info();
    assert_eq!(infos.len(), 1);
    assert_eq!(infos[0].name, "calc");
    assert_eq!(infos[0].description, "calculator");
}

#[test]
fn list_tool_info_empty() {
    // Java `testListToolInfoEmpty`。
    let mgr = BaseAbilityManager::new();
    assert!(mgr.list_tool_info().is_empty());
}

#[test]
fn list_tool_info_null_description_empty_string() {
    // Java `testListToolInfoNullDescription`。
    let mut mgr = BaseAbilityManager::new();
    mgr.add(ToolCard::new("1", "no-desc", ""));
    let infos = mgr.list_tool_info();
    assert_eq!(infos.len(), 1);
    assert_eq!(infos[0].description, "");
}

#[test]
fn list_tool_info_null_input_params_not_null() {
    // Java `testListToolInfoNullInputParams`。
    let mut mgr = BaseAbilityManager::new();
    mgr.add(ToolCard::new("1", "no-params", "desc"));
    let infos = mgr.list_tool_info();
    // parameters 至少是空对象（非 null）。
    assert!(infos[0].parameters.is_object());
}

#[test]
fn set_tool_description_is_documented_noop() {
    // Java `testSetToolDescription`：Rust 为文档化空操作（ToolCard 不可变）。
    let mut mgr = BaseAbilityManager::new();
    mgr.add(ToolCard::new("1", "mytool", "old"));
    mgr.set_tool_description("mytool", "new description");
    // 不 panic；description 保持原值（Rust 不可变语义）。
    assert!(matches!(mgr.get_ability("mytool"), Some(Ability::Tool(c)) if c.description() == "old"));
    // 对不存在工具也不 panic。
    mgr.set_tool_description("nonexistent", "desc");
}

#[test]
fn add_same_name_returns_not_added() {
    // Java `testAddSameNameOverwrites`：Rust `add` 对重复名返回 `added:false`。
    let mut mgr = BaseAbilityManager::new();
    mgr.add(ToolCard::new("1", "dup", "first"));
    let second = mgr.add(ToolCard::new("2", "dup", "second"));
    assert!(!second.added);
    assert_eq!(second.reason, "already exists");
    // 首次注册的卡片保留。
    assert!(matches!(mgr.get_ability("dup"), Some(Ability::Tool(c)) if c.description() == "first"));
}

// ==================== AbilityManagerSupplementTest ====================

#[test]
fn add_and_get_workflow_card() {
    // Java `testAddAndGetWorkflowCard`（Rust 用不透明 `Value` 承载 WorkflowCard）。
    let mut mgr = BaseAbilityManager::new();
    let wf = serde_json::json!({"name": "wf-1", "description": "test workflow"});
    let r = mgr.add_workflow(wf);
    assert!(r.added);
    assert_eq!(r.name, "wf-1");
    assert!(matches!(mgr.get_ability("wf-1"), Some(Ability::Workflow(_))));
}

#[test]
fn remove_workflow_card() {
    // Java `testRemoveWorkflowCard`。
    let mut mgr = BaseAbilityManager::new();
    mgr.add_workflow(serde_json::json!({"name": "wf-rem"}));
    assert!(mgr.remove_ability("wf-rem"));
    assert!(mgr.get_ability("wf-rem").is_none());
}

#[test]
fn add_and_get_mcp_server_config() {
    // Java `testAddAndGetMcpServerConfig`（Rust 用不透明 `Value` 承载 McpServerConfig）。
    let mut mgr = BaseAbilityManager::new();
    let mcp = serde_json::json!({"serverName": "mcp-server-1", "serverId": "mcp-id-1"});
    let r = mgr.add_mcp_server(mcp);
    assert!(r.added);
    assert_eq!(r.name, "mcp-server-1");
    assert!(matches!(mgr.get_ability("mcp-server-1"), Some(Ability::Mcp(_))));
}

#[test]
fn get_searches_all_maps() {
    // Java `testGetSearchesAllMaps`。
    let mut mgr = BaseAbilityManager::new();
    mgr.add_workflow(serde_json::json!({"name": "unique-wf"}));
    mgr.add_agent(AgentCard::new("a", "unique-agent", ""));
    mgr.add_mcp_server(serde_json::json!({"serverName": "unique-mcp"}));
    assert!(matches!(mgr.get_ability("unique-wf"), Some(Ability::Workflow(_))));
    assert!(matches!(mgr.get_ability("unique-agent"), Some(Ability::Agent(_))));
    assert!(matches!(mgr.get_ability("unique-mcp"), Some(Ability::Mcp(_))));
}

#[test]
fn remove_searches_all_maps() {
    // Java `testRemoveSearchesAllMaps`。
    let mut mgr = BaseAbilityManager::new();
    mgr.add_workflow(serde_json::json!({"name": "wf-to-remove"}));
    mgr.add_agent(AgentCard::new("a", "ag-to-remove", ""));
    assert!(mgr.remove_ability("wf-to-remove"));
    assert!(mgr.remove_ability("ag-to-remove"));
}

#[test]
fn list_all_mixed_has_four() {
    // Java `testListAllMixed`。
    let mut mgr = BaseAbilityManager::new();
    mgr.add(ToolCard::new("1", "t1", ""));
    mgr.add_workflow(serde_json::json!({"name": "w1"}));
    mgr.add_agent(AgentCard::new("a", "a1", ""));
    mgr.add_mcp_server(serde_json::json!({"serverName": "m1"}));
    assert_eq!(mgr.list_all().len(), 4);
}

#[tokio::test]
async fn execute_with_empty_list_returns_empty() {
    // Java `testExecuteWithEmptyList`。
    let mgr = BaseAbilityManager::new();
    let ctx = AgentCallbackContext::new();
    let results = AbilityManager::execute(&mgr, &ctx, &[], None, None).await;
    assert!(results.is_empty());
}

#[tokio::test]
async fn execute_single_tool_call_not_found() {
    // Java `testExecuteSingleToolCallNotFound` / NullArguments / BlankArguments /
    // InvalidJson：工具未注册 → AbilityExecutionError。
    let mgr = BaseAbilityManager::new();
    for args in ["{}", "", "   ", "not json"] {
        let tc = ToolCall::new("tc-1", "nonexistent-tool", args);
        let err = mgr.execute_single_tool_call(&tc, None, None).await.unwrap_err();
        assert!(err.inner().message().contains("not found"));
        assert!(err.inner().status() == StatusCode::AgentToolExecutionError);
    }
}

#[tokio::test]
async fn execute_single_tool_call_invokes_registered_tool() {
    // Java `testExecuteSingleToolCallResolves...` 的本地工具路径：注册一个 echo 工具
    // 后调用成功。
    let mut mgr = BaseAbilityManager::new();
    let card = ToolCard::new("echo", "echo", "returns input");
    let func =
        openjiuwen_core::foundation::tool::function::LocalFunction::new(card, |inputs| Ok(inputs));
    mgr.add_tool(std::sync::Arc::new(func));
    let tc = ToolCall::new("tc-1", "echo", r#"{"msg": "hi"}"#);
    let entry = mgr.execute_single_tool_call(&tc, None, None).await.unwrap();
    assert_eq!(entry.result["msg"], "hi");
    assert_eq!(entry.tool_message.unwrap().tool_call_id, "tc-1");
}

// ==================== parse_tool_args / normalize_python_like_json ====================

#[test]
fn parse_tool_args_strict_json() {
    let v = parse_tool_args(r#"{"a": 1, "b": "x"}"#);
    assert_eq!(v["a"], 1);
    assert_eq!(v["b"], "x");
}

#[test]
fn parse_tool_args_normalizes_python_literals() {
    let v = parse_tool_args("{'a': None, 'b': True, 'c': False}");
    assert_eq!(v["a"], serde_json::Value::Null);
    assert_eq!(v["b"], true);
    assert_eq!(v["c"], false);
}

#[test]
fn parse_tool_args_empty_returns_empty_object() {
    let v = parse_tool_args("");
    assert!(v.as_object().map(|m| m.is_empty()).unwrap_or(false));
}

#[test]
fn normalize_python_like_json_substitutes_literals() {
    let n = normalize_python_like_json("{'a': None, 'b': True}");
    assert_eq!(n, r#"{"a": null, "b": true}"#);
}

// ==================== AbilityExecutionErrorTest ====================

#[test]
fn ability_execution_error_message_and_tool_message() {
    // Java `testAbilityExecutionErrorToString` / `testAbilityExecutionErrorGetToolMessage`。
    let tm = ToolMessage::new("tc-1", "err");
    let err = AbilityExecutionError::new(
        StatusCode::AgentToolExecutionError,
        "test error",
        tm.clone(),
    );
    assert!(err.to_string().contains("test error"));
    assert_eq!(err.inner().message(), "test error");
    assert_eq!(err.tool_message().tool_call_id, "tc-1");
    assert_eq!(err.tool_message().content, serde_json::Value::String("err".into()));
}

#[test]
fn ability_execution_error_bridges_to_base_error() {
    let tm = ToolMessage::new("tc-1", "fail");
    let err = AbilityExecutionError::new(
        StatusCode::AgentToolExecutionError,
        "boom",
        tm,
    );
    let base: openjiuwen_core::common::exception::BaseError = err.into();
    assert_eq!(base.status(), StatusCode::AgentToolExecutionError);
    assert_eq!(base.message(), "boom");
}