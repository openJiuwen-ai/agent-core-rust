# OpenJiuwen Rust API 对外接口完整索引

本文档以 `docs/api/` 的 `外部接口` / `外部数据结构` 条目为来源，并补充当前源码新增的长期记忆公开接口，按模块整理。[docs/api HTML](../../../api/index.html) 提供原有条目的方法、字段与调用示例；[core 模块 API](core.README.md) 提供当前公开接口、feature 与使用示例。

源码位置为 `crates/core/src/...:行号`，Rust 模块路径见 [core 模块 API](core.README.md) 或 Rustdoc；实现路径不代表公开导入路径。

## 1. Session

### 功能接口

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| 创建请求 Session（TaskScopedAgentSessionApi::new） | `crates/core/src/session/task_scoped_agent_session_api.rs:25` | 主调用链第 11 步：为一次请求创建 task 级 session 门面（稳定 session id + 身份卡 + task scope）。 |
| TaskScopedAgentSessionApi（task 级 session 门面） | `crates/core/src/session/task_scoped_agent_session_api.rs:25` | AgentSessionApi 之上的扩展层 session 门面：task 级流路由、attrs KV、preRun hooks、Builder 构造。 |
| AgentSessionApi（agent 会话门面） | `crates/core/src/session/agent_session.rs:361` | 基础 agent 会话门面：session id + 底层 AgentSession + 身份卡 + 运行态与交互上下文。 |

### 数据结构

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| OutputSchema（流输出 schema） | `crates/core/src/session/stream.rs:93` | 流输出 schema（Runner.run_agent_streaming / 流通道的元素，jiuwen-va 使用）。 |
| Session（基础调用会话结构体） | `crates/core/src/session/session.rs:28` | Runner 与 BaseAgent 使用的具体会话结构体：保存会话标识、状态、流通道和 checkpointer。 |

## 2. SingleAgent / ReAct / Rail

### 功能接口

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| BaseAgent（基础 agent 协议） | `crates/core/src/agent_base/base_agent.rs:46` | 所有 Agent 的对象安全统一协议：身份、能力、rail、配置以及批量/流式执行入口。 |
| 构造 AgentCard（AgentCard::new + set_input_params） | `crates/core/src/agent_base/agent_card.rs:48` | 先建立 agent 的稳定身份卡，再附加输入参数 JSON Schema，供宿主构造、能力暴露和 A2A 注册复用。 |
| rail_writeback（rail 回写暂存） | `crates/core/src/agent_base/rail_writeback.rs:20` | rail 对 inputs / extra / force-finish 的暂存回写通道——hook 持 &AgentCallbackContext 不能直接改，先 stash、Manager 在下一项执行前 apply。 |
| BaseAbilityManager（基础能力管理器） | `crates/core/src/agent_base/ability.rs:150` | 基础能力注册表及 AbilityManager 默认实现：保存四类能力，向模型暴露工具 schema，并串行执行本地工具。 |
| AgentRail（agent rail trait） | `crates/core/src/agent_base/rail/agent_rail.rs:34` | Agent 执行轨道的可插拔拦截器协议：在 invoke、model、tool 的前后与异常节点运行成套 hook。 |

### 数据结构

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| AbilityExecutionError（能力执行统一错误） | `crates/core/src/agent_base/ability_execution_error.rs:32` | 能力执行失败的统一错误：BaseError + 伴随 ToolMessage（镜像 Java AbilityExecutionError extends AgentError）。 |
| AgentCard（agent 身份卡） | `crates/core/src/agent_base/agent_card.rs:48` | 可序列化的 agent 身份与能力契约：保存稳定 id、展示信息及输入/输出 schema，并可转换为 ToolInfo。 |
| AgentCallbackContext（rail 回调上下文） | `crates/core/src/agent_base/rail/agent_callback_context.rs:55` | rail hook 回调上下文：agent / event / inputs / session / extra / 重试与 force-finish 请求。 |
| ToolCallInputs（rail 工具调用输入） | `crates/core/src/agent_base/rail/event_inputs.rs:47` | rail 工具调用事件输入（EventInputs 实现）：tool_call / tool_name / tool_args / tool_result / tool_msg。 |
| ToolCallInputsWithMeta（带 _meta 的工具调用输入） | `crates/core/src/agent_base/rail/tool_call_inputs_with_meta.rs:31` | 带 MCP _meta 的工具调用输入：flatten ToolCallInputs + tool_request_meta / tool_response_meta。 |
| ModelCallInputs（model 调用输入） | `crates/core/src/agent_base/rail/event_inputs.rs:34` | model 调用事件输入：messages + tools + model_context + response。 |
| ReActConfig（ReAct agent 配置；旧名 `ReActAgentConfig` 为 `#[deprecated]` 别名） | `crates/core/src/agent_base/react_config.rs:21` | ReAct 的基础配置载体：组合模型连接与请求参数、prompt 模板、迭代上限、上下文策略、处理器及 skill/memory 兼容字段。 |

