# openjiuwen_core::agents::agent_registry

[模块总览](../agents.README.md)

源码门面：`crates/core/src/agents.rs`；实现分别位于 `crates/core/src/react_agent/agent_registry.rs` 和 `crates/core/src/controller_agent/agent_registry.rs`。注册表在当前进程内保存共享 Agent 实例，供宿主和 A2A 执行器查找；`runner::ResourceMgr` 的 Agent 工厂注册是另一套入口。

## ReAct Agent 注册表

以下函数需要 `react_agent`。表中的句柄类型均为 `Arc<tokio::sync::Mutex<ReActAgent>>`，从公开的 `agents::ReActAgent` 构造。

| 函数 | 返回值 | 参数与行为 |
| --- | --- | --- |
| `register_react_agent(id: &str, agent: ReActAgent)` | `Result<(String, Arc<tokio::sync::Mutex<ReActAgent>>), ()>` | 按公共 id 注册，成功返回新生成的实例 UUID 和共享句柄；id 已存在时返回 `Err(())`，保留原实例 |
| `get_react_agent(id: &str)` | `Option<Arc<tokio::sync::Mutex<ReActAgent>>>` | 按公共 id 查询 |
| `get_react_agent_instance(id: &str)` | 同上 | 按实例 UUID 查询 |
| `remove_react_agent(id: &str)` | `bool` | 按公共 id 移除；返回是否存在 |
| `take_react_agent(id: &str)` | `Option<Arc<tokio::sync::Mutex<ReActAgent>>>` | 按公共 id 移除并返回句柄，同时删除实例 UUID 索引 |
| `take_react_agent_instance(id: &str)` | 同上 | 按实例 UUID 移除并返回句柄，不影响后来复用公共 id 的其他实例 |
| `take_react_agent_if_matches(id: &str, expected: &Arc<tokio::sync::Mutex<ReActAgent>>)` | 同上 | 只有公共 id 仍指向 `expected` 的同一个 `Arc` 实例时才移除 |

查询不到时返回 `None`，`remove_react_agent` 返回 `false`。`take_*` 只从注册表移除，已克隆的句柄仍可使用；需要清理实例资源时，应先 `take_*`，再等待其异步 Mutex 并执行清理，避免新的查找进入该实例。

**示例**：在 [core 总览](../../core.README.md) 的依赖配置下使用，不需要模型服务。

```rust
use openjiuwen_core::agents::{AgentCard, ReActAgent};
use openjiuwen_core::agents::agent_registry::{
    get_react_agent_instance, register_react_agent, take_react_agent_if_matches,
};

fn register_then_remove() -> Result<(), ()> {
    let id = "registry-example";
    let agent = ReActAgent::new(AgentCard::new(id, "Example", "Registry example"));
    let (instance_id, handle) = register_react_agent(id, agent)?;
    assert!(get_react_agent_instance(&instance_id).is_some());
    assert!(take_react_agent_if_matches(id, &handle).is_some());
    assert!(get_react_agent_instance(&instance_id).is_none());
    Ok(())
}
```

## Controller Agent 注册表

以下函数需要 `controller_agent`。

| 函数 | 返回值 | 参数与行为 |
| --- | --- | --- |
| `register_controller_agent(id: &str, agent: ControllerAgent)` | `()` | 按公共 id 注册；同 id 注册会替换原实例 |
| `get_controller_agent(id: &str)` | `Option<Arc<tokio::sync::Mutex<ControllerAgent>>>` | 返回共享句柄，未知 id 返回 `None` |
| `remove_controller_agent(id: &str)` | `bool` | 删除注册项，返回是否存在；不自动释放已克隆句柄 |

## 路径迁移

ReAct 和 Controller 通过 `agents::agent_registry` 注册。双工智能体复用 `Runner::resource_mgr().write().await.add_agent(card, agent.agent_factory(), tag)`。同一工厂供 Runner 和 A2A Server 使用。调用方保留 `DuplexReActAgent::new` 返回的 `Arc`，用于管理会话和关闭引擎。详见[双工 Agent](../duplexagent/duplexagent.md)。
