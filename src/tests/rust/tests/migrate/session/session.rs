//! 迁移自 `SessionBasicTest.java`（WorkflowSession + NodeSession 基础状态操作）。
//!
//! 使用 `openjiuwen_core::session::internal`（WorkflowSession / NodeSession / BaseSession）
//! 与 `openjiuwen_core::session::state_traits::InMemoryState` 的真实 API。
//!
//! 适配说明：Java 的 `node1.state()` 断言依赖 `instanceof WorkflowStateCollection`
//! 后调用 `commitCmp()`；Rust 中 `NodeSession` 的 `shared_state()` 是 `Arc<dyn State>`，
//! 无法直接调用节点级 `commit_cmp`，故用工作流级 `state.commit()`（`commit(None)`
//! 会 flush 全部分区，涵盖节点 comp/io 缓冲）替代，语义等价。

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Map, json};

use openjiuwen_core::session::agent_session::{AgentGroupSessionApi, AgentSessionApi, WorkflowSessionApi};
use openjiuwen_core::session::checkpointer::CheckpointSession;
use openjiuwen_core::session::internal::{BaseSession, NodeSession, WorkflowSession};
use openjiuwen_core::session::state_traits::{InMemoryState, State};

fn map_of(pairs: &[(&str, i64)]) -> Map<String, serde_json::Value> {
    let mut m = Map::new();
    for (k, v) in pairs {
        m.insert(k.to_string(), json!(v));
    }
    m
}

#[test]
fn workflow_context_global_state_via_commit_user_inputs() {
    let state_arc = Arc::new(InMemoryState::create_empty());
    let context: Arc<dyn BaseSession> = Arc::new(WorkflowSession::new(
        Some("wf1"),
        None,
        None,
        Some(state_arc.clone()),
        None,
    ));
    state_arc.commit_user_inputs(map_of(&[("a", 1), ("b", 2)]));
    assert_eq!(context.state().get_global(&json!("a")), Some(json!(1)));
    assert_eq!(context.state().get_global(&json!("b")), Some(json!(2)));
}

#[test]
fn node_inherits_workflow_global_state() {
    let state_arc = Arc::new(InMemoryState::create_empty());
    let context: Arc<dyn BaseSession> = Arc::new(WorkflowSession::new(
        Some("wf1"),
        None,
        None,
        Some(state_arc.clone()),
        None,
    ));
    state_arc.get_global_state().update_by_id("default", map_of(&[("a", 1), ("b", 2)])).unwrap();
    state_arc.get_global_state().commit(Some("default"));

    let node1 = NodeSession::with_id(context, "node1");
    assert_eq!(node1.node_id(), Some("node1"));
    assert_eq!(node1.executable_id(), "node1");
    assert_eq!(node1.parent_id(), "");
    assert_eq!(node1.state().get_global(&json!("a")), Some(json!(1)));
    assert_eq!(node1.state().get_global(&json!("b")), Some(json!(2)));
}

#[test]
fn node_update_and_commit() {
    let state_arc = Arc::new(InMemoryState::create_empty());
    let context: Arc<dyn BaseSession> = Arc::new(WorkflowSession::new(
        Some("wf1"),
        None,
        None,
        Some(state_arc.clone()),
        None,
    ));
    state_arc.commit_user_inputs(map_of(&[("a", 1), ("b", 2)]));

    let node1: Arc<dyn BaseSession> = Arc::new(NodeSession::with_id(context, "node1"));
    node1.shared_state().update_global(map_of(&[("c", 3)]));
    let mut url = Map::new();
    url.insert("url".to_string(), json!("0.0.0.1"));
    node1.shared_state().update(url).unwrap();
    state_arc.commit();

    assert_eq!(state_arc.get_global(&json!("c")), Some(json!(3)));
    assert_eq!(node1.state().get(&json!("url")), Some(json!("0.0.0.1")));
}

