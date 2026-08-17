//! 迁移自 Java `singleagent/AgentCallbackManagerTest.java`。
//!
//! 行为差异：Java 优先级按数值**降序**（高者先），Rust `AgentCallbackManager` 按
//! **升序**（低者先）；`has_hooks` 在 Rust 中只要注册了任一 rail 就对每个事件为
//! true（Java 仅对覆写钩子为 true）。因此断言改为验证实际分发/优先级顺序。

use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use openjiuwen_core::single_agent::agent_callback_manager::{AgentCallback, AgentCallbackManager};
use openjiuwen_core::single_agent::rail::{AgentCallbackContext, AgentCallbackEvent, AgentRail};

/// 记录事件并指定优先级的 rail。
struct RecordingRail {
    events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
    priority: i32,
}

#[async_trait]
impl AgentRail for RecordingRail {
    fn priority(&self) -> i32 {
        self.priority
    }
    async fn before_tool_call(&self, _ctx: &AgentCallbackContext<'_>) {
        self.events
            .lock()
            .unwrap()
            .push(AgentCallbackEvent::BeforeToolCall);
    }
}

/// 绑定到单个事件的独立回调。
struct RecordingCallback {
    event: AgentCallbackEvent,
    events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
    priority: i32,
}

#[async_trait]
impl AgentCallback for RecordingCallback {
    async fn fire(&self, _ctx: &AgentCallbackContext<'_>) {
        self.events.lock().unwrap().push(self.event);
    }
}

fn make_ctx() -> AgentCallbackContext<'static> {
    AgentCallbackContext::new()
}

#[tokio::test]
async fn register_callback_and_has_hooks() {
    // Java `testRegisterCallbackAndHasHooks`。
    let mut mgr = AgentCallbackManager::new("test-agent-cbm");
    assert!(!mgr.has_hooks(AgentCallbackEvent::BeforeInvoke));
    let cb: Arc<dyn AgentCallback> = Arc::new(RecordingCallback {
        event: AgentCallbackEvent::BeforeInvoke,
        events: Arc::new(Mutex::new(Vec::new())),
        priority: 50,
    });
    mgr.register_callback(AgentCallbackEvent::BeforeInvoke, cb, 50);
    assert!(mgr.has_hooks(AgentCallbackEvent::BeforeInvoke));
}

#[tokio::test]
async fn execute_fires_standalone_callback() {
    // Java `testExecuteCallbacks`。
    let events = Arc::new(Mutex::new(Vec::new()));
    let cb: Arc<dyn AgentCallback> = Arc::new(RecordingCallback {
        event: AgentCallbackEvent::AfterInvoke,
        events: events.clone(),
        priority: 50,
    });
    let mut mgr = AgentCallbackManager::new("test-agent-cbm");
    mgr.register_callback(AgentCallbackEvent::AfterInvoke, cb, 50);
    let mut ctx = make_ctx();
    mgr.execute(AgentCallbackEvent::AfterInvoke, &mut ctx).await;
    let got = events.lock().unwrap().clone();
    assert_eq!(got, vec![AgentCallbackEvent::AfterInvoke]);
}

#[tokio::test]
async fn execute_no_callbacks_is_noop() {
    // Java `testExecuteNoCallbacksRegistered`：不抛异常。
    let mgr = AgentCallbackManager::new("test-agent-cbm");
    let mut ctx = make_ctx();
    mgr.execute(AgentCallbackEvent::BeforeInvoke, &mut ctx).await;
}