## 3. DuplexAgent

### 功能接口

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| 构造 Agent（DuplexReActAgent::new） | `crates/core/src/duplexagent/duplex_react_agent.rs:74` | 以身份卡、ReAct 运行配置和上下文配置装配完整的 duplex Agent，并完成 Controller / Executor / Handler 的宿主回引接线。 |
| 配置 DuplexController（configure_with_config） | `crates/core/src/duplexagent/duplex_react_agent.rs:671` | 用完整的 DuplexControllerConfig 替换 Agent / Controller 当前配置，重接 UA 原子性，并按配置重建内置 delegation rails。 |
| 注册业务 Rail（register_rail_shared） | `crates/core/src/duplexagent/duplex_react_agent.rs:567` | 在 DuplexReActAgent 已由 Arc 共享后迟注册业务 AgentRail，使其参与 invoke、model 和 tool 生命周期，并合入 rail 声明的工具 schema。 |
| A2A注册机制 | `crates/core/src/duplexagent/agent_registry.rs:31` | 主调用链第 9 步：agent 按 id 登记进 registry，再包装执行器、以 Axum 起 HTTP 服务发布（发布 Media A2A 走此机制）。 |
| 运行流（system_agent.stream） | `crates/core/src/duplexagent/duplex_react_agent.rs:289` | 主调用链第 12 步：提交 query 与 session 启动并行流式执行（ParallelControllerStream）。 |
| 远端 A2A 执行（remote_a2a_tool_executor 四函数） | `crates/core/src/duplexagent/ability/remote_a2a_tool_executor.rs:56` | 主调用链第 13 步：远端 A2A 执行的四个函数——默认参数补齐 / 错误构造 / 流式执行 / 结果字符串化。 |
| execute_remote_a2a_streaming()（流式执行远端 A2A） | `crates/core/src/duplexagent/ability/remote_a2a_tool_executor.rs:172` | 按 agent_id 查找已注册的流式远端 agent，直接驱动 A2A 调用、转发进度并构造工具执行结果。 |
| register_duplex_react_agent()（A2A agent 注册） | `crates/core/src/duplexagent/agent_registry.rs:31` | 把共享的 DuplexReActAgent 按 id 写入进程内 A2A server registry，供 RustA2aExecutor 在收到协议请求后解析执行目标。 |
| react_round_context（React 轮上下文） | `crates/core/src/duplexagent/schema/react_round_context.rs:105` | react 轮任务级上下文（task-local 作用域）：task id / UA 序号 / 后台轮标志 / MCP 进度 payload 绑定——demo rail 读写当前轮状态。 |
| DuplexGatedToolKeys（门控工具键常量族） | `crates/core/src/duplexagent/duplex_gated_tool_keys.rs:13` | 门控工具键常量族（单元结构体）：resume 查询 / gated 结果类型 / 输出标记 / metadata 键——demo gated rail 判定用。 |
| DuplexAgentStream（duplex 会话流工具） | `crates/core/src/duplexagent/duplex_agent_stream.rs:47` | duplex 会话流工具（单元结构体）：流模式准备、写入、emitter 注册、AgentStreamEvent 判定——demo 会话准备与工具列渲染用。 |
| DuplexDelegationSession（duplex 委派会话工具） | `crates/core/src/duplexagent/duplex_delegation_session.rs:37` | duplex 委派会话工具（单元结构体）：pending 委派视图 upsert/clear、子会话 id、gated 工具停靠、live open 判定——demo 委派会话管理用。 |
| cockpit_xml_aligner（Cockpit XML 对齐器） | `crates/core/src/duplexagent/react/cockpit_xml_aligner.rs:38` | Cockpit 式 XML 工具调用内容对齐：把模型混在文本里的 <tool_call> 解析为结构化 ToolCall、剥离可见文本、对齐既有调用。 |
| DuplexAsyncDelegationHandoff（duplex 异步委派 handoff） | `crates/core/src/duplexagent/duplex_async_delegation_handoff.rs:40` | duplex 异步委派 handoff 工具（单元结构体）：deferred settle 槽、A2A↔MCP task 桥、进度 payload 解析、取消——demo 后台结算与取消用。 |
| DuplexReActAgent（duplex ReAct agent） | `crates/core/src/duplexagent/duplex_react_agent.rs:74` | duplex ReAct 宿主 Agent：组装事件路由、task 调度、ReAct 循环、能力执行与 rail 回调。 |
| DuplexReActAgent::stream（流式执行） | `crates/core/src/duplexagent/duplex_react_agent.rs:289` | DuplexReActAgent 的主要实时入口：提交输入事件，返回可逐块消费的 ParallelControllerStream。 |
| DuplexReActAgent::invoke_controller（批量执行） | `crates/core/src/duplexagent/duplex_react_agent.rs:268` | 把一次输入交给 DuplexController，等待流结束并收集为 ControllerOutput。 |

