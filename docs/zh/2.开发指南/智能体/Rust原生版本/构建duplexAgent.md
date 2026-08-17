# 构建 DuplexAgent

Duplex Agent（双工 Agent）面向需要“用户持续输入 + Agent 持续执行”的场景。它在 ReAct 循环外增加了 Controller、任务路由、并行协调、会话 User/Assistant 原子提交、后台委派和细粒度流式事件能力。

![Rust 原生 DuplexAgent 执行流程](../../../images/duplex-agent.svg)

图示将持续会话入口、Matcher 路由、并行任务执行和流式反馈放在同一条链路中；底部回路表示新查询或任务进度会持续回到 Controller。

## 应用设计流程

DuplexAgent 适合用户持续输入、前后台任务并行以及远程委派场景。一次请求通常经过：

1. `DuplexController` 接收用户输入或外部事件。
2. Matcher 判断任务类型和目标执行路径。
3. 前台 ReAct、后台任务或远程 Agent 并行执行。
4. 结果、进度和新查询通过同一个 Session 流回到 Controller。

如果只需要一次模型调用和工具循环，优先使用 ReActAgent；只有需要持续会话、并行协调或委派语义时才引入 DuplexAgent。

Rust 核心的主要实现是 `DuplexReActAgent`，它由以下对象组成：

```text
DuplexReActAgent
├── DuplexController       # 任务、事件和会话流
├── ReactLoop              # 模型调用与 ReAct 工具循环
├── DuplexAbilityManager   # 工具、Agent 和 MCP 能力
└── AgentCallbackManager   # Rail 与回调
```

## 构建运行配置

### ReActAgentConfig

先配置模型和基础 ReAct 参数。`ReactRuntimeConfig` 会持有这份配置：

```rust
use openjiuwen_core::single_agent::react_agent_config::ReActAgentConfig;
use std::env;

let mut react_config = ReActAgentConfig::new();
react_config
    .configure_model_client(
        "OpenAI",
        &env::var("API_KEY")?,
        &env::var("API_BASE")?,
        &env::var("MODEL_NAME")?,
        true,
    )
    .configure_max_iterations(8);
```

### ReactRuntimeConfig

运行配置至少需要 `react_config` 和系统提示词：

```rust
use openjiuwen_core::duplexagent::react::ReactRuntimeConfig;

let runtime_config = ReactRuntimeConfig::builder()
    .agent_id("duplex-demo")
    .react_config(react_config)
    .system_prompt(
        "你是一个可以处理多个并行任务的助手。需要时调用工具或委派任务。",
    )
    .llm_streaming(true)
    .build();
```

`ReactRuntimeConfig` 还可以配置：

- `context_processors`：上下文处理器列表；
- `history_messages`：测试或冷启动时注入的历史消息；
- `session_history_loader`：按 Agent ID 和 Session ID 加载历史；
- `background_completion_system_prompt`：后台任务完成通知的系统提示；
- `background_completion_policy`：后台结果的投递策略；
- `llm_streaming`：是否优先使用模型流式接口。

## 创建 DuplexReActAgent

`DuplexReActAgent::new` 是异步构造函数，成功后返回 `Arc<DuplexReActAgent>`。第三个参数是可选的 `ContextEngineConfig`：

```rust
use openjiuwen_core::duplexagent::react::DuplexReActAgent;
use openjiuwen_core::single_agent::base::BaseAgent;
use openjiuwen_core::single_agent::agent_card::AgentCard;

let card = AgentCard::new(
    "duplex-demo",
    "Duplex Demo Agent",
    "支持并行任务和持续会话",
);

let agent = DuplexReActAgent::new(card, runtime_config, None).await?;
```

构造过程会创建 Controller、ReactLoop、能力管理器和路由处理器，并完成内部反向引用 wiring。不要在构造完成前调用 `controller()` 或启动流。

## 配置 DuplexController

`DuplexControllerConfig` 通过组合持有基础 `ControllerConfig`，并增加双工特有开关：

