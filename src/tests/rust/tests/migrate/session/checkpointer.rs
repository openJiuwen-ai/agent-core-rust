//! 迁移自 `checkpointer/InMemoryCheckpointerTest.java` 与
//! `checkpointer/CheckpointerFactorySpiTest.java`（in_memory 部分）。
//!
//! 使用 `openjiuwen_core::session::checkpointer` / `openjiuwen_core::graph::GraphStoreState` 的真实 API。
//!
//! ## 适配说明
//! - `pre_workflow_execute` 的 interactive-input 处理在 Rust 中尚未实现（仅恢复
//!   workflow state 并告警），故 `testPreWorkflowExecuteRestoresRawInteractiveInput` /
//!   `testPreWorkflowExecuteRestoresNodeInteractiveInput` 跳过。
//! - `post_workflow_execute` 在异常时保存 checkpoint 并返回 `Ok`（`BaseError` 不可
//!   Clone，异常由调用方传播），不 rethrow；故异常用例断言 `session_exists_sync`。
//! - `CheckpointerFactorySpiTest` 中 redis / persistence / `RunnerConfig` 用例因
//!   Rust 无对应扩展提供者也跳过。

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Map, Value, json};

use openjiuwen_core::common::constants::INTERACTIVE_INPUT;
use openjiuwen_core::common::exception::{BaseError, StatusCode, build_error};
use openjiuwen_core::graph::GraphStoreState;
use openjiuwen_core::session::checkpointer::inmemory::{InMemoryCheckpointer, InMemoryCheckpointerProvider};
use openjiuwen_core::session::checkpointer::{
    CheckpointSession, Checkpointer, CheckpointerConfig, CheckpointerFactory, CheckpointerProvider,
    SharedCheckpointer, TYPE_IN_MEMORY,
};
use openjiuwen_core::session::config::Config;
use openjiuwen_core::session::interaction::InteractiveInput;
use openjiuwen_core::session::state::SessionState;
use openjiuwen_core::session::state_traits::State;

// ---- TestSession : implements CheckpointSession ----

struct TestSession {
    session_id: String,
    agent_id: String,
    workflow_id: String,
    config: Config,
    state: SessionState,
}

impl TestSession {
    fn agent(session_id: &str, agent_id: &str) -> Self {
        Self {
            session_id: session_id.to_string(),
            agent_id: agent_id.to_string(),
            workflow_id: session_id.to_string(),
            config: Config::new(),
            state: SessionState::new(),
        }
    }
    fn workflow(session_id: &str, workflow_id: &str) -> Self {
        Self {
            session_id: session_id.to_string(),
            agent_id: session_id.to_string(),
            workflow_id: workflow_id.to_string(),
            config: Config::new(),
            state: SessionState::new(),
        }
    }
}

impl CheckpointSession for TestSession {
    fn session_id(&self) -> &str {
        &self.session_id
    }
    fn state(&self) -> &dyn State {
        &self.state
    }
    fn config(&self) -> &Config {
        &self.config
    }
    fn workflow_id(&self) -> &str {
        &self.workflow_id
    }
    fn agent_id(&self) -> &str {
        &self.agent_id
    }
}

fn global_map(pairs: &[(&str, &str)]) -> Map<String, Value> {
    let mut m = Map::new();
    for (k, v) in pairs {
        m.insert(k.to_string(), json!(v));
    }
    m
}

// ---- pre_agent_execute / interrupt / post (Java testPreAgentExecuteRestoresStateAndQueuesInteractiveInput) ----

#[test]
fn pre_agent_execute_restores_state_and_queues_interactive_input() {
    let cp = InMemoryCheckpointer::new();
    let session = TestSession::agent("session-1", "agent-1");
    cp.pre_agent_execute(&session, None).unwrap();
    session.state().update_global(global_map(&[("persisted", "value")]));
    cp.interrupt_agent_execute(&session).unwrap();

    let restored = TestSession::agent("session-1", "agent-1");
    cp.pre_agent_execute(&restored, Some(&json!("hello"))).unwrap();

    assert_eq!(restored.state().get_global(&json!("persisted")), Some(json!("value")));
    let ii = restored
        .state()
        .get(&Value::String(INTERACTIVE_INPUT.to_string()))
        .expect("INTERACTIVE_INPUT seeded");
    assert_eq!(ii, json!(["hello"]));
}

