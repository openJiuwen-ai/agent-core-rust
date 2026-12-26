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

`a2a_server` 同时启用 `duplex_agent`、`controller_agent`、Redis 存储和服务端传输依赖。`RustA2aExecutor` 和 `RunnerA2aAgentHandler` 通过 [Agent 注册表](../agents/agent_registry.md) 依次解析 Controller、ReAct 专用实例和通用 `BaseAgent` 工厂。请使用唯一 ID，避免被同名专用实例遮蔽。

使用 [DuplexReActAgent 的工厂](../duplexagent/duplexagent.md) 时，`contextId` 对应双工会话，空值回退到 `taskId`，两者都为空时创建新会话。流式文本按增量发送，最终完整内容覆盖增量，并写入 `Task.status.message`。取消指定 `taskId` 或关闭接收流只终止该输入。带 `reply_to` 的入站委派继续使用 `A2aIngressAdapter`。

将 `RustA2aExecutor::new(id)` 传给 `serve` 或 `serve_with_listener`。进程内可通过 `RunnerA2aAgentHandler` 调用 `A2aAgentHandler` 的 `invoke` 或 `stream`。`A2aRequestContext` 提供任务 ID、会话 ID、元数据和 HTTP 请求头。`RedisA2aTaskStore` 需要 Redis 后端，用于跨进程恢复任务。

本仓使用 `a2a-server-lf 0.5.3`。该版本校验 `A2A-Version`，直连 v1 服务时请求需发送 `A2A-Version: 1.0`。它还要求 `TaskStore` 实现原子 `begin_cancel`，Redis 实现通过 `RedisBackend::compare_and_set` 完成状态转换。自定义 `RedisBackend` 实现需要提供原子比较并写入操作。

自定义 `DefaultRequestHandler` 时，可用 `append_aware_executor` 包装 `AgentExecutor`，使新 artifact 的首次追加事件按 SDK 语义创建 artifact。

## 兼容性说明

- A2A 根下的 `common` 是 crate 内实现细节；公共转换入口使用 `a2a::transformer`。
- A2A client/server 的 wire 依赖分别由 `a2a_client`、`a2a_server` 控制，关闭对应 feature 时不要导入具体 LF 实现。
- JSON 是跨 FFI 的边界格式；事件 payload 保留远端原始 JSON，业务代码应按事件种类处理而不是假设固定字段集合。
