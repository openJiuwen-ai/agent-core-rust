# OpenJiuwen Rust API 文档

本文面向直接依赖 `openjiuwen-core` 的 Rust 应用。文中的路径均为 Rust 模块路径，接口以当前仓库的公开项为准。示例默认使用 Rust 1.86、Tokio 异步运行时和 `serde_json`。

> 完整的外部接口 / 数据结构索引见 [OpenJiuwen Rust API 对外接口完整索引](<OpenJiuwen Rust API 对外接口完整索引.md>)（由 `docs/api` 的 84 条外部条目整理，源码位置按当前代码对齐）。

依赖示例：

```toml
[dependencies]
openjiuwen-core = { path = "../../../../crates/core" }
tokio = { version = "1", features = ["full"] }
serde_json = "1"
futures = "0.3"
async-trait = "0.1"
```

## 1. 对外接口

### 1.1 功能接口

#### 1.1.1 核心模块

核心接口覆盖 Agent 的装配、运行、模型调用、上下文管理、任务调度和基础能力。一般应用从 `Runner`、`ReActAgent`、`Model`、`Tool` 和 `Session` 开始使用；需要自定义运行时行为时，再实现 `BaseAgent`、`BaseModelClient`、`TaskExecutor` 或 `AgentRail` 等 trait。

| 模块 | 类别 | Rust 路径 | 说明 |
| --- | --- | --- | --- |
| Runner | 运行入口 | `openjiuwen_core::runner::runner::Runner` | 全局运行入口，管理生命周期、资源和 Agent 调用。 |
| Runner | Agent 引用 | `openjiuwen_core::runner::runner::AgentRef` | 以注册 id 或 `Box<dyn BaseAgent>` 实例指定待运行 Agent。 |
| Runner | 资源管理 | `openjiuwen_core::runner::resource::ResourceMgr` | 注册与查询 Agent、Tool、Model、Prompt、MCP Server 等资源。 |
| Runner | Agent 工厂 | `openjiuwen_core::runner::resource::AgentFactory` | 创建 `Box<dyn BaseAgent>` 的线程安全工厂函数。 |
| SingleAgent | Agent 抽象 | `openjiuwen_core::single_agent::base::BaseAgent` | Agent 的配置、调用、流式调用和资源释放契约。 |
| SingleAgent | ReAct Agent | `openjiuwen_core::single_agent::react_agent::ReActAgent` | 内置 ReAct Agent 实现。 |
| SingleAgent | 能力管理 | `openjiuwen_core::single_agent::ability::{AbilityManager, BaseAbilityManager}` | 注册和解析 Tool、Agent 等可执行能力。 |
| LLM | 模型入口 | `openjiuwen_core::foundation::llm::Model` | 统一的同步结果、流式结果及多媒体生成入口。 |
| LLM | 模型客户端 | `openjiuwen_core::foundation::llm::{BaseModelClient, ModelClientFactory}` | 自定义模型 Provider 及其创建工厂。 |
| ContextEngine | 上下文引擎 | `openjiuwen_core::context_engine::engine::ContextEngine` | 创建、恢复、保存和清理模型上下文。 |
| ContextEngine | 模型上下文 | `openjiuwen_core::context_engine::context::ModelContext` | 管理消息、Tool 信息、处理器及上下文窗口。 |
| ContextEngine | 上下文处理器 | `openjiuwen_core::context_engine::processor::base::ContextProcessor` | 自定义压缩、卸载等上下文处理策略。 |
| Session | 会话 | `openjiuwen_core::session::session::Session` | 保存会话配置、状态、检查点和输出流。 |
| Session | Agent 会话 | `openjiuwen_core::session::agent_session::{AgentSessionApi, TaskScopedAgentSessionApi}` | Controller 与 Duplex 场景使用的共享会话接口。 |
| Controller | 任务执行 | `openjiuwen_core::controller::modules::task_executor::TaskExecutor` | 自定义任务执行、暂停和取消行为。 |
| Controller | 事件处理 | `openjiuwen_core::controller::modules::event_handler::EventHandler` | 处理输入、任务交互、完成、失败和追问事件。 |
| Controller | 任务管理 | `openjiuwen_core::controller::modules::task_manager::AsyncTaskManager` | 并发安全的任务增删改查和状态持久化。 |
| Controller | 任务调度 | `openjiuwen_core::controller::modules::task_scheduler::TaskScheduler` | 调度已提交任务并输出执行流。 |
| Tool | Tool 抽象 | `openjiuwen_core::foundation::tool::Tool` | Tool 元数据、普通调用和流式调用契约。 |
| Tool | 本地函数 | `openjiuwen_core::foundation::tool::LocalFunction` | 将 Rust 闭包包装为 Tool。 |
| MCP | MCP 客户端 | `openjiuwen_core::foundation::tool::mcp::McpClient` | MCP 连接、Tool 枚举、调用和资源访问契约。 |
| MCP | MCP 工厂 | `openjiuwen_core::foundation::tool::mcp::{build_client, create_client}` | 根据服务配置创建 MCP 客户端。 |
| AgentRail | Agent 回调 | `openjiuwen_core::single_agent::rail::AgentRail` | 在 Agent、模型和 Tool 生命周期节点插入回调。 |
| Logging | 日志 | `openjiuwen_core::logging` | 初始化日志并提供框架日志能力。 |
| Common | 异常 | `openjiuwen_core::common::exception::{BaseError, StatusCode}` | 统一错误类型和状态码。 |