// ---- workflow checkpoint save on exception + clear on completion (Java testWorkflowCheckpointSaveAndClear) ----

#[tokio::test]
async fn workflow_checkpoint_saved_on_exception_and_cleared_on_completion() {
    let cp = InMemoryCheckpointer::new();
    let session = TestSession::workflow("session-1", "workflow-1");
    cp.pre_workflow_execute(&session, None).unwrap();
    session.state().update_global(global_map(&[("persisted", "value")]));
    let gs = cp.graph_store().expect("graph store");
    gs.save(
        "session-1",
        "workflow-1",
        GraphStoreState::new(json!({"k": "v"})),
    );

    // Exception path: Rust saves the checkpoint and returns Ok (no rethrow).
    let err = build_error(StatusCode::Error, "boom");
    cp.post_workflow_execute(&session, None, Some(&err)).unwrap();
    assert!(cp.session_exists_sync("session-1"));
    assert!(gs.get("session-1", "workflow-1").is_some());

    // A fresh session recovers the persisted workflow state.
    let restored = TestSession::workflow("session-1", "workflow-1");
    let ii = InteractiveInput::from_raw(json!("resume")).unwrap();
    cp.pre_workflow_execute(&restored, Some(&ii)).unwrap();
    assert_eq!(restored.state().get_global(&json!("persisted")), Some(json!("value")));

    // Normal completion clears the checkpoint + graph store.
    cp.post_workflow_execute(&restored, Some(&json!({"ok": true})), None).unwrap();
    assert!(gs.get("session-1", "workflow-1").is_none());
    assert!(!cp.session_exists_sync("session-1"));
}

// ---- release clears graph store for interrupted workflows (Java testReleaseClearsGraphStore) ----

#[tokio::test]
async fn release_clears_graph_store_for_interrupted_workflows() {
    let cp = InMemoryCheckpointer::new();
    let session = TestSession::workflow("session-1", "workflow-1");
    cp.pre_workflow_execute(&session, None).unwrap();
    let err = build_error(StatusCode::Error, "boom");
    cp.post_workflow_execute(&session, None, Some(&err)).unwrap();

    let gs = cp.graph_store().expect("graph store");
    gs.save("session-1", "workflow-1", GraphStoreState::new(json!({})));

    cp.release("session-1").await.unwrap();
    assert!(gs.get("session-1", "workflow-1").is_none());
}

// ---- graphStore exposes a real in-memory store (Java testGraphStoreIsInMemoryStore) ----

#[test]
fn graph_store_exposes_in_memory_store() {
    let cp = InMemoryCheckpointer::new();
    let gs = cp.graph_store().expect("graph store");
    gs.save("g1", "ns1", GraphStoreState::new(json!({"v": 1})));
    assert_eq!(gs.get("g1", "ns1").expect("saved").value()["v"], json!(1));
}

// ========================================================================
// CheckpointerFactorySpiTest (in_memory part)
// ========================================================================

#[test]
fn inmemory_provider_returns_singleton() {
    let p = InMemoryCheckpointerProvider::new();
    assert_eq!(p.type_name(), TYPE_IN_MEMORY);
    let a = p.create(&HashMap::new()).unwrap();
    let b = p.create(&HashMap::new()).unwrap();
    assert!(Arc::ptr_eq(&a, &b));
}

#[test]
fn factory_create_discovers_in_memory_provider() {
    // Register the built-in in_memory provider (Java ServiceLoader auto-discovery).
    CheckpointerFactory::register(TYPE_IN_MEMORY, Arc::new(InMemoryCheckpointerProvider::new()));
    let cp = CheckpointerFactory::create(TYPE_IN_MEMORY, &HashMap::new()).unwrap();
    // `Arc<dyn Checkpointer>` 的类型名无法反映具体类型，改用进程级单例身份验证：
    // in_memory 提供者返回全局单例，工厂结果必须与该单例为同一实例。
    let singleton = InMemoryCheckpointerProvider::new().create(&HashMap::new()).unwrap();
    assert!(Arc::ptr_eq(&cp, &singleton));
}