```rust
use openjiuwen_core::duplexagent::base::{
    DuplexControllerConfig, RailRole, WorkerBgHistoryMode,
};
use serde_json::json;

let mut duplex_config = DuplexControllerConfig::default();
duplex_config.set_enable_parallel_coordination(true);
duplex_config.set_allow_parallel_session_queries(true);
duplex_config.set_enable_session_ua_atomicity(true);
duplex_config.set_enable_in_flight_delegation_placeholder(true);
duplex_config.set_enable_background_completion_event(true);
duplex_config.set_rail_role(RailRole::Host);
duplex_config.set_worker_bg_history_mode(WorkerBgHistoryMode::Isolated);

// configure_shared 接收扁平的 snake_case 属性；base ControllerConfig
// 的字段也直接放在同一层，而不是嵌套在 `base` 对象中。
agent.configure_shared(json!({
    "enable_parallel_coordination": duplex_config.enable_parallel_coordination,
    "allow_parallel_session_queries": duplex_config.allow_parallel_session_queries,
    "enable_session_ua_atomicity": duplex_config.enable_session_ua_atomicity,
    "enable_in_flight_delegation_placeholder": duplex_config.enable_in_flight_delegation_placeholder,
    "enable_background_completion_event": duplex_config.enable_background_completion_event,
    "rail_role": duplex_config.rail_role,
    "worker_bg_history_mode": duplex_config.worker_bg_history_mode,
})).await?;
```

常用字段：

| 字段 | 作用 |
| --- | --- |
| `enable_parallel_coordination` | 是否启用 Matcher 并行协调 |
| `enable_immediate_matcher_tool_dispatch` | Matcher 命中后是否立即分派工具 |
| `allow_parallel_session_queries` | 同一会话是否允许并行查询 |
| `enable_session_ua_atomicity` | User/Assistant 是否按轮次原子提交 |
| `enable_in_flight_delegation_placeholder` | 在途委派是否写入合成占位消息 |
| `enable_background_completion_event` | 后台委派完成时是否发送新输入事件 |
| `rail_role` | `None`、`Host` 或 `Worker` |
| `worker_bg_history_mode` | Worker 后台任务可见的历史范围 |

`RailRole` 主要用于描述委派角色。原生 Rust Core 会保存并应用配置；具体 Host/Worker 委派 Rail 是否可用，还取决于应用是否注册对应的 Tool、A2A Remote Agent 或 MCP 能力。

## 注册工具和 Rail

Duplex Agent 的能力管理器支持工具卡和工具实例。线程安全场景可使用共享入口：

```rust
use openjiuwen_core::foundation::tool::ToolCard;
use serde_json::json;

let search_card = ToolCard::new(
    "search",
    "search",
    "搜索知识库",
).with_params(json!({
    "type": "object",
    "properties": {"query": {"type": "string"}},
    "required": ["query"]
}));

agent.add_tool_shared(search_card).await?;
```

`register_rail_shared` 可以在线程安全的 `Arc` Agent 上注册 Rail；Rail 的生命周期钩子会被调用。Rail 提供的工具应在注册前确认其执行实例已能从资源管理器或能力管理器解析。

## 非流式调用

Duplex Agent 的非流式入口需要调用方提供 `Session`：

```rust
use openjiuwen_core::session::session::create_agent_session;
use serde_json::json;

let session = create_agent_session(
    Some("duplex-conversation-001"),
    Some(agent.card().id()),
);

let output = agent
    .invoke_controller(
        json!({"query": "安排一个北京周末行程"}),
        &session,
    )
    .await?;

println!("{}", serde_json::to_string_pretty(&output)?);
```

`invoke_controller` 返回 `ControllerOutput`，其中包含任务完成、交互或失败的结构化输出。需要使用 `BaseAgent` 统一接口时，`invoke` 也可用，但它同样要求传入 `Some(session)`；没有 Session 会返回 `AGENT_CONTROLLER_RUNTIME_ERROR`。

## 流式调用

推荐使用 `stream_via_controller`，它接收 `&Session` 并返回可异步读取的 `ParallelControllerStream`：

```rust
use openjiuwen_core::session::stream::StreamMode;
use serde_json::json;
use std::sync::Arc;

let session = create_agent_session(
    Some("duplex-stream-001"),
    Some(agent.card().id()),
);
let mut stream = agent
    .stream_via_controller(
        json!({"query": "查询三个城市的天气并比较"}),
        &session,
        Some(vec![StreamMode::Output]),
    )
    .await?;

while let Some(chunk) = stream.next().await? {
    println!("{}", serde_json::to_string(&chunk)?);
}
```

