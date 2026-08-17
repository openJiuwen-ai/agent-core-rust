# 构建 ControllerAgent

`ControllerAgent` 是 `Controller` 的 Agent 外壳，适合将输入转换为事件，再由事件处理器、任务管理器、任务调度器和任务执行器协作完成任务。与直接使用 `ReActAgent` 不同，ControllerAgent 本身不负责 Prompt Builder 或模型调用；模型和工具通常由注册的 `TaskExecutor` 完成。

![Rust 原生 ControllerAgent 执行流程](../../../images/controller-agent.svg)

图示中的事件处理、任务状态、调度和执行是四个独立阶段。执行器产生的完成、交互或失败事件会沿事件队列回到 Controller，而不是绕过任务状态直接返回。

## 应用设计流程

ControllerAgent 适合“输入先变成事件，再由任务系统异步推进”的场景。推荐按以下顺序设计：

1. 用 `AgentCard` 和 `ControllerConfig` 描述 Agent 与并发策略。
2. 在 `EventHandler` 中把用户输入映射为业务任务类型。
3. 为每个 `task_type` 注册 `TaskExecutor`，负责模型、工具或业务代码的实际执行。
4. 通过 `invoke` 获取批量结果，或通过 Controller 流接口持续消费任务帧。

与 ReActAgent 的区别是：Controller 关注任务生命周期和事件编排，具体的模型推理应放在执行器中。

典型结构如下：

```text
ControllerAgent
    └── Controller
        ├── EventQueue
        ├── AsyncTaskManager
        ├── TaskScheduler
        ├── EventHandler
        └── TaskExecutor（按 task_type 注册）
```

## 构造 ControllerAgent

最小构造只需要 `AgentCard` 和 `ControllerConfig`：

```rust
use openjiuwen_core::controller::config::ControllerConfig;
use openjiuwen_core::single_agent::agent_card::AgentCard;
use openjiuwen_core::single_agent::base::BaseAgent;
use openjiuwen_core::single_agent::controller_agent::ControllerAgent;

let card = AgentCard::new(
    "controller-agent",
    "Controller Agent",
    "由 Controller 调度任务",
);
let mut controller_config = ControllerConfig::default();
controller_config.max_concurrent_tasks = 4;
controller_config.enable_task_persistence = true;

let agent = ControllerAgent::new(card, controller_config);
```

如果应用已有自定义能力管理器或上下文引擎，可使用 `ControllerAgent::with_components(card, config, ability_manager, context_engine)` 注入它们。

### ControllerConfig 常用字段

| 字段 | 说明 |
| --- | --- |
| `max_concurrent_tasks` | 最大并发任务数，0 表示不限制 |
| `schedule_interval` | 调度轮询间隔，必须不小于 0.1 秒 |
| `task_timeout` | 任务超时时间；设置时必须不小于 600 秒 |
| `event_queue_size` | 事件队列容量 |
| `event_timeout` | 事件处理超时时间，必须不小于 100 秒 |
| `enable_task_persistence` | 是否将任务管理器状态写入 Session |
| `enable_intent_recognition` | 是否启用意图识别处理器 |

修改后可调用 `controller_config.validate()?` 提前检查配置。

## 实现 EventHandler

事件处理器负责响应输入、交互、任务完成、任务失败和后续输入。下面是一个将普通输入转换为默认任务的简化处理器：

```rust
use async_trait::async_trait;
use openjiuwen_core::controller::modules::event_handler::{
    EventHandler, EventHandlerInput,
};

struct MyEventHandler;

#[async_trait]
impl EventHandler for MyEventHandler {
    async fn handle_input(&self, input: EventHandlerInput) -> Option<serde_json::Value> {
        println!("收到输入事件：{}", input.session_id);
        None
    }

    async fn handle_task_interaction(&self, _input: EventHandlerInput)
        -> Option<serde_json::Value> { None }

    async fn handle_task_completion(&self, _input: EventHandlerInput)
        -> Option<serde_json::Value> { None }

    async fn handle_task_failed(&self, _input: EventHandlerInput)
        -> Option<serde_json::Value> { None }

    async fn handle_follow_up(&self, _input: EventHandlerInput)
        -> Option<serde_json::Value> { None }
}
```

注册处理器：

```rust
use std::sync::Arc;

agent.set_event_handler(Arc::new(MyEventHandler)).await;
```

## 注册 TaskExecutor

Controller 根据任务的 `task_type` 从注册表取得执行器。执行器必须实现 `TaskExecutor` trait：

