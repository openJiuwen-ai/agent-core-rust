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

未配置后端时，`Session::new`、`CheckpointerFactory::get_checkpointer(None)` 和内存提供者各自缓存独立实例。需要跨入口共享检查点时，请显式向会话传入同一个 `SharedCheckpointer`。

`Session::take_stream_rx(&mut self)` 只能成功取出一次接收端。按轮托管流式执行的宿主应保留接收端，并在每轮开始时调用 `Session::begin_turn(inputs)`。调用方必须独占会话直至本轮结束，禁止并发启动或在回调中重入。如果宿主已在首轮调用 `pre_run`，则只补充本轮输入并保留宿主暂存的状态。配置检查点时，下一轮会清除前一托管轮次的本地状态，从已提交的检查点恢复并写入当前输入。成功后调用 `post_run().await`，失败只调用 `close_stream().await`。宿主应持续消费输出和结束帧。只运行一次时，仍可使用幂等的 `pre_run` 和 `post_run`。

宿主应按顺序完成 `pre_run`、执行和 `post_run`，避免在同一会话上并发调用同一方法。准备与提交分别记录完成状态，成功后串行重复调用会跳过已完成的步骤，失败后可重试。手动调用 `close_stream` 或完成 `post_run` 后再次调用 `pre_run`，仍保留本地状态。显式调用 `begin_turn` 后按轮管理。托管轮次结束或关闭后，宿主可调用 `pre_run` 接管，配置检查点时会恢复上次已提交的状态。

创建后、开始写流前可调用 `Session::with_stream_options(close_stream_on_post_run, source_metadata)`。第一个参数默认 `true`，设为 `false` 后请由宿主负责结束流。来源字段覆盖输出载荷中的同名字段，非对象载荷存入 `value`。

```rust
use openjiuwen_core::session::{create_agent_session, OutputSchema, StreamMode};

fn use_session_type() {
    let _session = create_agent_session(None, None);
    let _ = StreamMode::Output;
    let _: Option<OutputSchema> = None;
}
```

`Config` 读取内建默认值，再叠加进程环境和线程局部 Workflow 变量；配置对象可以被克隆，但克隆的是快照。需要恢复上下文或任务状态时，应同时协调 Session checkpoint、ContextEngine 和 Controller 的生命周期。

## 持久化检查点的会话隔离

`PersistenceCheckpointer` 的 `session_exists`、`session_exists_sync` 和 `release` 会校验检查点命名空间与尾字段，只匹配直接属于目标 `session_id` 的检查点键。释放 `foo` 时会保留子会话（如 `foo:delegate:<agent>`）和共享 KV 中同前缀的普通业务键，键格式保持不变。
