# openjiuwen_core::a2a

[模块总览](../a2a.README.md)

源码：`crates/core/src/a2a/`。该模块实现 A2A v1 的 JSON-RPC、SSE 事件和 Agent Card 转换。

## 公开面

| 路径 | 主要 API | 条件 |
| --- | --- | --- |
| `openjiuwen_core::a2a::client` | `A2aClientConfig`、`A2aEvent`、`A2aEventStream`、`A2aClient`、`build_client`、`LfA2aClient`、`DEFAULT_TIMEOUT`、`NO_TIMEOUT` | 类型面始终存在；真实 LF wire client 需 `a2a_client` |
| `openjiuwen_core::a2a::server` | `A2aAgentHandler`、`A2aRequestContext`、`RustA2aExecutor`、`RedisA2aTaskStore`、`serve` 和 JSON-RPC transport | `a2a_server` |
| `openjiuwen_core::a2a::transformer` | `build_send_message_request`、`collect_final_text`、消息和响应转换函数 | 始终存在 |

## 客户端 API

`A2aClientConfig::new(endpoint)` 创建默认配置：开启 streaming、校验 TLS，不附加认证头。需要传递自定义 CA、认证头或本地 Agent Card 时，直接设置公开字段。`A2aClient` 提供：

- `send_streaming(request, timeout)`：返回 `A2aEventStream`；事件包括 `Task`、`Message`、`StatusUpdate` 和 `ArtifactUpdate`。
- `send_message(request, timeout)`：等待完成并合并最终文本，过滤中间 `_chunk` artifact。
- `get_task`、`cancel_task`：读取或取消远端任务。
- `destroy`：释放 transport；调用方应在会话和 stream 结束后调用。

启用 `a2a_client` 后，`build_client(A2aClientConfig)` 返回 LF SDK 实现 `LfA2aClient`。`timeout` 使用秒；`NO_TIMEOUT` 表示不设置超时。

```rust
use openjiuwen_core::a2a::client::{A2aClient, A2aClientConfig, A2aEvent};

fn inspect(config: A2aClientConfig, event: A2aEvent) {
    let _endpoint = config.endpoint;
    match event {
        A2aEvent::Task { task } => println!("task={task}"),
        A2aEvent::Message { message } => println!("message={message}"),
        A2aEvent::StatusUpdate { event } | A2aEvent::ArtifactUpdate { event } => {
            println!("event={event}")
        }
    }
}
```

## 服务端 API

`a2a_server` 同时启用 `duplex_agent`、`controller_agent`、Redis 存储和服务端传输依赖。服务端通过 [`agents::agent_registry`](../agents/agent_registry.md) 解析普通 Controller 和 ReAct 智能体。双工会话的入站委派使用 [`A2aIngressAdapter`](../duplexagent/duplexagent.md)。

启用 `a2a_server` 后，可将 `A2aAgentHandler` 或 `RustA2aExecutor` 接入 `serve`。`A2aRequestContext` 提供 task id、session id、metadata 和 HTTP headers；`RedisA2aTaskStore` 需要 Redis 后端，用于跨进程恢复任务。服务端依赖 axum 和 A2A LF SDK，部署时应同时检查监听地址、TLS 终止层和任务存储的生命周期。

本仓使用 `a2a-server-lf 0.5.3`。该版本校验 `A2A-Version`，直连 v1 服务时请求需发送 `A2A-Version: 1.0`。它还要求 `TaskStore` 实现原子 `begin_cancel`，Redis 实现通过 `RedisBackend::compare_and_set` 完成状态转换。自定义 `RedisBackend` 实现需要提供原子比较并写入操作。

自定义 `DefaultRequestHandler` 时，可用 `append_aware_executor` 包装 `AgentExecutor`，使新 artifact 的首次追加事件按 SDK 语义创建 artifact。

## 兼容性说明

- A2A 根下的 `common` 是 crate 内实现细节；公共转换入口使用 `a2a::transformer`。
- A2A client/server 的 wire 依赖分别由 `a2a_client`、`a2a_server` 控制，关闭对应 feature 时不要导入具体 LF 实现。
- JSON 是跨 FFI 的边界格式；事件 payload 保留远端原始 JSON，业务代码应按事件种类处理而不是假设固定字段集合。
