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

默认会话和 `CheckpointerFactory::get_checkpointer(None)` 共用进程默认检查点。未配置后端时，内置内存提供者也使用同一实例。`default_inmemory()` 仍创建独立实例。释放时使用存储会话 ID。

`PersistenceCheckpointer` 的 `session_exists` 和 `release` 只匹配归属明确的完整会话 ID。释放 `foo` 会保留 `foo:child` 和无关的 KV 项。可唯一解析的旧键沿用原格式，无需迁移。

旧格式未转义冒号。例如，会话 `foo` 搭配实体 `child:agent:worker`，与会话 `foo:agent:child` 搭配实体 `worker`，会生成同一个 Agent 状态键。系统不会将这条旧记录计入任何会话，也不会自动恢复、覆盖或删除它。两组标识各自使用以 `@ojcp2|` 开头的版本化键，按 UTF-8 字节分别编码会话和实体 ID。旧版本无法读取这些新键。需要恢复歧义旧数据时，请先根据业务记录确认原始会话和实体，再通过对应存储接口重新保存。

`Session::take_stream_rx(&mut self)` 只能成功取出一次接收端。按轮托管流式执行的宿主应保留接收端，并在每轮开始时调用 `Session::begin_turn(inputs)`。调用方必须独占会话直至本轮结束，禁止并发启动或在回调中重入。如果宿主已在首轮调用 `pre_run`，则只补充本轮输入并保留宿主暂存的状态。配置检查点时，下一轮会清除前一托管轮次的本地状态，从已提交的检查点恢复并写入当前输入。成功后调用 `post_run().await`，失败只调用 `close_stream().await`。宿主应持续消费输出和结束帧。只运行一次时，仍可使用幂等的 `pre_run` 和 `post_run`。

```rust
use openjiuwen_core::session::{create_agent_session, OutputSchema, StreamMode};

fn use_session_type() {
    let _session = create_agent_session(None, None);
    let _ = StreamMode::Output;
    let _: Option<OutputSchema> = None;
}
```

`Config` 读取内建默认值，再叠加进程环境和线程局部 Workflow 变量；配置对象可以被克隆，但克隆的是快照。需要恢复上下文或任务状态时，应同时协调 Session checkpoint、ContextEngine 和 Controller 的生命周期。