### 数据结构

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| AgentStreamEvent（agent 流事件） | `crates/core/src/duplexagent/stream/agent_stream_event.rs:19` | agent 流事件（前端流入口的配对事件，llm_output 兜底）。 |
| DuplexControllerConfig（duplex 控制器配置） | `crates/core/src/duplexagent/base/duplex_controller_config.rs:58` | DuplexController 的控制面配置：在 ControllerConfig 之上控制 matcher 协调、同 session 并发、UA 原子提交、委托恢复与内置 rail。 |
| RailRole（rail 捆绑角色） | `crates/core/src/duplexagent/base/duplex_controller_config.rs:24` | 内置 duplex rail 捆绑角色枚举：None / Host（SA）/ Worker（DA）。 |
| WorkerBgHistoryMode（worker 后台历史模式） | `crates/core/src/duplexagent/base/duplex_controller_config.rs:44` | worker 后台历史模式枚举：Isolated / FullSession / SincePlaceholder（SCREAMING_SNAKE 序列化）。 |
| ReactRuntimeConfig（ReAct 运行配置） | `crates/core/src/duplexagent/react/react_runtime_config.rs:30` | Duplex ReAct 循环的运行时快照：组合模型配置、场景 prompt、U* formatter、工具策略、上下文种子与模型流式开关。 |
| ToolExposurePolicy（工具暴露策略） | `crates/core/src/duplexagent/react/tool_exposure_policy.rs:25` | 前台工具暴露策略（ReactRuntimeConfig.foreground_tool_policy）。 |

## 4. Remote Agent Access

### 功能接口

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| 发现并注册远端 DA（resolver → A2aRemoteClient → register_remote_agent） | `crates/core/src/remote_agent_access/remoteclient/remote_agent_registry.rs:23` | 主调用链第 10 步：WellKnownAgentCardResolver 发现远端 → A2aRemoteClient 建连 → StreamingRemoteAgent 包装并注册。 |
| A2aCapableRemoteAgent（A2A 远端 agent 协议） | `crates/core/src/remote_agent_access/remoteclient/a2a_capable_remote_agent.rs:33` | A2A 远端 agent trait：6 个方法全部无默认实现（register_remote_agent 的元素，StreamingRemoteAgent 实现）。 |
| StreamingRemoteAgent（流式远端 agent） | `crates/core/src/remote_agent_access/remoteclient/streaming_remote_agent.rs:59` | 流式远端 agent（A2aCapableRemoteAgent 实现）：对 RemoteClient 的流式门面——invoke / invokeStreaming / cancelRemoteTask / stop + 错误翻译（镜像 Java StreamingRemoteAgent）。 |
| RemoteClient（远端 client 协议） | `crates/core/src/remote_agent_access/remoteclient/mod.rs:322` | 远端传输协议 trait（Send + Sync）：protocol / start / stop / invoke / stream + cancel_task 默认实现。 |
| A2aRemoteClient（A2A 远端 client） | `crates/core/src/remote_agent_access/remoteclient/mod.rs:477` | RemoteClient 的纯 Rust A2A 实现：把 RemoteClientConfig 转为 LF JSON-RPC/SSE client，完成调用、事件收集、结果合并和远端任务取消。 |