#### 1.1.2 扩展模块

扩展接口用于双工任务编排、远程 Agent 协作和协议接入。Duplex Agent 适合需要并行任务、打断、后台完成或 Host/Worker 委派的场景；A2A 同时提供客户端和服务端原生实现。

| 模块 | 类别 | Rust 路径 | 说明 |
| --- | --- | --- | --- |
| DuplexAgent | 双工 Agent | `openjiuwen_core::duplexagent::react::DuplexReActAgent` | 组合 Duplex Controller、ReAct Loop 和 Duplex Ability Manager。 |
| DuplexAgent | 运行配置 | `openjiuwen_core::duplexagent::react::ReactRuntimeConfig` | 配置模型、Prompt、上下文处理器、历史消息和流式模式。 |
| DuplexAgent | Controller | `openjiuwen_core::duplexagent::DuplexController` | 双工事件路由、任务协调和会话控制。 |
| DuplexAgent | Host 能力 | `openjiuwen_core::duplexagent::base::duplex_host_agent::DuplexHostAgent` | Duplex Host 的能力管理、上下文和运行配置访问契约。 |
| DuplexAgent | 任务匹配 | `openjiuwen_core::duplexagent::matcher::TaskMatcher` | 将用户输入匹配为任务类型和 ToolCall。 |
| DuplexAgent | 流事件 | `openjiuwen_core::duplexagent::stream::AgentStreamEventEmitter` | 发射模型与 Tool 生命周期的结构化流事件。 |
| A2A | A2A 客户端 | `openjiuwen_core::extension::a2a::{A2aClient, build_client}` | 通过 A2A JSON-RPC/SSE 调用远程 Agent。 |
| A2A | A2A 服务端 | `openjiuwen_core::extension::a2a::server::{serve, serve_with_shutdown, serve_with_listener}` | 发布原生 Rust AgentExecutor，并暴露消息和 Agent Card 路由。 |
| A2A | Agent 发现 | `openjiuwen_core::extension::a2a::discovery::fetch_well_known_agent_card` | 从标准 well-known 地址获取 Agent Card。 |
| A2A | 任务存储 | `openjiuwen_core::extension::a2a::task_store::RedisA2aTaskStore` | 为 A2A 任务提供 Redis 持久化。 |

### 1.2 数据结构

#### 1.2.1 核心模块

| 模块 | 类别 | Rust 路径 | 说明 |
| --- | --- | --- | --- |
| Runner | 运行配置 | `openjiuwen_core::runner::runner_config::{RunnerConfig, DistributedConfig}` | Runner 本地及分布式运行配置。 |
| Runner | 结果 | `openjiuwen_core::runner::base::{Result, TagMatchStrategy}` | 运行结果抽象和资源标签匹配策略。 |
| SingleAgent | Agent Card | `openjiuwen_core::single_agent::agent_card::AgentCard` | Agent 的 id、名称、说明和输入输出 Schema。 |
| SingleAgent | ReAct 配置 | `openjiuwen_core::single_agent::react_agent_config::ReActAgentConfig` | ReAct 模型、Prompt、迭代次数和上下文配置。 |
| LLM | 模型配置 | `openjiuwen_core::foundation::llm::{ModelClientConfig, ModelRequestConfig, ProviderType}` | Provider 连接和单次请求参数。 |
| LLM | 消息 | `openjiuwen_core::foundation::llm::{BaseMessage, UserMessage, AssistantMessage, SystemMessage, ToolMessage}` | 模型输入输出消息。 |
| LLM | 流式消息 | `openjiuwen_core::foundation::llm::AssistantMessageChunk` | 模型流式增量。 |
| LLM | Tool 调用 | `openjiuwen_core::foundation::llm::{ToolCall, UsageMetadata}` | 模型 ToolCall 和 Token 用量。 |
| Tool | Tool Card | `openjiuwen_core::foundation::tool::{ToolCard, ToolInfo, McpToolInfo}` | Tool 元数据和模型可见定义。 |
| MCP | MCP 配置 | `openjiuwen_core::foundation::tool::mcp::{McpServerConfig, McpToolCard, McpToolResult}` | MCP Server、Tool 和结果数据。 |
| ContextEngine | 引擎配置 | `openjiuwen_core::context_engine::context_engine_config::ContextEngineConfig` | 消息上限、Token 上限等上下文参数。 |
| ContextEngine | 处理器配置 | `openjiuwen_core::context_engine::schema::{ProcessorSpec, ContextWindow}`、`openjiuwen_core::context_engine::processor::base::ProcessResult` | 处理器声明、上下文窗口和处理结果。 |
| Session | 输出流 | `openjiuwen_core::session::stream::{StreamMode, OutputSchema}` | 流模式和统一输出数据。 |
| Session | 会话配置 | `openjiuwen_core::session::config::{Config, AgentConfigMeta}` | 会话环境、Agent 和回调元数据。 |
| Controller | 任务 | `openjiuwen_core::controller::task::{Task, TaskStatus, TaskFilter}` | 任务实体、状态和查询条件。 |
| Controller | 数据帧 | `openjiuwen_core::controller::schema::data_frame::DataFrame` | Controller 处理过程中的共享数据。 |
| Controller | 事件 | `openjiuwen_core::controller::schema::event::ControllerEvent`、`openjiuwen_core::controller::schema::EventType` | Controller 输入和生命周期事件。 |
| Controller | 输出 | `openjiuwen_core::controller::schema::controller_output::{ControllerOutput, ControllerOutputChunk, ControllerOutputPayload}` | Controller 普通和流式输出。 |
| Common | 错误 | `openjiuwen_core::common::exception::{BaseError, StatusCode}` | 错误消息、状态码和错误传播载体。 |