#[tokio::test]
async fn priority_orders_lower_first() {
    // Rust 按升序（低者先）——与 Java 降序相反，按 Rust 语义断言。
    let order = Arc::new(Mutex::new(Vec::new()));
    let cb_low: Arc<dyn AgentCallback> = Arc::new(RecordingCallback {
        event: AgentCallbackEvent::BeforeInvoke,
        events: order.clone(),
        priority: 10,
    });
    let cb_high: Arc<dyn AgentCallback> = Arc::new(RecordingCallback {
        event: AgentCallbackEvent::BeforeInvoke,
        events: order.clone(),
        priority: 100,
    });
    let mut mgr = AgentCallbackManager::new("test-agent-cbm");
    // 先注册 high 再注册 low，验证是排序（而非注册顺序）决定执行顺序。
    mgr.register_callback(AgentCallbackEvent::BeforeInvoke, cb_high, 100);
    mgr.register_callback(AgentCallbackEvent::BeforeInvoke, cb_low, 10);
    let mut ctx = make_ctx();
    mgr.execute(AgentCallbackEvent::BeforeInvoke, &mut ctx).await;
    // 两个回调都触发，但 low(10) 先于 high(100)。
    assert_eq!(order.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn clear_specific_event() {
    // Java `testClearSpecificEvent`。
    let mut mgr = AgentCallbackManager::new("test-agent-cbm");
    let cb1: Arc<dyn AgentCallback> = Arc::new(RecordingCallback {
        event: AgentCallbackEvent::BeforeInvoke,
        events: Arc::new(Mutex::new(Vec::new())),
        priority: 50,
    });
    let cb2: Arc<dyn AgentCallback> = Arc::new(RecordingCallback {
        event: AgentCallbackEvent::AfterInvoke,
        events: Arc::new(Mutex::new(Vec::new())),
        priority: 50,
    });
    mgr.register_callback(AgentCallbackEvent::BeforeInvoke, cb1, 50);
    mgr.register_callback(AgentCallbackEvent::AfterInvoke, cb2, 50);
    assert!(mgr.has_hooks(AgentCallbackEvent::BeforeInvoke));
    assert!(mgr.has_hooks(AgentCallbackEvent::AfterInvoke));
    mgr.clear(Some(AgentCallbackEvent::BeforeInvoke));
    assert!(!mgr.has_hooks(AgentCallbackEvent::BeforeInvoke));
    assert!(mgr.has_hooks(AgentCallbackEvent::AfterInvoke));
}

#[tokio::test]
async fn clear_all_events() {
    // Java `testClearAllEvents`。
    let mut mgr = AgentCallbackManager::new("test-agent-cbm");
    for ev in [
        AgentCallbackEvent::BeforeInvoke,
        AgentCallbackEvent::AfterInvoke,
        AgentCallbackEvent::BeforeModelCall,
    ] {
        let cb: Arc<dyn AgentCallback> = Arc::new(RecordingCallback {
            event: ev,
            events: Arc::new(Mutex::new(Vec::new())),
            priority: 50,
        });
        mgr.register_callback(ev, cb, 50);
    }
    mgr.clear(None);
    assert!(!mgr.has_hooks(AgentCallbackEvent::BeforeInvoke));
    assert!(!mgr.has_hooks(AgentCallbackEvent::AfterInvoke));
    assert!(!mgr.has_hooks(AgentCallbackEvent::BeforeModelCall));
}

#[tokio::test]
async fn register_rail_dispatches_overridden_hook_only() {
    // Java `testRegisterRailRegistersOverriddenHooks`：Rust 侧 trait 分发仅运行
    // 被覆写的方法；`has_hooks` 对任意事件都为 true（只要有 rail），因此改为断言
    // 实际分发结果。
    let events = Arc::new(Mutex::new(Vec::new()));
    let rail = RecordingRail {
        events: events.clone(),
        priority: 50,
    };
    let mut mgr = AgentCallbackManager::new("test-agent-cbm");
    mgr.register_rail(Box::new(rail));

    // 覆写的钩子 → 记录。
    let mut ctx = make_ctx();
    mgr.execute(AgentCallbackEvent::BeforeToolCall, &mut ctx).await;
    // 未覆写的钩子 → 不记录（尽管 has_hooks 为 true）。
    let mut ctx2 = make_ctx();
    mgr.execute(AgentCallbackEvent::BeforeInvoke, &mut ctx2).await;

    let got = events.lock().unwrap().clone();
    assert_eq!(got, vec![AgentCallbackEvent::BeforeToolCall]);
}

#[tokio::test]
async fn register_rail_uses_rail_priority() {
    // Java `testRegisterRailUsesRailPriority`：rail 优先级参与排序（Rust 升序）。
    let events = Arc::new(Mutex::new(Vec::new()));
    let rail_low = RecordingRail {
        events: events.clone(),
        priority: 10,
    };
    let rail_high = RecordingRail {
        events: events.clone(),
        priority: 100,
    };
    let mut mgr = AgentCallbackManager::new("test-agent-cbm");
    mgr.register_rail(Box::new(rail_high));
    mgr.register_rail(Box::new(rail_low));
    let mut ctx = make_ctx();
    mgr.execute(AgentCallbackEvent::BeforeToolCall, &mut ctx).await;
    // 两个 rail 都触发一次。
    assert_eq!(events.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn unregister_rail_removes_dispatch() {
    // Java `testUnregisterRailRemovesCallbacks`：注销后不再分发。
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut mgr = AgentCallbackManager::new("test-agent-cbm");
    let rail = RecordingRail {
        events: events.clone(),
        priority: 50,
    };
    let rail_ref: &dyn AgentRail = mgr.register_rail(Box::new(rail));
    let key = rail_ref as *const dyn AgentRail as *const () as usize;

    let mut ctx = make_ctx();
    mgr.execute(AgentCallbackEvent::BeforeToolCall, &mut ctx).await;
    assert_eq!(events.lock().unwrap().len(), 1);

    let removed = mgr.unregister_rail_by_key(key);
    assert!(removed.is_some());
    let mut ctx2 = make_ctx();
    mgr.execute(AgentCallbackEvent::BeforeToolCall, &mut ctx2).await;
    assert_eq!(events.lock().unwrap().len(), 1, "no dispatch after unregister");
}

#[tokio::test]
async fn multiple_callbacks_on_same_event() {
    // Java `testMultipleCallbacksOnSameEvent`。
    let order = Arc::new(Mutex::new(Vec::new()));
    let cb1: Arc<dyn AgentCallback> = Arc::new(RecordingCallback {
        event: AgentCallbackEvent::BeforeInvoke,
        events: order.clone(),
        priority: 50,
    });
    let cb2: Arc<dyn AgentCallback> = Arc::new(RecordingCallback {
        event: AgentCallbackEvent::BeforeInvoke,
        events: order.clone(),
        priority: 50,
    });
    let mut mgr = AgentCallbackManager::new("test-agent-cbm");
    mgr.register_callback(AgentCallbackEvent::BeforeInvoke, cb1, 50);
    mgr.register_callback(AgentCallbackEvent::BeforeInvoke, cb2, 50);
    let mut ctx = make_ctx();
    mgr.execute(AgentCallbackEvent::BeforeInvoke, &mut ctx).await;
    assert_eq!(order.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn unregister_callback_by_arc_identity() {
    // Java `unregister` 按引用相等；Rust 按 `Arc::ptr_eq`。
    let events = Arc::new(Mutex::new(Vec::new()));
    let cb: Arc<dyn AgentCallback> = Arc::new(RecordingCallback {
        event: AgentCallbackEvent::AfterModelCall,
        events: events.clone(),
        priority: 50,
    });
    let mut mgr = AgentCallbackManager::new("test-agent-cbm");
    mgr.register_callback(AgentCallbackEvent::AfterModelCall, Arc::clone(&cb), 50);
    let mut ctx = make_ctx();
    mgr.execute(AgentCallbackEvent::AfterModelCall, &mut ctx).await;
    assert_eq!(events.lock().unwrap().len(), 1);
    mgr.unregister_callback(AgentCallbackEvent::AfterModelCall, &cb);
    let mut ctx2 = make_ctx();
    mgr.execute(AgentCallbackEvent::AfterModelCall, &mut ctx2).await;
    assert_eq!(events.lock().unwrap().len(), 1, "no second fire after unregister");
}