### 数据结构

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| RemoteClientConfig（远端 client 配置） | `crates/core/src/remote_agent_access/remoteclient/mod.rs:142` | 远端 client 配置（镜像 Java @Data @Builder）：id / version / name / description / protocol / type / topic / url / kwargs + 认证与 TLS。 |

## 5. A2A

### 功能接口

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| AgentCardResolver（agent 卡解析协议） | `crates/core/src/a2a/client/discovery/card/agent_card_resolver.rs:19` | 远端 A2A Agent Card 发现协议：异步接收逻辑 agent 名，返回未经反序列化的卡 JSON 字符串。 |
| WellKnownAgentCardResolver（Well-Known 卡解析器） | `crates/core/src/a2a/client/discovery/card/well_known_agent_card_resolver.rs:33` | AgentCardResolver 的 HTTP Well-Known 实现：按 base URL 与相对路径 GET 原始 Agent Card JSON，并支持认证 header、TLS 校验及自定义 CA。 |
| A2aClient（A2A client 协议） | `crates/core/src/a2a/client/mod.rs:167` | A2A client trait（Send + Sync）：send_streaming / send_message / get_task / cancel_task / destroy / endpoint 六个抽象面。 |
| A2A 服务化（serve / serve_with_shutdown / serve_with_listener） | `crates/core/src/a2a/server/lf_axum_server.rs:63` | A2A 服务发布三入口（三层委托）：serve → serve_with_shutdown → serve_with_listener，Tokio/Axum 替代 Spring 宿主。 |
| agent卡片构建（build_card_from_json / echo_agent_card / serve_echo） | `crates/core/src/a2a/server/a2a_agent_card_builder.rs:29` | A2A server 侧卡构建三函数：JSON → 协议 AgentCard、demo echo 卡、echo 起服务（自检）。 |
| A2aTaskStore（A2A 任务存储） | `crates/core/src/a2a/server/tasks/a2a_task_store.rs:18` | A2A 任务存储：SDK TaskStore trait 的 re-export + redis(redis_url) 工厂（镜像 Java A2aTaskStore SPI）。 |
| RedisA2aTaskStore（Redis A2A 任务存储） | `crates/core/src/a2a/server/tasks/redis_a2a_task_store.rs:78` | Redis 后端 A2A 任务存储：TaskStore 实现 + 乐观并发（version）+ RedisBackend 抽象（RealRedisBackend / InMemoryBackend）。 |
| json_rpc_transport_wrapper（JSON-RPC 传输包装） | `crates/core/src/a2a/server/transport/json_rpc_transport_wrapper.rs:93` | A2A JSON-RPC 原始信封分发：handle_jsonrpc_request 按 method 分派 Unary / Stream，A2A-Version 头与 service params 提取——demo 自定义 A2A 传输用。 |
| a2a_url_utils（A2A URL 工具） | `crates/core/src/a2a/common/a2a_url_utils.rs:9` | A2A URL 规范化工具：jsonrpc 路径拼接/剥离、服务基地址解析——demo 发现与端点组装用。 |

### 数据结构

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| A2aRequestContext（A2A 请求上下文） | `crates/core/src/a2a/server/a2a_request_context.rs:24` | A2A 每请求上下文：task_id + session_id + metadata + HTTP 头。 |
| A2aClientConfig（A2A client 配置） | `crates/core/src/a2a/client/mod.rs:77` | A2A client 配置：endpoint + streaming / verify_ssl / ssl_cert / auth_headers / card（镜像 Java RemoteClientConfig）。 |

