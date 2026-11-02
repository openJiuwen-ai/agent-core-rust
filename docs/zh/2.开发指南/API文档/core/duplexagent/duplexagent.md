# openjiuwen_core::duplexagent

[模块总览](../duplexagent.README.md)

源码：`crates/core/src/duplexagent/`。整个模块由 `duplex_agent` feature 门控，适用于用户可继续输入、并行任务、Host/Worker 委托和后台完成事件。

## 公开入口

| 分组 | 主要类型 |
| --- | --- |
| Agent / Controller | `DuplexReActAgent`、`DuplexController`、`DuplexControllerConfig`、`DuplexHostAgent` |
| ReAct runtime | `ReactRuntimeConfig`、`ReactRuntime` 及 ReAct loop 类型 |
| Ability | `DuplexAbilityManager` 及双工 Tool 能力类型 |
| Matcher | `TaskMatcher`、`MatchContext`、`MatchResult`、协调器类型 |
| Stream | `AgentStreamEvent`、`AgentStreamEventType`、`AgentStreamEventEmitter` |
| Async task | `McpAsyncTaskProgressPayload`、`McpAsyncTaskResultSink` 及进度/结果接口 |
| Schema / UA | 双工事件、轮次、会话 UA 原子性和委托数据类型 |

具体类型按子模块归类为 `duplexagent::base`、`react`、`matcher`、`stream`、`async_tasks`、`schema`、`ua` 等；这些子模块是公开可达的，但字段和 trait 以当前 Rustdoc 为准。

`duplexagent::agent_registry` 仅保存 Duplex Agent，提供 `register_duplex_react_agent`、`get_duplex_react_agent`、`list_duplex_react_agents`、`take_duplex_react_agent` 和 `remove_duplex_react_agent`。注册接收 `id: &str` 和 `Arc<DuplexReActAgent>`，同 id 会替换；查询/移除并取回返回 `Option<Arc<DuplexReActAgent>>`，列表返回共享句柄的 `Vec`，删除返回是否存在。移除不使已克隆的句柄失效。ReAct / Controller 注册函数位于 [`agents::agent_registry`](../agents/agent_registry.md)。

## 使用约束

- `DuplexReActAgent` 的 stream 通常需要 `Arc<Self>` 或 Controller 入口；调用方必须持续消费 stream，才能接收后台事件。
- `DuplexControllerConfig` 的并行协调、同会话查询和 UA 原子性选项共同决定消息提交顺序，修改时应保持 Session 生命周期一致。
- `RailRole`、`WorkerBgHistoryMode` 等角色配置只影响双工编排；远程委托还需要 `remote_agent_access` 和对应 A2A/MQ feature。
- 该模块依赖 `react_agent`、`controller`、`tools-mcp` 和 `a2a_client`，启用 `duplex_agent` 时 Cargo 会带入这些闭包。

```rust
fn accepts_config(config: openjiuwen_core::duplexagent::react::ReactRuntimeConfig) {
    let _ = config;
}
```

当前原生 Rust API 提供双工核心类型和流事件；完整 Host/Worker 部署、设备端传输和 FFI 桥接仍需按目标 crate 的 feature 与运行环境配置。