```rust
use async_trait::async_trait;
use futures::Stream;
use std::pin::Pin;

use openjiuwen_core::controller::modules::task_executor::{
    CancelCheckResult, PauseCheckResult, TaskExecutor,
};
use openjiuwen_core::controller::schema::controller_output::{
    ControllerOutputChunk, ControllerOutputPayload,
};
use openjiuwen_core::controller::schema::data_frame::DataFrame;
use openjiuwen_core::session::session::Session;

struct EchoExecutor;

#[async_trait]
impl TaskExecutor for EchoExecutor {
    async fn execute_ability(
        &self,
        _task_id: &str,
        _session: &mut Session,
    ) -> Pin<Box<dyn Stream<Item = ControllerOutputChunk> + Send>> {
        let chunk = ControllerOutputChunk::new(
            0,
            ControllerOutputPayload::task_completion(vec![
                DataFrame::text("任务已完成"),
            ]),
        );
        Box::pin(futures::stream::iter(vec![chunk]))
    }

    async fn can_pause(&self, _task_id: &str, _session_id: &str)
        -> PauseCheckResult {
        PauseCheckResult::new(false, "示例执行器不支持暂停")
    }

    async fn pause(&self, _task_id: &str, _session_id: &str) -> bool { false }

    async fn can_cancel(&self, _task_id: &str, _session_id: &str)
        -> CancelCheckResult {
        CancelCheckResult::new(true, "可以取消")
    }

    async fn cancel(&self, _task_id: &str, _session_id: &str) -> bool { true }
}
```

注册时，Builder 会收到 `TaskExecutorDependencies`，可使用其中的配置、能力管理器、上下文引擎、任务管理器和事件队列：

```rust
use openjiuwen_core::controller::modules::task_executor::TaskExecutorDependencies;

agent.add_task_executor(
    "react",
    Box::new(|_deps: TaskExecutorDependencies| {
        Box::new(EchoExecutor)
    }),
).await;
```

当前 Rust `Controller::stream` 默认提交的任务类型是 `react`。如果自定义事件处理器创建了其他类型的任务，需要使用相同的字符串注册对应执行器。

### 使用内置 ReActTaskExecutor

如果希望 Controller 负责调度、ReActAgent 负责实际模型调用，可以使用 `ReactTaskExecutor`。它会从任务输入中取出查询，创建临时 `ReActAgent` 执行 ReAct 循环，再将最终文本封装为 Controller 输出：

```rust
use std::sync::Arc;
use openjiuwen_core::controller::modules::{
    ReactTaskExecutor, TaskExecutorDependencies,
};
use openjiuwen_core::single_agent::base::BaseAgent;
use openjiuwen_core::single_agent::react_agent_config::ReActAgentConfig;

let react_config = {
    let mut c = ReActAgentConfig::new();
    c.configure_model_client(
        "OpenAI",
        &std::env::var("API_KEY")?,
        &std::env::var("API_BASE")?,
        &std::env::var("MODEL_NAME")?,
        true,
    );
    c
};
let task_card = agent.card().clone();
let task_config = react_config.clone();
agent.add_task_executor(
    "react",
    Box::new(move |deps: TaskExecutorDependencies| {
        Box::new(ReactTaskExecutor::new(
            task_card.clone(),
            task_config.clone(),
            deps.task_manager,
        ))
    }),
).await;
```

## 运行 ControllerAgent

`BaseAgent::invoke` 会把 `query` 转为文本输入事件，把其他 JSON 输入转为 JSON 事件，并自动创建 Session：

```rust
use openjiuwen_core::single_agent::base::BaseAgent;
use serde_json::json;

let result = agent
    .invoke(json!({
        "query": "执行一个示例任务",
        "conversation_id": "controller-demo-001"
    }), None)
    .await?;

println!("Controller 输出：{}", serde_json::to_string_pretty(&result)?);
```

需要复用会话时，可以先创建 `Session`，再作为第二个参数传入 `invoke`。Controller 会依据 Session 中的任务状态恢复任务管理器状态（需打开 `enable_task_persistence`）。

## 直接使用 Controller 流接口

Controller 的原生流式接口返回 `(Vec<ControllerOutputChunk>, Session)`，比 `BaseAgent::stream` 更适合 Controller 场景：

```rust
use openjiuwen_core::controller::schema::event::InputEvent;
use openjiuwen_core::session::session::create_agent_session;

let session = create_agent_session(
    Some("controller-stream-001"),
    Some(agent.card().id()),
);
let (chunks, _session) = agent
    .controller()
    .stream(InputEvent::from_text("流式执行任务"), session)
    .await?;

for chunk in chunks {
    println!("{}", serde_json::to_string(&chunk)?);
}
```

`ControllerAgent` 的 `BaseAgent::stream` 为 trait 兼容保留，实际 Controller 流式调用应使用 `agent.controller().stream(...)`。任务执行器通过 `ControllerOutputPayload::task_completion`、`task_interaction` 或 `task_failed` 产生结构化帧。

## 生命周期和限制

- `ControllerAgent::new` 创建的 Controller 会在第一次调用时自动启动；也可以直接调用 `agent.controller().start().await` 和 `stop().await` 管理生命周期。
- `ControllerAgent` 的 `ability_manager()` 和 `prompt_builder()` trait 访问器是兼容性占位，实际能力管理器应通过 `agent.controller().ability_manager()` 获取。
- Controller 默认没有业务事件处理器和任务执行器；若未注册相应组件，调用会返回运行时错误。
- 配置变更使用 `agent.apply_config(json_value).await`，会把配置传播到任务管理器、事件队列和调度器。
- `release_session` 会取消事件订阅并调用 `Runner::release` 清理会话资源。