#### 1.2.2 扩展模块

| 模块 | 类别 | Rust 路径 | 说明 |
| --- | --- | --- | --- |
| DuplexAgent | Controller 配置 | `openjiuwen_core::duplexagent::base::duplex_controller_config::{DuplexControllerConfig, RailRole, WorkerBgHistoryMode}` | 并行协调、UA 原子提交以及 Host/Worker 角色等配置。 |
| DuplexAgent | 匹配上下文 | `openjiuwen_core::duplexagent::matcher::{MatchContext, MatchResult}` | Matcher 的输入上下文和匹配结果。 |
| DuplexAgent | 流事件 | `openjiuwen_core::duplexagent::stream::{AgentStreamEvent, AgentStreamEventType}` | 模型、文本和 Tool 调用的结构化事件。 |
| DuplexAgent | 异步任务 | `openjiuwen_core::duplexagent::async_tasks::api::{McpAsyncTaskProgressPayload, McpAsyncTaskResultSink}` | MCP 异步任务进度及结果回写。 |
| A2A | 客户端配置 | `openjiuwen_core::extension::a2a::A2aClientConfig` | A2A endpoint 和流式开关。 |
| A2A | 客户端事件 | `openjiuwen_core::extension::a2a::{A2aEvent, A2aEventStream}` | Task、Message、状态和 Artifact 增量。 |
| A2A | 服务端模型 | `openjiuwen_core::extension::a2a::server::{AgentCard, AgentSkill, AgentCapabilities, StreamResponse}` | A2A 服务元数据及执行输出。 |

## 2. Rust 核心功能 API

本章只列出应用应直接使用或实现的 `pub` 接口。结构体的公开字段可使用结构体字面量或 serde 构造；内部辅助函数不属于稳定调用面。

### 2.1 Runner 与 ResourceMgr

#### 2.1.1 Runner

路径：`openjiuwen_core::runner::runner::Runner`

| 函数接口 | 返回值 | 说明 |
| --- | --- | --- |
| `Runner::start()` | `()` | 启动全局运行时；重复启动不会重复初始化。 |
| `Runner::stop()` | `()` | 停止运行时并释放全局资源。 |
| `Runner::is_started()` / `is_stopped()` | `bool` | 查询生命周期状态。 |
| `Runner::global()` / `resource_mgr()` | `Arc<RwLock<ResourceMgr>>` | 获取全局资源管理器；修改资源时需取得写锁。 |
| `Runner::callback_framework()` | `Arc<CallbackFramework>` | 获取全局回调框架。 |
| `Runner::pubsub()` | `LocalMessageQueue` | 获取本地发布订阅队列。 |
| `Runner::set_config(config)` / `get_config()` | `()` / `RunnerConfig` | 设置或读取全局配置。 |
| `Runner::run_agent(agent, inputs, session).await` | `Arc<dyn runner::base::Result<Value>>` | 运行 Agent。`agent` 可为 id 或实例，`session` 为空时自动创建。 |
| `Runner::run_agent_streaming(agent, inputs, session).await` | `Result<Pin<Box<dyn Stream<Item = OutputSchema> + Send>>, BaseError>` | 运行 Agent 并返回输出流。 |
| `Runner::release(session_id).await` | `()` | 释放指定会话关联资源。 |
| `Runner::generate_workflow_key(id, version)` | `String` | 生成 Workflow 注册键。 |