流模式可以选择 `StreamMode::Output`、Agent 事件等模式。远程 A2A 场景建议只暴露输出模式，避免将内部 Agent 事件泄露到远程协议的 artifact 中。

## 任务级 Session 与 stream

当需要调用 `stream`（`self: &Arc<Self>`）时，需要创建任务级 Session。任务级 Session 使用 `session::agent_session::AgentCard`，与单 Agent 的 `AgentCard` 是两个不同类型：

```rust
use openjiuwen_core::session::agent_session::{
    AgentCard as SessionAgentCard, TaskScopedAgentSessionApi,
};
use std::collections::HashMap;

let envs = HashMap::new();
let task_session = std::sync::Arc::new(TaskScopedAgentSessionApi::new(
    Some("duplex-stream-002"),
    Some(&envs),
    SessionAgentCard::Base(agent.card().base.clone()),
    Some(vec![StreamMode::Output]),
));
let mut stream = agent
    .stream(
        serde_json::json!({"query": "继续处理上一个任务"}),
        task_session,
        Some(vec![StreamMode::Output]),
    )
    .await?;

while let Some(chunk) = stream.next().await? {
    println!("{}", serde_json::to_string(&chunk)?);
}
```

## Host/Worker 委派场景

### Host

Host 负责接收用户问题，并将任务委派给远程 Agent、A2A Agent 或 MCP 工具。配置通常包括：

```rust
let mut host_config = DuplexControllerConfig::default();
host_config.set_rail_role(RailRole::Host);
host_config.set_enable_parallel_coordination(true);
host_config.set_allow_parallel_session_queries(true);
host_agent
    .configure_shared(serde_json::json!({
        "rail_role": host_config.rail_role,
        "enable_parallel_coordination": host_config.enable_parallel_coordination,
        "allow_parallel_session_queries": host_config.allow_parallel_session_queries,
    })).await?;
```

Host 还需要把远程 Agent 的 `AgentCard` 或 MCP 工具卡加入能力管理器，模型才有机会选择委派目标。

### Worker

Worker 处理 Host 委派的具体任务，通常隔离后台历史，并开启 User/Assistant 原子提交：

```rust
let mut worker_config = DuplexControllerConfig::default();
worker_config.set_rail_role(RailRole::Worker);
worker_config.set_worker_bg_history_mode(WorkerBgHistoryMode::Isolated);
worker_config.set_enable_session_ua_atomicity(true);
worker_agent
    .configure_shared(serde_json::json!({
        "rail_role": worker_config.rail_role,
        "worker_bg_history_mode": worker_config.worker_bg_history_mode,
        "enable_session_ua_atomicity": worker_config.enable_session_ua_atomicity,
    })).await?;
```

A2A Client/Server 的完整接口请参阅 API 文档；Duplex Agent 本身只负责本地任务路由和流式运行，远程发现、连接和服务发布仍需额外配置 A2A 扩展。

## 资源释放

一个会话结束后应释放会话状态：

```rust
agent.release_session("duplex-conversation-001").await;
```

应用关闭时还应停止远程 Client、MCP Client、A2A Server 和 Runner。`DuplexReActAgent` 内部持有 `Arc`、Controller 和后台任务；不要在任务仍运行时强制丢弃最后一个 Agent 引用。

## 常见问题

- **没有输出**：确认传入了 `Session`，并且流模式包含 `StreamMode::Output`。
- **工具未被模型看到**：确认调用了 `add_tool_shared` 或注册 Rail 时工具卡已经加入能力管理器。
- **任务类型找不到**：确认 Matcher 或事件处理器创建的 `task_type` 已注册对应执行器。
- **远程任务历史污染当前会话**：Worker 设置 `WorkerBgHistoryMode::Isolated`，并按需要启用 UA 原子性。
- **把内部事件发给了远程客户端**：A2A 场景只传递 `StreamMode::Output`，不要默认打开 Agent 事件流。