#[test]
fn node2_sees_global_not_component() {
    let state_arc = Arc::new(InMemoryState::create_empty());
    let context: Arc<dyn BaseSession> = Arc::new(WorkflowSession::new(
        Some("wf1"),
        None,
        None,
        Some(state_arc.clone()),
        None,
    ));
    state_arc.commit_user_inputs(map_of(&[("a", 1), ("b", 2)]));

    let node1: Arc<dyn BaseSession> = Arc::new(NodeSession::with_id(context.clone(), "node1"));
    node1.shared_state().update_global(map_of(&[("c", 3)]));
    let mut url = Map::new();
    url.insert("url".to_string(), json!("0.0.0.1"));
    node1.shared_state().update(url).unwrap();
    state_arc.commit();

    let node2 = NodeSession::with_id(context, "node2");
    assert_eq!(node2.state().get_global(&json!("c")), Some(json!(3)));
    // node2 must not see node1's component state.
    assert_eq!(node2.state().get(&json!("url")), None);
}

#[test]
fn nested_workflow_hierarchy() {
    let state_arc = Arc::new(InMemoryState::create_empty());
    let context: Arc<dyn BaseSession> = Arc::new(WorkflowSession::new(
        Some("wf1"),
        None,
        None,
        Some(state_arc.clone()),
        None,
    ));
    state_arc.commit_user_inputs(map_of(&[("a", 1), ("b", 2)]));

    let sub_workflow = NodeSession::with_id(context, "sub_workflow1");
    let sub_node1 = NodeSession::with_id(Arc::new(sub_workflow) as Arc<dyn BaseSession>, "node1");
    assert_eq!(sub_node1.node_id(), Some("node1"));
    assert_eq!(sub_node1.parent_id(), "sub_workflow1");
    assert_eq!(sub_node1.executable_id(), "sub_workflow1.node1");
}

#[test]
fn nested_sub_node_state_update_and_commit() {
    let state_arc = Arc::new(InMemoryState::create_empty());
    let context: Arc<dyn BaseSession> = Arc::new(WorkflowSession::new(
        Some("wf1"),
        None,
        None,
        Some(state_arc.clone()),
        None,
    ));
    state_arc.commit_user_inputs(map_of(&[("a", 11), ("b", 12)]));

    let sub_workflow = NodeSession::with_id(context, "sub_workflow1");
    let sub_node1: Arc<dyn BaseSession> =
        Arc::new(NodeSession::with_id(Arc::new(sub_workflow) as Arc<dyn BaseSession>, "node1"));
    sub_node1.shared_state().update_global(map_of(&[("c", 4)]));
    let mut url = Map::new();
    url.insert("url".to_string(), json!("0.0.0.2"));
    sub_node1.shared_state().update(url).unwrap();
    state_arc.commit();

    assert_eq!(sub_node1.state().get_global(&json!("c")), Some(json!(4)));
    assert_eq!(sub_node1.state().get(&json!("url")), Some(json!("0.0.0.2")));
}

#[test]
fn workflow_auto_generates_session_id() {
    let session = WorkflowSession::root(Some("wf1"));
    assert!(!session.session_id().is_empty());
}

#[test]
fn workflow_preserves_parent_session_id() {
    let parent = Arc::new(WorkflowSession::new(
        Some("wf1"),
        None,
        Some("parent-session-id"),
        None,
        None,
    )) as Arc<dyn BaseSession>;
    let child = WorkflowSession::with_parent(Some("wf2"), Some(parent));
    assert_eq!(child.session_id(), "parent-session-id");
}

#[test]
fn workflow_nesting_depth_root_is_zero() {
    let session = WorkflowSession::root(Some("wf1"));
    assert_eq!(session.workflow_nesting_depth(), 0);
}

#[test]
fn node_uses_parent_config() {
    let parent = Arc::new(WorkflowSession::root(Some("wf1"))) as Arc<dyn BaseSession>;
    parent
        .config()
        .add_workflow_config("wf1", json!({"spec": {"compConfigs": {"node1": {"type": "llm"}}}}))
        .unwrap();
    let node = NodeSession::with_id(parent, "node1");
    // Node delegates config() to its parent session.
    assert_eq!(node.node_config(), Some(json!({"type": "llm"})));
}

// ==========================================================================
// 集成测试（原 src/tests/migrate/it，已按模块并入本文件）
// ==========================================================================
// Java `multiagent/MultiAgentFacadeTest.java`（AgentGroupSessionApi 门面）：
// - createAgentGroupSessionUsesMultiagentFacade
// - agentGroupSessionApiRetainsAgentSessionHelpers
// Java `systemtest/SessionSystemTest.java`（WorkflowSessionApi / AgentSessionApi）：
// - testWorkflowSessionCreation / testWorkflowSessionAutoId / testMultipleSessions
// - testWorkflowSessionWithEnvs