`run_workflow*` 和 `run_agent_group*` 当前虽为公开函数，但实现返回 `ConfigError`，不应作为可用能力接入。

#### 2.1.2 ResourceMgr

路径：`openjiuwen_core::runner::resource::ResourceMgr`

| 函数接口 | 返回值 | 说明 |
| --- | --- | --- |
| `ResourceMgr::new()` | `ResourceMgr` | 创建独立资源管理器。 |
| `add_agent(card, factory, tag)` | `()` | 注册 Agent Card 和实例工厂。 |
| `get_agent(id, tags, strategy)` / `get_agent_by_id(id)` | `Option<AgentEntry>` | 按标签策略或仅按 id 查询 Agent。 |
| `remove_agent(id, tag)` / `list_agents()` | `RemoveOutcome<AgentEntry>` / `Vec<&str>` | 删除或列举 Agent。 |
| `add_tool(tool, refresh)` / `add_tool_with_tag(tool, tag)` | `()` | 注册 Tool。 |
| `get_tool(name)` / `get_tool_with_tag(...)` | `Option<Arc<dyn Tool>>` | 查询 Tool。 |
| `remove_tool(name, tag)` / `list_tools()` | `RemoveOutcome<Arc<dyn Tool>>` / `Vec<&str>` | 删除或列举 Tool。 |
| `add_model(id, model, tag)` / `get_model(id)` | `()` / `Option<Arc<Model>>` | 注册或查询模型。 |
| `add_prompt(...)` / `get_prompt(id)` | `()` / `Option<Arc<PromptTemplate>>` | 注册或查询 Prompt。 |
| `add_mcp_server(config, tag, expiry_time).await` | `Vec<Arc<dyn Result<String>>>` | 连接 MCP Server，把远端 Tool 注册为本地 Tool，并返回逐 Server 结果。 |
| `refresh_mcp_server(server_id, server_name, tags, strategy, ignore_exception, skip_missing_tag).await` | `Vec<Arc<dyn Result<String>>>` | 刷新 MCP Server Tool 列表；当前实现为返回空列表的占位能力。 |
| `remove_mcp_server(server_id, server_name, tags, strategy, skip_missing).await` | `Vec<Arc<dyn Result<String>>>` | 按 id 或名称删除 MCP Server，并返回逐 Server 结果。 |
| `get_mcp_tool(name, server_id)` / `get_mcp_tools(server_id)` | `Option<Arc<dyn Tool>>` / `Vec<Arc<dyn Tool>>` | 获取 MCP Tool。 |
| `list_mcp_resources(server_id).await` | `Result<Vec<Value>, BaseError>` | 列举 MCP 资源。 |
| `read_mcp_resource(server_id, uri).await` | `Result<Vec<Value>, BaseError>` | 读取 MCP 资源内容。 |
| `release_mcp_servers().await` / `release()` | `()` | 断开 MCP 并清理资源。 |

### 2.2 LLM 功能 API

#### 2.2.1 Model

路径：`openjiuwen_core::foundation::llm::Model`

| 函数接口 | 返回值 | 说明 |
| --- | --- | --- |
| `Model::new(client_config, request_config)` | `Result<Model, BaseError>` | 根据 Provider 配置创建模型客户端。 |
| `invoke(model, messages, tools).await` | `Result<AssistantMessage, BaseError>` | 非流式模型调用。 |
| `stream(model, messages, tools)` | `Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>>` | 流式模型调用。 |
| `invoke_with_config(..., override_config).await` | `Result<AssistantMessage, BaseError>` | 使用本次调用的请求参数覆盖默认参数。 |
| `stream_with_config(..., override_config)` | 模型增量流 | 流式调用并覆盖请求参数。 |
| `generate_image(...)` / `generate_speech(...)` / `generate_video(...)` | 对应生成响应 | 调用 Provider 的多媒体能力；未实现的 Provider 返回模型调用错误。 |
| `model_name()` | `&str` | 返回默认模型名。 |
| `supports_kv_cache_release()` | `bool` | 查询客户端是否支持 KV Cache 释放。 |
| `Model::register_factory(factory)` | `()` | 注册自定义 `ModelClientFactory`。 |

#### 2.2.2 BaseModelClient 与输出解析器

| 接口 | 关键函数 | 说明 |
| --- | --- | --- |
| `BaseModelClient` | `invoke`、`stream`、`invoke_with_config`、`stream_with_config` | 自定义 Provider 必须实现普通和流式模型调用。 |
| `ModelClientFactory` | `provider()`、`create(...)` | 声明 Provider 名称并构造客户端。 |
| `JsonOutputParser` | `parse(...)`、`stream_parse(...)` | 从模型文本中解析 JSON。 |
| `MarkdownOutputParser` | `parse(...)`、`stream_parse(...)` | 将 Markdown 内容解析为结构化元素。 |

### 2.3 ContextEngine 与 ModelContext

#### 2.3.1 ContextEngine