## 6. Controller

### 数据结构

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| ControllerOutputPayload（控制器输出载荷） | `crates/core/src/controller/schema/controller_output.rs:7` | 控制器输出载荷（A2A 流事件映射的输入，jiuwen-va 流处理使用）。 |
| ControllerOutputChunk（控制器输出 chunk） | `crates/core/src/controller/schema/controller_output.rs:73` | 控制器输出 chunk：index + type（controller_output）+ ControllerOutputPayload + last_chunk，经 OutputSchema 流给会话。 |
| ControllerConfig（控制器基础配置） | `crates/core/src/controller/config.rs:14` | Controller 通用基础配置：控制任务并发与优先级、调度/执行超时、事件队列、持久化、完成信号和意图识别参数。 |
| DataFrame（数据帧） | `crates/core/src/controller/schema/data_frame.rs:6` | 输入数据帧枚举：Text / File（bytes 或 uri）/ Json。 |
| Event（事件基座） | `crates/core/src/controller/schema/event.rs:16` | 控制器事件基座：event_type + event_id + metadata（InputEvent 等 flatten 内嵌）。 |

## 7. Runner

### 功能接口

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| Runner::global() | `crates/core/src/runner/runner.rs:93` | 进程全局 Runner 单例的懒初始化入口：global() / resource_mgr() / callback_framework() / pubsub()。 |
| Runner::start() | `crates/core/src/runner/runner.rs:161` | 启动全局 Runner：置启动标志、注册内置 checkpointer 并初始化默认 checkpointer。 |
| ResourceMgr（资源管理器） | `crates/core/src/runner/resource.rs:327` | 进程全局注册表：tool / sys_operation / agent / model / prompt / workflow / agent_group 与 MCP server 资源的注册与查询。 |

## 8. Common

### 数据结构

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| BaseError（框架统一错误） | `crates/core/src/common/exception.rs:1444` | 框架自定义错误枚举（thiserror）：5 个变体按控制流语义分级，StatusCode 是主语义标识。 |
| StatusCode（框架状态码枚举） | `crates/core/src/common/exception.rs:7` | 框架状态码枚举（约 270 个变体按模块分段）：code() 数字码 + name() 变体名 + errmsg() 默认错误文案模板。 |

## 9. Context

### 功能接口

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| ContextEngine（上下文引擎） | `crates/core/src/context/context_engine.rs:162` | 会话级模型工作记忆管理器：创建/查找 ModelContext，装配处理器，并通过 checkpointer 恢复与保存消息。 |

### 数据结构

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| ContextEngineConfig（上下文引擎配置） | `crates/core/src/context/context_engine_config.rs:12` | 控制 ModelContext 的历史保留上限、默认模型窗口切片、reload 提示及兼容性开关；默认保留 200 条、取最近 10 轮。 |
| ProcessorSpec（上下文处理器 spec） | `crates/core/src/context/schema.rs:29` | 上下文处理器的可序列化安装声明：用类型名选择工厂，用 JSON 配置创建并附加运行时处理器实例。 |

## 10. Model

### 数据结构

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| ToolCall（工具调用） | `crates/core/src/models/tool_call.rs:5` | 模型产出的工具调用：id + type（"function"）+ name + arguments（JSON 字符串）。 |
| BaseMessage（基础消息） | `crates/core/src/models/message.rs:12` | 模型输入与上下文持久化使用的统一消息结构：承载四类角色、JSON 内容、工具调用关联及内部元数据。 |
| AssistantMessage（助手消息） | `crates/core/src/models/message.rs:40` | LLM 响应消息：role（"assistant"）+ content + tool_calls + usage + finish_reason。 |
| ModelRequestConfig（模型请求配置） | `crates/core/src/models/model_request_config.rs:147` | 模型请求配置：model + temperature / top_p / max_tokens / stop / user / seed + 扩展字段。 |
| ModelClientConfig（模型 client 配置） | `crates/core/src/models/model_request_config.rs:41` | 模型连接层配置：用 provider 选择 ModelClientFactory，并携带 endpoint、凭据、超时、TLS、HTTP headers 与连接扩展字段。 |

