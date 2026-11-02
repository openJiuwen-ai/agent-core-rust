# openjiuwen_core::session

[模块总览](../session.README.md)

源码：`crates/core/src/session/`。Session 保存 Agent、Workflow 或 Team 的配置、状态、检查点引用和输出流。

## 公开 API

| API | 用途 |
| --- | --- |
| `Session` | 普通 Agent/Workflow 会话；`create_agent_session`、`create_workflow_session` 为构造入口 |
| `TeamSession` | 多 Agent 团队会话；`create_agent_team_session` 为构造入口 |
| `OutputSchema`、`TraceSchema`、`StreamMode` | 输出、追踪和流模式 |
| `Config`、`AgentConfigMeta` | 环境变量、Agent 元数据、回调元数据和 Workflow 配置 |
| `AgentCard`、`AgentSession`、`AgentSessionApi` | Agent 会话身份及共享 API |
| `TaskScopedAgentSessionApi` | 将任务状态隔离在父会话内的 API |
| `AgentInterrupt` | `interact` 等交互操作的中断返回值 |
| `SessionApi`、`SessionRef` | 通用会话能力和共享引用 |
| `SessionStreamRefRegistry` | 会话流引用注册表 |

检查点接口已迁移到 `openjiuwen_core::store::checkpoint`，不再从 `session` 根导出。

## 会话和输出

`Session` 的 id 是上下文、Store 和流注册的关联键。调用方应在跨多个异步任务共享 Session 时使用 `SessionRef` 或 API trait，避免把 `&mut Session` 跨 `.await` 持有。输出通过 `OutputSchema`/`TraceSchema` 写入流，消费者必须处理关闭、错误和取消。

```rust
use openjiuwen_core::session::{create_agent_session, OutputSchema, StreamMode};

fn use_session_type() {
    let _session = create_agent_session(None, None);
    let _ = StreamMode::Output;
    let _: Option<OutputSchema> = None;
}
```

`Config` 读取内建默认值，再叠加进程环境和线程局部 Workflow 变量；配置对象可以被克隆，但克隆的是快照。需要恢复上下文或任务状态时，应同时协调 Session checkpoint、ContextEngine 和 Controller 的生命周期。
