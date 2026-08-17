//! 迁移自 Java `singleagent/BaseAgentTest.java` 与 `ReActAgentInterruptRegressionTest.java`
//! 中不依赖真实 LLM 的部分（rail 注册 init、工具自动注册、callback 注册与分发、
//! card / config 访问器）。
//!
//! Java `BaseAgent.unregisterRail` 的 init/uninit 生命周期在 Rust 侧因 `&mut self`
//! 借用来引用已注册 rail 不便直接触发，故在管理器层覆盖（见 `agent_callback_manager.rs`）。

use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use openjiuwen_core::foundation::tool::tool_card::ToolCard;
use openjiuwen_core::single_agent::agent_callback_manager::AgentCallback;
use openjiuwen_core::single_agent::agent_card::AgentCard;
use openjiuwen_core::single_agent::base::BaseAgent;
use openjiuwen_core::single_agent::rail::{AgentCallbackContext, AgentCallbackEvent, AgentRail, AgentRef};
use openjiuwen_core::single_agent::react_agent::ReActAgent;
use openjiuwen_core::single_agent::react_agent_config::ReActAgentConfig;

/// 记录 init/uninit 被调用的 rail。
struct TrackingRail {
    init_called: Arc<Mutex<bool>>,
}

#[async_trait]
impl AgentRail for TrackingRail {
    fn init(&mut self, _agent: &dyn AgentRef) {
        *self.init_called.lock().unwrap() = true;
    }
}

/// 携带一个工具的 rail（用于工具自动注册）。
struct ToolRail;

#[async_trait]
impl AgentRail for ToolRail {
    fn tools(&self) -> Vec<ToolCard> {
        vec![ToolCard::new("rail_tool", "rail_tool", "A rail tool")]
    }
    async fn before_invoke(&self, _ctx: &AgentCallbackContext<'_>) {}
}

/// 记录事件的独立回调。
struct RecordingCallback {
    event: AgentCallbackEvent,
    events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
}

#[async_trait]
impl AgentCallback for RecordingCallback {
    async fn fire(&self, _ctx: &AgentCallbackContext<'_>) {
        self.events.lock().unwrap().push(self.event);
    }
}

fn new_agent() -> ReActAgent {
    ReActAgent::new(AgentCard::new("test-agent", "test-agent", "Test agent"))
}

#[tokio::test]
async fn register_rail_calls_init() {
    // Java `ReActAgentInterruptRegressionTest.railLifecycleHooksAreCalled`（init 部分）。
    let init_called = Arc::new(Mutex::new(false));
    let rail = TrackingRail { init_called: init_called.clone() };
    let mut agent = new_agent();
    agent.register_rail(Box::new(rail)).await.unwrap();
    assert!(*init_called.lock().unwrap(), "rail init should be called on registration");
}

#[tokio::test]
async fn register_rail_auto_registers_tools() {
    // Java `BaseAgentTest.testRailToolsAutoRegistration`。
    let mut agent = new_agent();
    agent.register_rail(Box::new(ToolRail)).await.unwrap();
    assert!(agent.ability_manager().get_ability("rail_tool").is_some());
}

#[tokio::test]
async fn register_callback_and_fire_callback_event() {
    // Java `BaseAgentTest.testRegisterCallback` + `testFireCallbackEventTriggersRegisteredCallbacks`。
    let events = Arc::new(Mutex::new(Vec::new()));
    let cb: Arc<dyn AgentCallback> = Arc::new(RecordingCallback {
        event: AgentCallbackEvent::BeforeInvoke,
        events: events.clone(),
    });
    let mut agent = new_agent();
    agent.register_callback(AgentCallbackEvent::BeforeInvoke, cb, 50);
    let mut ctx = AgentCallbackContext::new();
    agent.fire_callback_event(AgentCallbackEvent::BeforeInvoke, &mut ctx).await;
    let got = events.lock().unwrap().clone();
    assert_eq!(got, vec![AgentCallbackEvent::BeforeInvoke]);
}

#[tokio::test]
async fn register_rail_dispatches_hooks() {
    // Java `BaseAgentTest.testRegisterRailRegistersHooks`：注册后 fire 事件，钩子被触发。
    let events = Arc::new(Mutex::new(Vec::new()));
    struct RecordingHooks {
        events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
    }
    #[async_trait]
    impl AgentRail for RecordingHooks {
        async fn before_invoke(&self, _ctx: &AgentCallbackContext<'_>) {
            self.events.lock().unwrap().push(AgentCallbackEvent::BeforeInvoke);
        }
        async fn after_model_call(&self, _ctx: &AgentCallbackContext<'_>) {
            self.events.lock().unwrap().push(AgentCallbackEvent::AfterModelCall);
        }
    }
    let rail = RecordingHooks { events: events.clone() };
    let mut agent = new_agent();
    agent.register_rail(Box::new(rail)).await.unwrap();
    let mut ctx = AgentCallbackContext::new();
    agent.fire_callback_event(AgentCallbackEvent::BeforeInvoke, &mut ctx).await;
    agent.fire_callback_event(AgentCallbackEvent::AfterModelCall, &mut ctx).await;
    let got = events.lock().unwrap().clone();
    assert_eq!(
        got,
        vec![AgentCallbackEvent::BeforeInvoke, AgentCallbackEvent::AfterModelCall]
    );
}

#[test]
fn card_accessors() {
    // Java `BaseAgentTest.testGetCard`。
    let agent = new_agent();
    assert_eq!(agent.card().name(), "test-agent");
    assert_eq!(agent.card().description(), "Test agent");
}

#[test]
fn configure_and_get_config() {
    // Java `BaseAgentTest.testConfigure`。
    let mut agent = new_agent();
    let mut config = ReActAgentConfig::new();
    config.configure_model("gpt-4").configure_max_iterations(10);
    agent.configure(config);
    let cfg = agent.get_config();
    assert_eq!(cfg["model_name"], "gpt-4");
    assert_eq!(cfg["max_iterations"], 10);
}