路径：`openjiuwen_core::context_engine::engine::ContextEngine`

| 函数接口 | 返回值 | 说明 |
| --- | --- | --- |
| `ContextEngine::new(config)` | `ContextEngine` | 创建引擎并确保内置 Processor 已注册。 |
| `set_processor_specs(specs)` | `()` | 设置新上下文默认挂载的处理器。 |
| `create_context(session_id)` | `ModelContext` | 创建并缓存指定会话的上下文。 |
| `get_context(session_id)` | `Option<&ModelContext>` | 获取已缓存上下文。 |
| `update_context(session_id, context)` | `()` | 写回上下文。 |
| `recover_context(session).await` | `Result<ModelContext, BaseError>` | 按 Session id 从检查点恢复上下文。 |
| `save_contexts(session).await` | `Result<(), BaseError>` | 保存该 Session 的上下文。 |
| `save_contexts_for_agent_session(session).await` | `Result<(), BaseError>` | 保存 AgentSession 上下文。 |
| `clear_context(session_id)` | `()` | 移除缓存上下文。 |
| `register_processor(type, factory)` | `()` | 注册自定义 Processor 工厂。 |

#### 2.3.2 ModelContext 与 ContextProcessor

| 接口 | 函数接口 | 说明 |
| --- | --- | --- |
| `ModelContext` | `new(session_id, max_messages)` / `with_config(...)` | 创建默认或完整配置的上下文。 |
| `ModelContext` | `add_message(message).await` / `add_messages(messages).await` | 追加消息并执行 Processor 钩子。 |
| `ModelContext` | `get_messages()` / `get_messages_with(size, with_history)` | 读取全部或指定范围消息。 |
| `ModelContext` | `set_messages(...)` / `pop_messages(...)` / `clear_messages()` | 替换、弹出或清空消息。 |
| `ModelContext` | `set_tools(...)` / `get_tools()` | 设置或读取模型可见 Tool。 |
| `ModelContext` | `get_context_window(system_messages, tools, window_size, dialogue_round, kwargs).await` | 根据系统消息、Tool 和窗口参数执行处理链并返回 `ContextWindow`。 |
| `ModelContext` | `compress_context(processor_types, kwargs).await` | 执行上下文压缩。 |
| `ContextProcessor` | `trigger_*` / `on_*` | 判断并处理消息追加、窗口生成和压缩阶段。 |
| `ContextProcessor` | `load_state(...)` / `save_state()` | 恢复或导出处理器状态。 |

### 2.4 Session

路径：`openjiuwen_core::session::session::Session`

| 函数接口 | 返回值 | 说明 |
| --- | --- | --- |
| `Session::new(session_id)` | `Session` | 创建会话；传 `None` 时生成 id。 |
| `Session::with_agent(session_id, agent_id)` | `Session` | 创建绑定 Agent id 的会话。 |
| `get_session_id()` / `agent_id()` | `&str` / `Option<&str>` | 获取会话和 Agent 标识。 |
| `config()` / `config_mut()` | `&Config` / `&mut Config` | 访问会话配置。 |
| `set_checkpointer(cp)` / `checkpointer()` | `()` / `Option<SharedCheckpointer>` | 绑定或读取检查点实现。 |
| `write_stream(schema).await` | `Result<(), String>` | 写入流式输出。 |
| `take_stream_rx()` / `stream_sender()` | Receiver / Sender | 取得输出接收端或复制发送端。 |
| `get_state(key)` / `dump_state()` | `Option<Value>` / `HashMap<String, Value>` | 读取单项或全部会话状态。 |

`AgentSessionApi` 提供 `get_session_id`、任务域会话、配置、状态、检查点和流输出等共享能力；`TaskScopedAgentSessionApi` 用于将任务状态与父会话隔离。

### 2.5 Controller、TaskExecutor 与 DataFrame

| 接口 | 函数接口 | 说明 |
| --- | --- | --- |
| `TaskExecutor` | `execute_ability(task_id, session).await` | 执行任务并返回 `ControllerOutputChunk` 流。 |
| `TaskExecutor` | `can_pause` / `pause` / `can_cancel` / `cancel` | 查询并执行暂停或取消。 |
| `TaskExecutorRegistry` | `add_task_executor` / `remove_task_executor` / `get_task_executor` | 管理任务类型到 Executor 工厂的映射。 |
| `EventHandler` | `handle_input`、`handle_task_interaction`、`handle_task_completion`、`handle_task_failed`、`handle_follow_up` | 处理 Controller 事件。 |
| `AsyncTaskManager` | `add_task(s)` / `get_task` / `update_task` / `remove_task` | 并发安全地管理任务。 |
| `AsyncTaskManager` | `get_state` / `load_state` / `clear_state` | 持久化或恢复任务状态。 |
| `TaskScheduler` | `new(...)` / `start().await` / `stop().await` | 构造并控制调度循环。 |
| `TaskScheduler` | `register_session` / `remove_session` | 注册或移除可执行任务的会话。 |
| `DataFrame` | 公开字段及构造函数 | 承载输入、任务和执行过程共享数据。 |