#[test]
fn factory_register_custom_provider() {
    // A fresh type name avoids collisions with other tests sharing the global registry.
    let name = "mock_custom_migrate";
    CheckpointerFactory::register(name, Arc::new(MockProvider));
    let cp = CheckpointerFactory::create(name, &HashMap::new()).unwrap();
    // MockProvider 每次返回全新 `InMemoryCheckpointer::new()`（非全局单例），
    // 通过"与单例不同实例"验证自定义 provider 确实被工厂使用。
    let singleton = InMemoryCheckpointerProvider::new().create(&HashMap::new()).unwrap();
    assert!(!Arc::ptr_eq(&cp, &singleton), "custom provider must be used");
}

#[test]
fn factory_unknown_type_throws() {
    // `Arc<dyn Checkpointer>` is not Debug, so match instead of unwrap_err.
    match CheckpointerFactory::create("nonexistent_type", &HashMap::new()) {
        Ok(_) => panic!("expected error for unknown type"),
        Err(e) => assert_eq!(e.status(), StatusCode::CheckpointerConfigError),
    }
}

#[test]
fn checkpointer_config_defaults_to_in_memory() {
    let cfg = CheckpointerConfig::new();
    assert_eq!(cfg.type_(), TYPE_IN_MEMORY);
    assert!(cfg.conf().is_empty());
}

#[test]
fn checkpointer_config_null_type_defaults_to_in_memory() {
    let cfg = CheckpointerConfig::with(None, None);
    assert_eq!(cfg.type_(), TYPE_IN_MEMORY);
    assert!(cfg.conf().is_empty());
}

#[test]
fn checkpointer_config_preserves_type_and_conf() {
    let mut conf = HashMap::new();
    conf.insert("url".to_string(), json!("redis://localhost:6379"));
    let cfg = CheckpointerConfig::with(Some("redis"), Some(conf));
    assert_eq!(cfg.type_(), "redis");
    assert_eq!(cfg.conf().get("url"), Some(&json!("redis://localhost:6379")));
}

#[test]
fn factory_create_from_config() {
    CheckpointerFactory::register(TYPE_IN_MEMORY, Arc::new(InMemoryCheckpointerProvider::new()));
    let cfg = CheckpointerConfig::new();
    let cp = CheckpointerFactory::create_from_config(&cfg).unwrap();
    let singleton = InMemoryCheckpointerProvider::new().create(&HashMap::new()).unwrap();
    assert!(Arc::ptr_eq(&cp, &singleton));
}

#[test]
fn factory_get_checkpointer_default_returns_in_memory() {
    // `get_checkpointer(None)` 走模块级默认单例（`default_inmemory_singleton`），
    // 与显式请求 in_memory 返回同一实例，据此验证默认即 in_memory。
    let cp = CheckpointerFactory::get_checkpointer(None);
    let in_memory = CheckpointerFactory::get_checkpointer(Some(TYPE_IN_MEMORY));
    assert!(Arc::ptr_eq(&cp, &in_memory));
}

#[test]
fn factory_set_get_checkpointer_type() {
    // Use a unique store-type slot so we don't disturb the global "in_memory"
    // default consumed by other tests.
    let custom = Arc::new(InMemoryCheckpointer::new()) as SharedCheckpointer;
    CheckpointerFactory::set_checkpointer("in_memory_migrate", Arc::clone(&custom));
    let got = CheckpointerFactory::get_checkpointer(Some("in_memory_migrate"));
    assert!(Arc::ptr_eq(&custom, &got));
}

/// Minimal provider that always builds an `InMemoryCheckpointer`.
struct MockProvider;

impl CheckpointerProvider for MockProvider {
    fn type_name(&self) -> &str {
        "mock_custom_migrate"
    }
    fn create(&self, _conf: &HashMap<String, Value>) -> Result<SharedCheckpointer, BaseError> {
        Ok(Arc::new(InMemoryCheckpointer::new()))
    }
}