#[test]
fn create_agent_group_session_uses_multiagent_facade() {
    // Java MultiAgentFacadeTest.createAgentGroupSessionUsesMultiagentFacade
    let mut envs = HashMap::new();
    envs.insert("topic".to_string(), json!("facade"));
    let session = AgentGroupSessionApi::create(Some("group-session"), Some(&envs));

    assert_eq!(session.session_id(), "group-session");
    assert_eq!(session.get_inner().get_env_or("topic", json!("")), json!("facade"));
}

#[test]
fn agent_group_session_api_retains_agent_session_helpers() {
    // Java MultiAgentFacadeTest.agentGroupSessionApiRetainsAgentSessionHelpers
    let mut envs = HashMap::new();
    envs.insert("owner".to_string(), json!("ops"));
    let session = AgentGroupSessionApi::new(Some("group-session"), Some(&envs));

    session
        .get_inner()
        .update_state(HashMap::from([("phase".to_string(), json!("routing"))]));

    assert_eq!(session.get_inner().get_state("phase"), Some(json!("routing")));
    assert_eq!(session.get_inner().get_env_or("owner", json!("")), json!("ops"));
}

#[test]
fn agent_group_session_api_auto_id_and_independent_ids() {
    let a = AgentGroupSessionApi::empty();
    let b = AgentGroupSessionApi::empty();
    assert!(!a.session_id().is_empty());
    assert_ne!(a.session_id(), b.session_id());
}

// 团队元数据富化（`enrich_with_team_metadata`）为私有方法，仅在生产模块内联测试
// 中覆盖（`agent_session.rs::agent_group_session_api_team_enrichment`），此处仅迁移
// facade 的 team_id / current_agent_id 存取语义。
#[test]
fn agent_group_session_team_id_metadata_accessors() {
    let api = AgentGroupSessionApi::with_id(Some("grp-1"));
    assert_eq!(api.team_id(), None);

    api.set_team_id(Some("team-A"));
    api.set_current_agent_id(Some("agent-B"));
    assert_eq!(api.team_id(), Some("team-A".to_string()));
    assert_eq!(api.current_agent_id(), Some("agent-B".to_string()));
}

#[test]
fn workflow_session_creation_with_session_id() {
    // Java testWorkflowSessionCreation
    let session = WorkflowSessionApi::with_id(Some("sess-1"));
    assert_eq!(session.session_id(), "sess-1");
}

#[test]
fn workflow_session_auto_generated_session_id() {
    // Java testWorkflowSessionAutoId
    let session = WorkflowSessionApi::with_id(None);
    assert!(!session.session_id().is_empty());
}

#[test]
fn workflow_session_multiple_sessions_independent_ids() {
    // Java testMultipleSessions
    let s1 = WorkflowSessionApi::with_id(None);
    let s2 = WorkflowSessionApi::with_id(None);
    assert_ne!(s1.session_id(), s2.session_id());
}

#[test]
fn workflow_session_with_environment_variables() {
    // Java testWorkflowSessionWithEnvs
    let mut envs = HashMap::new();
    envs.insert("DEBUG".to_string(), json!("true"));
    envs.insert("MAX_RETRIES".to_string(), json!(3));
    let session = WorkflowSessionApi::new(None, Some("env-session"), Some(&envs));

    assert_eq!(session.session_id(), "env-session");
    assert_eq!(session.envs().get("DEBUG"), Some(&json!("true")));
    assert_eq!(session.envs().get("MAX_RETRIES"), Some(&json!(3)));
}

#[test]
fn agent_session_api_env_and_state_helpers() {
    // Java AgentSessionApi 辅助（SessionSystemTest 间接覆盖）
    let mut envs = HashMap::new();
    envs.insert("owner".to_string(), json!("ops"));
    let session = AgentSessionApi::with_envs(Some("agent-s"), Some(&envs));

    assert_eq!(session.session_id(), "agent-s");
    assert_eq!(session.get_env_or("owner", json!("")), json!("ops"));
    assert_eq!(session.get_env("missing"), None);

    session.update_state(HashMap::from([("phase".to_string(), json!("routing"))]));
    assert_eq!(session.get_state("phase"), Some(json!("routing")));
}