### 2.6 Tool 与 MCP

#### 2.6.1 Tool 与 LocalFunction

| 接口 | 函数接口 | 说明 |
| --- | --- | --- |
| `Tool` | `card()` | 返回 Tool Card。 |
| `Tool` | `invoke(inputs).await` | 执行普通调用。 |
| `Tool` | `invoke_as_stream(inputs).await` | 执行流式调用；默认只产生一次结果。 |
| `ToolCard` | `new(id, name, description)` / `with_params(schema)` | 创建 Tool 元数据并设置输入 Schema。 |
| `LocalFunction` | `new(card, handler)` | 将单参数同步闭包包装为 Tool。 |
| `LocalFunction` | `new_with_context(card, handler)` | 将接收 `(inputs, kwargs)` 的闭包包装为 Tool。 |

#### 2.6.2 McpClient 与 Provider

| 接口 | 函数接口 | 说明 |
| --- | --- | --- |
| `McpClient` | `connect(retry_times, timeout).await` | 连接 MCP Server。 |
| `McpClient` | `disconnect(timeout).await` | 断开连接。 |
| `McpClient` | `list_tools(timeout).await` / `get_tool_info(...)` | 查询远端 Tool。 |
| `McpClient` | `call_tool(name, arguments, timeout).await` | 调用远端 Tool。 |
| `McpClient` | `list_resources(timeout).await` / `read_resource(uri, timeout).await` | 枚举或读取资源。 |
| `build_client(config)` | `Arc<dyn McpClient>` | 直接按 `stdio`、`streamable_http`、`sse`、`openapi` 或 `playwright` 创建客户端。 |
| `create_client(config)` | `Arc<dyn McpClient>` | 优先使用已注册 Provider，否则回退到内置客户端。 |
| `McpClientProvider` | `type_name()` / `create(config)` | 自定义 MCP transport Provider。 |
| `register_provider(provider)` / `has_provider(type_name)` | `()` / `bool` | 注册或查询 Provider。 |

### 2.7 AgentRail、日志与异常

#### 2.7.1 AgentRail

路径：`openjiuwen_core::single_agent::rail::AgentRail`

| 函数接口 | 说明 |
| --- | --- |
| `priority()` | 返回优先级，值越高越先执行，默认 50。 |
| `tools()` | 返回注册 Rail 时自动安装到 Agent 的 ToolCard。 |
| `init(agent)` | Rail 注册时初始化。 |
| `before_invoke` / `after_invoke` | Agent 调用前后回调。 |
| `before_model_call` / `after_model_call` / `on_model_exception` | 模型生命周期回调。 |
| `before_tool_call` / `after_tool_call` / `on_tool_exception` | Tool 生命周期回调。 |

`AgentCallbackContext` 提供当前事件输入、Session、ModelContext、异常、重试次数和跨 Rail 的 `extra` 数据。当前 `AgentRail` 钩子接收只读 `&AgentCallbackContext`；需要请求重试、强制结束或 steering 时，应在持有可变上下文的回调执行链中调用对应方法。

#### 2.7.2 日志与异常

| 接口 | 说明 |
| --- | --- |
| `openjiuwen_core::logging::init()` | 初始化框架日志；应用入口通常调用一次。 |
| `BaseError::message()` | 获取错误消息。 |
| `StatusCode` | 区分参数、模型、Tool、Controller、上下文等错误类别。 |
| `build_error(status, message)` | 构造统一 `BaseError`。 |

### 2.8 长期记忆

入口为 `openjiuwen_core::memory::long_term::{LongTermMemory, LongTermMemoryBuilder}`，需要 `memory-longterm`。通过 `LongTermMemory::builder()` 注入 KV、记忆索引和模型，并按需设置数据库、消息存储、embedding 与配置；存储 SPI 从 `openjiuwen_core::store` 的精选门面导入。