## 11. Store

### 数据结构

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| SessionSnapshot（会话快照） | `crates/core/src/store/checkpoint/mod.rs:200` | 会话快照：schema 版本 + 顺序消息列表（Checkpointer.save / recover 的载荷）。 |

## 12. MCP

### 功能接口

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| McpTool（MCP 工具实现） | `crates/core/src/tools/mcp/mod.rs:366` | Tool trait 的 MCP 实现：包装 MCP client 的工具为标准 Tool，invoke_inner 走 call_tool，不支持流式；invoke 继承 600s 超时包装。 |
| McpClient（MCP client 协议） | `crates/core/src/tools/mcp/mod.rs:108` | 基础 MCP client trait：连接/断开、工具列举（McpToolCard）、工具调用（call_tool）、资源读写。 |
| create_client()（MCP client 工厂） | `crates/core/src/tools/mcp/mod.rs:312` | MCP client 唯一工厂入口：归一化 client_type → 查注册表（内置 provider 自动播种）→ provider.create；未知类型报错。 |

### 数据结构

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| McpToolCard（MCP 工具卡） | `crates/core/src/tools/mcp/mcp_tool_card.rs:29` | MCP 工具元数据卡：MCP client list_tools() 返回的原始卡片，携带 server_name / server_id 路由信息。 |
| McpServerConfig（MCP server 配置） | `crates/core/src/tools/mcp/mcp_server_config.rs:15` | MCP server 连接配置：标识 + client_type + 传输参数（params）+ 认证与 TLS 选项。 |
| McpTaskToolCard（MCP task 扩展卡） | `crates/core/src/tools/mcp/task/mcp_task_tool_card.rs:15` | MCP task 扩展卡：flatten 内嵌 McpToolCard + task_support（execution.taskSupport）。 |

## 13. Tool

### 功能接口

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| Tool（工具 trait） | `crates/core/src/tools/tool_card.rs:154` | 工具执行的核心契约：card 身份卡 + invoke 统一超时包装 + invoke_inner 批执行 + invoke_as_stream 流执行 + 受控类型下转钩子。 |

### 数据结构

| 名称 | 源码位置 | 说明 |
| --- | --- | --- |
| ToolCard（工具元数据卡） | `crates/core/src/tools/tool_card.rs:15` | 工具元数据卡：BaseCard 身份字段 + 输入参数 JSON Schema + 附加属性；Tool trait 的 card() 返回值类型。 |

## 14. LongTermMemory

本节使用源码路径与符号定位，避免新增接口导致行号漂移。完整签名和使用约定见 [长期记忆公开 API](LongTermMemory.md)。

| 名称 | 源码位置与符号 | 说明 |
| --- | --- | --- |
| `LongTermMemory::builder()` / `LongTermMemoryBuilder` | `crates/core/src/memory/long_term/mod.rs` | KV、索引、模型、embedding、DB、消息存储和配置的 builder 装配入口；异步 `build()` 校验依赖。 |
| 存储 SPI 精选导出 | `crates/core/src/store.rs` 的 `pub use` | 公开 DB、KV、Message、MemoryIndex、Vector 的 trait、DTO 和默认后端；不公开内部实现模块。完整类型清单见专页 §1.1。 |
| 记忆事件重导出 | `crates/core/src/memory/long_term/mod.rs` 的 `MemoryEvent` / `MemoryEventPayload` / `MemoryEventSink` | 在长期记忆入口增加便利路径，保留 `memory::memory_events` 旧路径。 |
| Java `LongTermMemory` / `Builder.inMemory()` | `crates/ffi/jni/java/com/openjiuwen/core/memory/LongTermMemory.java` | 增加 17 个实例方法和内存后端选择；保持既有 SQLite 与检索接口。完整方法表见专页 §2.1。 |
| JNI `operate` | `crates/ffi/jni/java/com/openjiuwen/jni/JniLongTermMemory.java`；`crates/ffi/jni/src/long_term_memory.rs` | JSON 操作分发；保留旧类不含 `operate` 时的三方法注册兼容性。 |