完整的方法清单、feature、可编译装配示例、事件导出和历史消息语义见 [长期记忆公开 API](LongTermMemory.md#1-rust-构建与公开路径)。既有分步装配接口和公开路径保留。

## 3. Duplex Agent 扩展模块 API

### 3.1 场景与接口组合

Duplex Agent 面向以下场景：用户可在任务运行时继续输入；多个任务可并行；Host 可通过 Tool 或 A2A 委派给 Worker；后台任务完成后可生成新事件。最小组合为：

1. 使用 `ReActAgentConfig` 配置模型。
2. 使用 `ReactRuntimeConfig` 配置 Prompt、历史和流式模式。
3. 使用 `DuplexControllerConfig` 配置并行、会话 UA 原子性及 Rail 角色。
4. 创建 `DuplexReActAgent`，注册 Tool、Matcher 或 Rail。
5. 使用 `stream` 或 `stream_via_controller` 驱动会话。

### 3.2 Duplex 功能接口

| 接口 | 函数接口 | 说明 |
| --- | --- | --- |
| `DuplexReActAgent` | `new(card, runtime_config, context_engine_config).await` | 创建完整双工 Agent；第三个参数为可选的 `ContextEngineConfig`。 |
| `DuplexReActAgent` | `controller()` / `react_loop()` / `runtime_config()` | 获取运行组件和只读配置。 |
| `DuplexReActAgent` | `context_engine()` / `duplex_ability_manager()` | 获取上下文和能力管理器。 |
| `DuplexReActAgent` | `invoke_controller(inputs, session).await` | 通过 Controller 执行非流式调用。 |
| `DuplexReActAgent` | `stream(inputs, session, stream_modes).await` | 在 `Arc<DuplexReActAgent>` 上启动双工输出流。 |
| `DuplexReActAgent` | `stream_via_controller(inputs, session, stream_modes).await` | 使用 `&self` 启动 Controller 输出流。 |
| `DuplexReActAgent` | `register_rail_shared(rail).await` | 线程安全地注册 Rail。 |
| `DuplexReActAgent` | `add_tool_shared(card).await` | 按 ToolCard 从资源管理器解析并加入能力。 |
| `DuplexReActAgent` | `configure_shared(config).await` | 使用 JSON 配置更新 Agent。 |
| `DuplexReActAgent` | `release_session(session_id).await` | 释放会话上下文和运行状态。 |
| `TaskMatcher` | `get_priority()` / `get_matcher_id()` | 声明 Matcher 顺序和稳定 id。 |
| `TaskMatcher` | `match_query(query, context)` | 返回 `MatchResult`。 |
| `TaskMatcher` | `build_tool_calls(result, context, task)` | 将匹配结果转换为 ToolCall。 |
| `AgentStreamEventEmitter` | 事件发射接口 | 发射模型开始/结束、文本增量、Tool 调用和结果事件。 |
| `McpAsyncTaskResultSink` | 异步结果接口 | 接收 MCP 异步任务完成结果。 |

### 3.3 关键配置

| 配置 | 关键字段/函数 | 说明 |
| --- | --- | --- |
| `ReactRuntimeConfig` | `new`、`builder`、`llm_streaming`、`context_processors`、`session_history_loader` | 配置 ReAct Loop。 |
| `DuplexControllerConfig` | `enable_parallel_coordination` | 是否启用 Matcher 并行协调。 |
| `DuplexControllerConfig` | `allow_parallel_session_queries` | 是否允许同一会话并发查询。 |
| `DuplexControllerConfig` | `enable_session_ua_atomicity` | 是否按轮次原子提交 User/Assistant 消息。 |
| `DuplexControllerConfig` | `rail_role` | `None`、`Host` 或 `Worker`。当前原生 Rust Core 仅保存角色配置，不会据此自动安装委派 Rail。 |
| `DuplexControllerConfig` | `worker_bg_history_mode` | Worker 后台任务的历史隔离配置；对应运行时行为仍在完善。 |

## 4. Rust 原生使用示例

### 4.1 注册 Tool 并执行

```rust
use std::sync::Arc;
use openjiuwen_core::foundation::tool::{LocalFunction, Tool, ToolCard};
use openjiuwen_core::runner::runner::Runner;
use serde_json::json;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let card = ToolCard::new("weather", "weather", "查询城市天气")
        .with_params(json!({
            "type": "object",
            "properties": {"city": {"type": "string"}},
            "required": ["city"]
        }));
    let tool = Arc::new(LocalFunction::new(card, |inputs| {
        Ok(json!({"city": inputs["city"], "weather": "sunny"}))
    }));

    Runner::resource_mgr().write().await.add_tool(tool.clone(), false);
    let output = tool.invoke(json!({"city": "深圳"})).await?;
    println!("{output}");
    Ok(())
}
```

### 4.2 Model 普通和流式调用

```rust
use futures::StreamExt;
use openjiuwen_core::foundation::llm::{BaseMessage, Model, ModelClientConfig, ModelRequestConfig};
use serde_json::json;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = ModelClientConfig::new(
        "OpenAI",
        &std::env::var("OPENAI_API_KEY")?,
        "https://api.openai.com/v1",
    ).with_verify_ssl(true);
    let request = ModelRequestConfig::new("gpt-4o-mini");
    let model = Model::new(client, Some(request))?;
    let messages = vec![BaseMessage {
        role: "user".into(), content: json!("用一句话介绍深圳"),
        name: None, tool_call_id: None, tool_calls: None,
        reasoning_content: None, metadata: None,
    }];

    let answer = model.invoke("gpt-4o-mini", &messages, None).await?;
    println!("{}", answer.content_str());

    let mut chunks = model.stream("gpt-4o-mini", &messages, None);
    while let Some(chunk) = chunks.next().await {
        println!("{:?}", chunk?);
    }
    Ok(())
}
```

### 4.3 Session 与 ContextEngine

```rust
use openjiuwen_core::context_engine::{context_engine_config::ContextEngineConfig, engine::ContextEngine};
use openjiuwen_core::foundation::llm::BaseMessage;
use openjiuwen_core::session::session::Session;
use serde_json::json;

#[tokio::main]
async fn main() {
    let session = Session::with_agent(Some("session-001"), "assistant");
    let mut engine = ContextEngine::new(ContextEngineConfig::default());
    let mut context = engine.create_context(session.get_session_id());
    context.add_message(BaseMessage {
        role: "user".into(), content: json!("记住编号 42"),
        name: None, tool_call_id: None, tool_calls: None,
        reasoning_content: None, metadata: None,
    }).await;
    engine.update_context(session.get_session_id(), context);
    println!("messages={}", engine.get_context(session.get_session_id()).unwrap().get_messages().len());
}
```

### 4.4 MCP 客户端调用

```rust
use std::collections::HashMap;
use openjiuwen_core::foundation::tool::mcp::{create_client, McpServerConfig, NO_TIMEOUT};
use serde_json::json;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = McpServerConfig {
        server_id: "demo".into(),
        server_name: "filesystem".into(),
        server_path: "npx".into(),
        client_type: "stdio".into(),
        params: HashMap::from([
            ("args".into(), json!(["-y", "@modelcontextprotocol/server-filesystem", "."]))
        ]),
        auth_headers: HashMap::new(),
        auth_query_params: HashMap::new(),
        verify_ssl: true,
        ssl_cert: None,
    };
    let client = create_client(config);
    client.connect(1, 30.0).await?;
    for tool in client.list_tools(NO_TIMEOUT).await? {
        println!("{}", tool.name);
    }
    client.disconnect(NO_TIMEOUT).await?;
    Ok(())
}
```

### 4.5 AgentRail 回调

```rust
use async_trait::async_trait;
use openjiuwen_core::single_agent::rail::{AgentCallbackContext, AgentRail};

struct AuditRail;

#[async_trait]
impl AgentRail for AuditRail {
    fn priority(&self) -> i32 { 100 }

    async fn before_model_call(&self, ctx: &AgentCallbackContext<'_>) {
        println!("model input: {}", ctx.inputs);
    }

    async fn on_tool_exception(&self, ctx: &AgentCallbackContext<'_>) {
        eprintln!("tool error: {:?}", ctx.exception);
    }
}
```

### 4.6 相对完整的 Agent Demo

该示例完成日志初始化、模型配置、Tool 注册、Agent 注册、Runner 调用和会话释放。运行前设置 `OPENAI_API_KEY`。

```rust
use std::sync::Arc;
use openjiuwen_core::foundation::tool::{LocalFunction, ToolCard};
use openjiuwen_core::runner::{resource::AgentFactory, runner::{AgentRef, Runner}};
use openjiuwen_core::session::session::Session;
use openjiuwen_core::single_agent::{base::BaseAgent, agent_card::AgentCard, react_agent::ReActAgent, react_agent_config::ReActAgentConfig};
use serde_json::json;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    openjiuwen_core::logging::init();
    Runner::start();

    let tool_card = ToolCard::new("get_time", "get_time", "返回指定城市的本地时间");
    let tool = Arc::new(LocalFunction::new(tool_card, |input| {
        Ok(json!({"city": input.get("city"), "time": "10:30"}))
    }));

    let agent_card = AgentCard::new("demo-agent", "demo-agent", "时间助手");
    let factory_card = agent_card.clone();
    let factory_tool = tool.clone();
    let factory: AgentFactory = Arc::new(move || {
        let mut config = ReActAgentConfig::new();
        config.configure_model_client(
            "OpenAI",
            &std::env::var("OPENAI_API_KEY").unwrap_or_default(),
            "https://api.openai.com/v1",
            "gpt-4o-mini",
            true,
        );
        let mut agent = ReActAgent::with_config(factory_card.clone(), config);
        agent.ability_manager_mut().add_tool(factory_tool.clone());
        Box::new(agent)
    });

    {
        let resources = Runner::resource_mgr();
        let mut resources = resources.write().await;
        resources.add_tool(tool, false);
        resources.add_agent(agent_card, factory, "default");
    }

    let session = Session::with_agent(Some("demo-session"), "demo-agent");
    let result = Runner::run_agent(
        AgentRef::Id("demo-agent".into()),
        json!({"query": "现在深圳几点？"}),
        Some(session),
    ).await;
    if let Some(value) = result.get_value() {
        println!("result={value}");
    } else if let Some(error) = result.get_error() {
        eprintln!("agent error: {}", error.message());
    }

    Runner::release("demo-session").await;
    Runner::stop();
    Ok(())
}
```
