# OpenJiuwen Rust API（JNI）文档

本文档面向 Java 和 Android 宿主，说明 `openjiuwen-jni` 如何把 Rust Core 能力暴露为 `com.openjiuwen.*` API。纯 Rust 应用请先阅读 [OpenJiuwen Rust API 文档](<OpenJiuwen Rust API 文档.md>)；本文件不介绍 JNI native 符号的直接调用方式。

## 1. 对外接口

### Android 档位可用性

本文的完整接口清单以桌面默认 Full / Android Full 为准。Android AAR 使用
`crates/ffi/jni/scripts/android/android-build.conf` 的 `core_profile` 同时裁剪 Core、JNI 和 Java API：

| 最低档位 | 可用接口范围 | 档位 API 汇总 |
| --- | --- | --- |
| L0 | ReAct、OpenAI 兼容模型、本地工具、上下文、基础 Session 与 Runner、SysOperation | [L0_api.md](jni/L0/L0_api.md) |
| cockipt_device | L0 加自定义模型、SQLite、长期记忆、宿主 Embedding、本地 Multi-Agent / Duplex（含 MCP）；排除 A2A、Redis / store-net、memory-external、DashScope·IA、REST、Workflow 执行 | [cokpit_device_api.md](jni/cokpit_device/cokpit_device_api.md) |
| 标准 L1 | 转发 Rust Core L1；增加 DashScope / Inference Affinity、A2A 基础客户端、`Builder.embedding(...)`、REST、Redis / HTTP 存储与外部记忆 | [L1_api.md](jni/L1/L1_api.md) |
| L2 / Full | 全量 Core；增加 Controller、全量 Duplex、Workflow、多智能体、A2A 服务端、远程 Agent 挂载与流式调用 | [L2_api.md](jni/L2/L2_api.md) |

JNI 标准 `l0/l1/l2/full` 与 Rust Core 同名预设一致，`cockipt_device` 仅在 JNI 定义。
Core feature 不表示已有完整的 Java 包装；本接口清单以实际 Java / JNI 能力为准。
低档位不包含高档位类型或共享类的越档成员；`Runner.runWorkflow` 等仅在 L2 / Full 提供。
A2A 发现 / 卡片转换 / 取消从标准 L1 起可用，`A2aCapableRemoteAgent` 及流式工厂仍需 L2 / Full。
设备档不含 `LongTermMemory.Builder.embedding(...)`，JSON 传入 embedding 会返回配置错误；可改用宿主 Embedding 回调。
SysOperation 和进程内 `RedisStore` 包装在全部档位保留；后者不代表网络 Redis 后端。
Android Java 模型客户端受 `java.net.http` 平台限制，模型调用应走 JNI。
越档 Java 引用在编译期失败，动态配置仍需符合 Core 能力；切换档位须重新编译调用方。
配置与迁移见 [JNI 编译特性与功能裁剪](../../../architecture/rust编译特性与功能裁剪/JNI编译特性与功能裁剪.md)。
按档位核对公开面时优先阅读上表「档位 API 汇总」。

下表列出 Java/JNI 应用允许直接使用的全部公开类型。`com.openjiuwen.jni.*`、`native_*` 方法、Rust handle 和 JNI 注册表属于内部桥接实现，不在对外接口范围内。

### 1.1 功能接口

#### 1.1.1 核心模块

核心模块是 Java/JNI 应用的默认使用入口。应用通常通过 `Runner` 和 `ResourceMgr` 完成运行时启停、资源注册与 Agent 调用，通过 LLM、Tool 和 MCP 接口接入模型及工具，并按需使用 `ContextEngine`、Session 和 Controller 管理上下文、会话与任务执行。日志和异常接口用于统一记录运行状态及处理框架错误。除明确标注为抽象类或 SPI 的扩展点外，应用应直接调用这些公开接口，不应继承具体实现类或访问 JNI 内部桥接对象。

| 类别 | 模块名称 | 类路径 | 类的说明 |
| --- | --- | --- | --- |
| 核心模块 | Runner | `com.openjiuwen.core.runner.Runner` | 运行时总入口 |
| 核心模块 | Runner | `com.openjiuwen.core.runner.resourcemanager.ResourceMgr` | 全局资源仓库 |
| 核心模块 | LLM | `com.openjiuwen.core.foundation.llm.Model` | LLM 调用入口 |
| 核心模块 | LLM | `com.openjiuwen.core.foundation.llm.Model.ModelClientFactory` | 模型客户端工厂 |
| 核心模块 | LLM | `com.openjiuwen.core.foundation.llm.model_clients.BaseModelClient` | 模型客户端抽象基类 |
| 核心模块 | LLM | `com.openjiuwen.core.foundation.llm.output_parsers.BaseOutputParser` | LLM 输出解析器基类 |
| 核心模块 | Agent Rail | `com.openjiuwen.core.singleagent.rail.AgentRail` | Agent 执行拦截基类 |
| 核心模块 | ContextEngine | `com.openjiuwen.core.context.ContextEngine` | 上下文引擎 |
| 核心模块 | ContextEngine | `com.openjiuwen.core.context.ModelContext` | 模型调用上下文 |
| 核心模块 | ContextEngine | `com.openjiuwen.core.context.processor.ContextProcessor` | 上下文处理器接口 |
| 核心模块 | ContextEngine | `com.openjiuwen.core.context.context.ContextUtils` | 上下文工具类 |
| 核心模块 | Session | `com.openjiuwen.core.session.AgentSessionApi` | 会话顶层 API |
| 核心模块 | Controller | `com.openjiuwen.core.controller.modules.TaskExecutor` | Task 执行器基类 |
| 核心模块 | Controller | `com.openjiuwen.core.controller.schema.Task` | 任务数据接口 |
| 核心模块 | Controller | `com.openjiuwen.core.controller.schema.DataFrame` | 流式输出数据帧 |
| 核心模块 | MCP | `com.openjiuwen.core.foundation.tool.mcp.McpClient` | MCP 客户端接口 |
| 核心模块 | MCP | `com.openjiuwen.core.foundation.tool.mcp.McpClientFactory` | MCP 客户端工厂 |
| 核心模块 | MCP | `com.openjiuwen.core.foundation.tool.mcp.McpClientProvider` | MCP 客户端 SPI |
| 核心模块 | Tool | `com.openjiuwen.core.foundation.tool.Tool` | Tool 顶层抽象 |
| 核心模块 | Tool | `com.openjiuwen.core.foundation.tool.function.LocalFunction` | 本地函数工具 |
| 核心模块 | Logging | `com.openjiuwen.core.common.logging.Loggers` | 日志工厂 |
| 核心模块 | Exception | `com.openjiuwen.core.common.exception.BaseError` | 异常基类 |
| 核心模块 | Exception | `com.openjiuwen.core.common.exception.ErrorHelper` | 异常工具类 |

#### 1.1.2 扩展模块

扩展模块主要用于 Duplex Agent、远程 Agent 和 A2A 协作等高级场景。构建双工 Agent 时使用 `DuplexReActAgent`、`DuplexAgentStream`、`DuplexControllerConfig` 及任务级 Session；涉及远程委派和 A2A 服务时使用 `A2aCapableRemoteAgent`、`AgentCardResolver` 和 `OpenJiuwenA2aServer`。标记为“必选”的接口是对应场景的标准入口，标记为“场景”的接口只在跨会话历史、后台 MCP 结果、Matcher 快速路由或多实例任务存储等需求出现时使用。扩展对象持有连接、线程或后台任务时，应用必须在生命周期结束时显式释放相关资源。

| 类别 | 模块名称 | 类路径 | 类的说明 |
| --- | --- | --- | --- |
| 扩展模块·必选 | Runner | `com.openjiuwen.core.runner.drunner.remoteclient.A2aCapableRemoteAgent` | A2A 远程 Agent 契约 |
| 扩展模块·场景 | ContextEngine | `com.openjiuwen.core.context.SessionHistoryLoader` | 跨会话或冷启动时加载历史消息 |
| 扩展模块·必选 | Session | `com.openjiuwen.core.session.TaskScopedAgentSessionApi` | 双工任务级会话实现 |
| 扩展模块·必选 | Duplex Agent | `com.openjiuwen.core.duplexagent.DuplexReActAgent` | 双工 Agent 入口 |
| 扩展模块·必选 | Duplex Agent | `com.openjiuwen.core.duplexagent.DuplexAgentStream` | 双工流式门面 |
| 扩展模块·必选 | Duplex Agent | `com.openjiuwen.core.duplexagent.DuplexAgentTurnRuntime` | 单 Agent duplex turn 运行时（接管与迟到结果合并） |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.DuplexVoiceRuntime` | 本地语音轮次管理和事件回调 |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.sessionloop.SessionEngine` | [会话、协议和工具端口](jni/duplexagent/session_engine.md) |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.DuplexVoiceRuntime.Listener` | 接收异步语音事件 |
| 扩展模块·必选 | Duplex Agent | `com.openjiuwen.core.duplexagent.DuplexAsyncDelegationHandoff` | A2A settle 门面 |
| 扩展模块·必选 | Duplex Agent | `com.openjiuwen.core.duplexagent.DuplexDelegationSession` | 会话级委派 API |
| 扩展模块·必选 | Duplex Agent | `com.openjiuwen.core.duplexagent.DuplexGatedToolKeys` | 门控协议常量及判断工具 |
| 扩展模块·必选 | Duplex Agent | `com.openjiuwen.core.duplexagent.DuplexRoundContext` | ReAct 线程本地状态 |
| 扩展模块·场景 | Duplex Agent | `com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskResultSink` | 向界面补推 MCP 后台任务结果 |
| 扩展模块·场景 | Duplex Agent | `com.openjiuwen.core.duplexagent.matcher.AbstractTaskMatcher` | 在 LLM 路由前执行 Matcher 快路径 |
| 扩展模块·场景 | Duplex Agent | `com.openjiuwen.core.duplexagent.matcher.MatcherToolCallUtils` | 为 Matcher 构造 ToolCall |
| 扩展模块·场景 | Duplex Agent | `com.openjiuwen.core.duplexagent.schema.BackgroundCompletionQueryFormatter` | 格式化 U* 后台完成播报 |
| 扩展模块·场景 | Duplex Agent | `com.openjiuwen.core.duplexagent.schema.InFlightSyntheticTaFormatter` | 格式化 in-flight 占位内容 |
| 扩展模块·必选 | A2A | `com.openjiuwen.extensions.a2a.client.discovery.card.AgentCardResolver` | Agent Card 发现 SPI |
| 扩展模块·必选 | A2A | `com.openjiuwen.extensions.a2a.JiuwenA2aExtensionBootstrap` | A2A 扩展启动引导 |
| 扩展模块·必选 | A2A | `com.openjiuwen.extensions.a2a.server.OpenJiuwenA2aServer` | A2A HTTP 服务端 |
| 扩展模块·场景 | A2A | `com.openjiuwen.extensions.a2a.server.tasks.A2aTaskStore` | 多实例 A2A 服务的跨 Pod 任务存储 |

### 1.2 数据结构

#### 1.2.1 核心模块

| 类别 | 模块名称 | 类路径 | 类的说明 |
| --- | --- | --- | --- |
| 核心模块 | Runner | `com.openjiuwen.core.runner.base.Result` | 运行结果 |
| 核心模块 | Runner | `com.openjiuwen.core.runner.base.TagMatchStrategy` | 标签匹配策略 |
| 核心模块 | LLM | `com.openjiuwen.core.foundation.llm.schema.ModelClientConfig` | 模型客户端配置 |
| 核心模块 | LLM | `com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig` | 请求级推理参数 |
| 核心模块 | LLM | `com.openjiuwen.core.foundation.llm.schema.BaseMessage` | 消息基类 |
| 核心模块 | LLM | `com.openjiuwen.core.foundation.llm.schema.UserMessage` | 用户消息 |
| 核心模块 | LLM | `com.openjiuwen.core.foundation.llm.schema.AssistantMessage` | AI 助手消息 |
| 核心模块 | LLM | `com.openjiuwen.core.foundation.llm.schema.AssistantMessageChunk` | 流式消息分片 |
| 核心模块 | LLM | `com.openjiuwen.core.foundation.llm.schema.UsageMetadata` | Token 用量 |
| 核心模块 | LLM | `com.openjiuwen.core.foundation.llm.schema.ToolCall` | 工具调用描述 |
| 核心模块 | LLM | `com.openjiuwen.core.foundation.llm.schema.ToolMessage` | 工具返回消息 |
| 核心模块 | LLM | `com.openjiuwen.core.foundation.llm.schema.SystemMessage` | 系统消息 |
| 核心模块 | Agent | `com.openjiuwen.core.singleagent.schema.AgentCard` | Agent 能力卡片 |
| 核心模块 | Agent | `com.openjiuwen.core.singleagent.agents.ReActAgentConfig` | ReAct Agent 配置 |
| 核心模块 | Agent Rail | `com.openjiuwen.core.singleagent.rail.AgentCallbackContext` | 回调上下文 |
| 核心模块 | Agent Rail | `com.openjiuwen.core.singleagent.rail.ModelCallInputs` | 模型调用输入 |
| 核心模块 | Agent Rail | `com.openjiuwen.core.singleagent.rail.ToolCallInputs` | 工具调用输入 |
| 核心模块 | ContextEngine | `com.openjiuwen.core.context.ContextEngine.ProcessorSpec` | 处理器规格 |
| 核心模块 | Session | `com.openjiuwen.core.session.stream.StreamMode` | 流式模式枚举 |
| 核心模块 | Session | `com.openjiuwen.core.session.stream.OutputSchema` | 输出格式定义 |
| 核心模块 | Controller | `com.openjiuwen.core.controller.modules.TaskExecutorDependencies` | 执行器依赖 |
| 核心模块 | Controller | `com.openjiuwen.core.controller.schema.TaskStatus` | 任务状态枚举 |
| 核心模块 | Controller | `com.openjiuwen.core.controller.schema.ControllerOutputChunk` | 输出分片 |
| 核心模块 | Controller | `com.openjiuwen.core.controller.schema.ControllerOutputPayload` | 输出载荷 |
| 核心模块 | Controller | `com.openjiuwen.core.controller.schema.Event` | 控制器事件 |
| 核心模块 | Controller | `com.openjiuwen.core.controller.schema.EventType` | 事件类型枚举 |
| 核心模块 | Controller | `com.openjiuwen.core.controller.schema.ControllerOutput` | 控制器输出 |
| 核心模块 | MCP | `com.openjiuwen.core.foundation.tool.mcp.McpServerConfig` | MCP 服务器配置 |
| 核心模块 | MCP | `com.openjiuwen.core.foundation.tool.mcp.McpToolCard` | MCP 工具卡片 |
| 核心模块 | Tool | `com.openjiuwen.core.foundation.tool.schema.ToolInfo` | 工具元信息 |
| 核心模块 | Tool | `com.openjiuwen.core.foundation.tool.ToolCard` | 工具卡片 |
| 核心模块 | Exception | `com.openjiuwen.core.common.exception.StatusCode` | 状态码枚举 |

#### 1.2.2 扩展模块

| 类别 | 模块名称 | 类路径 | 类的说明 |
| --- | --- | --- | --- |
| 扩展模块 | Agent Rail | `com.openjiuwen.core.singleagent.rail.ToolCallInputsWithMeta` | 带 `_meta` 的工具调用输入 |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskProgressPayload` | MCP 异步任务进度 DTO |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.base.DuplexControllerConfig` | 双工控制器开关配置 |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.matcher.MatchContext` | Matcher 输入上下文 |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.matcher.MatchResult` | Matcher 返回结果 |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig` | ReAct 运行时配置 |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.schema.BackgroundDelegationCompletionPayload` | 后台委派完成载荷 |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.schema.SyntheticTaContent` | 合成 T_A_ 文案 |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.schema.PendingRemoteView` | 挂起委派只读视图 |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.stream.AgentStreamEvent` | 双工流式事件体 |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.stream.AgentStreamEventType` | 双工流式事件类型枚举 |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.DuplexAgentTurnRuntime.TurnHandle` | 单 Agent turn 句柄（turnId + 状态） |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.DuplexVoiceRuntime.Config` | 语音模型、工具和音频缓冲配置 |
| 扩展模块 | MCP | `com.openjiuwen.core.foundation.tool.mcp.task.McpTaskStatusMessages` | MCP 任务状态文案 |
| 扩展模块 | MCP | `com.openjiuwen.core.foundation.tool.mcp.task.McpTaskToolCard` | MCP 任务工具卡片 |

## 2. Java 核心功能 API

本章只解释第 1.1.1 节列出的 Java 核心功能 API。表格中的函数签名以 `openjiuwen-jni` 当前源码为准；`Object`、`Map` 和 `Iterator` 等类型用于承载 JNI JSON 边界数据。除特别说明外，调用失败会通过 `BaseError` 或其子类抛出。

### 2.1 Runner 与 ResourceMgr

#### 2.1.1 Runner

类路径：`com.openjiuwen.core.runner.Runner`

| 函数接口 | 返回值 | 说明 |
| --- | --- | --- |
| `resourceMgr()` | `ResourceMgr` | 获取进程级资源管理器单例。 |
| `start()` / `stop()` | `boolean` | 启动或停止 Rust Runner；应用退出前调用 `stop()`。 |
| `runAgent(agent, inputs, session, context[, envs])` | `Object` | 执行 Agent。`agent` 可为 id 或 Java Agent，`inputs` 为 Map、List 或 JSON 兼容对象。 |
| `runAgentStreaming(agent, inputs, session, context, streamModes[, envs])` | `Iterator<Object>` | 执行 Agent 并返回流式输出。 |
| `runAgentStreamingAsync(...)` | `Flux<Object>` | 将流式执行结果包装为 Reactor Flux。 |
| `generateWorkflowKey(workflowId, workflowVersion)` | `String` | 生成工作流缓存键。 |
| `release(sessionId)` | `void` | 释放会话检查点和流资源。 |
| `setConfig(RunnerConfig)` / `getConfig()` | `void` / `RunnerConfig` | 设置或读取 Runner 全局配置。 |
| `runWorkflow*` / `runAgentGroup*` | 不支持 | 当前执行引擎未下沉到 Rust，调用会抛出 `UnsupportedOperationException`。 |

#### 2.1.2 ResourceMgr

类路径：`com.openjiuwen.core.runner.resourcemanager.ResourceMgr`

| 函数接口 | 返回值 | 说明 |
| --- | --- | --- |
| `addAgent(AgentCard, Supplier, tag)` | `Result<AgentCard>` | 注册 Agent 工厂，执行时按需创建实例。 |
| `getAgent(agentId[, tag, TagMatchStrategy])` | `Object` | 按 id 和可选标签获取 Agent。 |
| `removeAgent(agentId, tag, strategy, skipMissingTag)` | `Object` | 删除 Agent。 |
| `addTool(Tool, tag)` / `getTool(toolId[, tag, strategy])` | `void` / `Tool` | 注册并查找 Tool。 |
| `listTools()` / `removeTool(...)` | `List<Tool>` / `Object` | 列出或删除 Tool。 |
| `addMcpServer(config, tag, expiryTime)` | `List<Result<String>>` | 注册、连接 MCP Server 并同步工具。 |
| `getMcpTool(name, serverId, serverName, tag, strategy)` | `Object` | 按工具名和 MCP Server 信息查找 MCP 工具。 |
| `refreshMcpServer(...)` / `removeMcpServer(...)` | `List<Result<String>>` | 刷新或删除 MCP Server。 |
| `addSysOperation(card, tag)` | `Result<SysOperationCard>` | 注册系统操作能力。 |
| `getSysOperation(...)` / `getSysOpToolCards(...)` | `Object` | 获取系统操作实例或工具卡片。 |

### 2.2 LLM 功能 API

#### 2.2.1 Model

类路径：`com.openjiuwen.core.foundation.llm.Model`

| 函数接口 | 返回值 | 说明 |
| --- | --- | --- |
| `Model(ModelClientConfig, ModelRequestConfig)` | `Model` | 创建模型门面。 |
| `registerFactory(ModelClientFactory)` | `void` | 注册模型 Provider 工厂。 |
| `getModelClientConfig()` / `getModelConfig()` | 配置对象 | 获取连接级和请求级配置。 |
| `invoke(messages, tools, temperature, topP, model, maxTokens, stop, outputParser, timeout, kwargs)` | `AssistantMessage` | 同步调用模型。 |
| `stream(messages, tools, temperature, topP, model, maxTokens, stop, outputParser, timeout, kwargs)` | `Iterator<AssistantMessageChunk>` | 流式调用模型。 |
| `generateImage(messages, model, kwargs)` | `ImageGenerationResponse` | 图像生成。 |
| `generateSpeech(messages, model, kwargs)` | `AudioGenerationResponse` | 语音生成。 |
| `generateVideo(messages, model, kwargs)` | `VideoGenerationResponse` | 视频生成。 |

#### 2.2.2 BaseModelClient、BaseOutputParser 与 ModelClientFactory

- 类路径：`com.openjiuwen.core.foundation.llm.model_clients.BaseModelClient`
- 类路径：`com.openjiuwen.core.foundation.llm.output_parsers.BaseOutputParser`
- 类路径：`com.openjiuwen.core.foundation.llm.Model.ModelClientFactory`

| 类 | 函数接口 | 返回值 | 说明 |
| --- | --- | --- | --- |
| `BaseModelClient` | `invoke(...)` / `stream(...)` | `AssistantMessage` / `Iterator<AssistantMessageChunk>` | 自定义模型客户端必须实现同步和流式调用。 |
| `BaseModelClient` | `generateImage(...)` / `generateSpeech(...)` / `generateVideo(...)` | 对应响应类型 | 按需实现多媒体生成。 |
| `BaseOutputParser` | `parse(inputs)` / `streamParse(inputs)` | `Object` / `Iterator<Object>` | 将模型输出转换为业务对象。 |
| `ModelClientFactory` | `create(requestConfig, clientConfig)` | `BaseModelClient` | 创建具体 Provider 客户端。 |

### 2.3 ContextEngine 与 ModelContext

#### 2.3.1 ContextEngine

类路径：`com.openjiuwen.core.context.ContextEngine`

| 函数接口 | 返回值 | 说明 |
| --- | --- | --- |
| `ContextEngine([config])` | `ContextEngine` | 创建默认或指定配置的上下文引擎。 |
| `createContext(contextId, session)` | `ModelContext` | 为会话创建上下文。 |
| `getContext(contextId[, sessionId])` | `ModelContext` | 获取已有上下文。 |
| `saveContexts(session, contextIds)` | `void` | 保存指定上下文。 |
| `registerProcessor(type, class/factory)` | `void` | 注册上下文处理器。 |
| `getProcessorClass(processorType)` | `Class` | 查询处理器类型。 |

#### 2.3.2 ModelContext、ContextProcessor 与 ContextUtils

- 类路径：`com.openjiuwen.core.context.ModelContext`
- 类路径：`com.openjiuwen.core.context.processor.ContextProcessor`
- 类路径：`com.openjiuwen.core.context.context.ContextUtils`

| 类 | 函数接口 | 返回值 | 说明 |
| --- | --- | --- | --- |
| `ModelContext` | `size()` / `getMessages([size, withHistory])` | `int` / `List<BaseMessage>` | 查询消息数量或读取消息。 |
| `ModelContext` | `setMessages(messages[, withHistory])` / `addMessages(messages/message)` | `void` / `List<BaseMessage>` | 替换或追加消息。 |
| `ModelContext` | `popMessages(size, withHistory)` / `clearMessages(withHistory)` | `List<BaseMessage>` / `void` | 移除消息或清空上下文。 |
| `ModelContext` | `compressContext([processorTypes, kwargs])` | `String` | 使用处理器压缩上下文。 |
| `ModelContext` | `getContextWindow([processorTypes, kwargs])` | `ContextWindow` | 获取模型调用窗口。 |
| `ModelContext` | `statistic()` / `sessionId()` / `contextId()` | `ContextStats` / `String` | 获取统计信息、会话 id 和上下文 id。 |
| `ModelContext` | `workspaceDir()` / `sysOperation()` / `tokenCounter()` / `reloaderTool()` | 对应类型 | 获取工作区、系统操作、Token 计数器和重载工具。 |
| `ContextProcessor` | `triggerAddMessages` / `onAddMessages` | `boolean` / `ProcessResult` | 控制消息追加前的拦截和处理。 |
| `ContextProcessor` | `triggerGetContextWindow` / `onGetContextWindow` | `boolean` / `ProcessResult` | 控制上下文窗口生成前的拦截和处理。 |
| `ContextProcessor` | `loadState(state)` / `saveState()` | `void` / `Map` | 持久化处理器状态。 |
| `ContextProcessor` | `processorType()` / `getConfig()` | `String` / `T` | 获取处理器类型和配置。 |
| `ContextUtils` | `replaceMessages(messages, targetMessages, startIndex, endIndex)` | `List<BaseMessage>` | 替换消息闭区间 `[startIndex, endIndex]`。 |

### 2.4 AgentSessionApi

类路径：`com.openjiuwen.core.session.AgentSessionApi`

| 函数接口 | 返回值 | 说明 |
| --- | --- | --- |
| `AgentSessionApi(sessionId[, envs, card, streamModes])` / `create(...)` | `AgentSessionApi` | 创建一次执行会话。 |
| `getSessionId()` / `getEnv(key[, defaultValue])` / `getEnvs()` | `String` / `Object` / `Map` | 获取会话 id 和环境参数。 |
| `getAgentId()` / `getAgentName()` / `getAgentDescription()` | `String` | 获取 Agent 卡片信息。 |
| `updateState(data)` / `getState(key)` / `dumpState()` | `void` / `Object` / `Map` | 更新、读取和导出会话状态。 |
| `writeStream(data)` / `writeCustomStream(data)` / `writeTraceStream(data)` | `void` | 写入标准、自定义和 Trace 事件。 |
| `streamIterator()` / `streamOutput(consumer)` | `Iterator<Object>` / `void` | 消费流式输出。 |
| `preRun(inputs)` / `postRun()` / `resetRunState()` | `void` | 管理执行前后状态。 |
| `createWorkflowSession()` / `interact(value)` | `WorkflowSessionApi` / `void` | 创建工作流子会话或写入交互值。 |

### 2.5 Controller、TaskExecutor 与 DataFrame

#### 2.5.1 TaskExecutor

类路径：`com.openjiuwen.core.controller.modules.TaskExecutor`

| 函数接口 | 返回值 | 说明 |
| --- | --- | --- |
| `TaskExecutor(TaskExecutorDependencies)` | `TaskExecutor` | 注入 Controller、ContextEngine、TaskManager 和事件队列。 |
| `executeAbility(taskId, session)` | `Iterator<ControllerOutputChunk>` | 执行任务并返回输出分片。 |
| `canPause(taskId, session)` / `pause(taskId, session)` | `PauseCheckResult` / `boolean` | 检查并执行暂停。 |
| `canCancel(taskId, session)` / `cancel(taskId, session)` | `CancelCheckResult` / `boolean` | 检查并执行取消。 |

#### 2.5.2 Task 与 DataFrame

- 类路径：`com.openjiuwen.core.controller.schema.Task`
- 类路径：`com.openjiuwen.core.controller.schema.DataFrame`

| 类 | 函数接口 | 返回值 | 说明 |
| --- | --- | --- | --- |
| `Task` | `Task()` / `Task(sessionId, taskId, taskType)` | `Task` | 创建任务。 |
| `Task` | `copy()` / `validate()` | `Task` / `void` | 复制并校验任务。 |
| `Task` | `get*` / `set*` | 对应字段 | 读写 sessionId、taskId、taskType、description、priority、inputs、outputs、status、contextId、metadata 等字段。 |
| `Task` | `toMap()` / `fromMap(map)` | `Map` / `Task` | 在 Java 对象和 Map 之间转换。 |
| `DataFrame` | `getType()` | `String` | 获取 text、file 或 json 类型。 |
| `DataFrame.TextDataFrame` | `TextDataFrame(text)` | `DataFrame` | 创建文本输出帧。 |
| `DataFrame.FileDataFrame` | `FileDataFrame(name, mimeType[, bytes, uri])` | `DataFrame` | 创建文件输出帧。 |
| `DataFrame.JsonDataFrame` | `JsonDataFrame(data)` | `DataFrame` | 创建 JSON 输出帧。 |

### 2.6 Tool 与 MCP

#### 2.6.1 Tool 与 LocalFunction

- 类路径：`com.openjiuwen.core.foundation.tool.Tool`
- 类路径：`com.openjiuwen.core.foundation.tool.function.LocalFunction`

| 类 | 函数接口 | 返回值 | 说明 |
| --- | --- | --- | --- |
| `Tool` | `getCard()` | `ToolCard` | 获取工具元数据。 |
| `Tool` | `invoke(inputs[, kwargs])` | `Object` | 执行工具并返回结果。 |
| `Tool` | `stream(inputs[, kwargs])` | `Iterator<Object>` | 执行工具并返回增量结果。 |
| `LocalFunction` | `LocalFunction(ToolCard, Function<Map<String,Object>,Object>)` | `LocalFunction` | 将 Java Function 包装成 Tool。 |
| `LocalFunction` | `getFunc()` | `Function` | 获取被包装的 Java 函数。 |

#### 2.6.2 McpClient、McpClientFactory 与 McpClientProvider

- 类路径：`com.openjiuwen.core.foundation.tool.mcp.McpClient`
- 类路径：`com.openjiuwen.core.foundation.tool.mcp.McpClientFactory`
- 类路径：`com.openjiuwen.core.foundation.tool.mcp.McpClientProvider`

| 类 | 函数接口 | 返回值 | 说明 |
| --- | --- | --- | --- |
| `McpClient` | `connect([retryTimes, timeout])` / `disconnect([timeout])` | `boolean` | 连接或断开 MCP Server。 |
| `McpClient` | `listTools([timeout])` | `List<Object>` | 获取工具列表。 |
| `McpClient` | `callTool(toolName, arguments[, timeout])` | `Object` | 调用 MCP 工具。 |
| `McpClient` | `getToolInfo(toolName[, timeout])` / `getServerPath()` | `Optional<Object>` / `String` | 查询工具信息或 Server 路径。 |
| `McpClient` | `setToolsChangeListener(listener)` | `void` | 注册工具列表变化监听器。 |
| `McpClientFactory` | `register(type, provider)` / `hasProvider(type)` | `void` / `boolean` | 注册或查询传输 Provider。 |
| `McpClientFactory` | `create(McpServerConfig)` | `McpClient` | 创建 MCP 客户端。 |
| `McpClientProvider` | `typeName()` / `create(config)` | `String` / `McpClient` | 声明传输类型并创建客户端。 |

### 2.7 AgentRail、日志与异常

#### 2.7.1 AgentRail

类路径：`com.openjiuwen.core.singleagent.rail.AgentRail`

AgentRail 是允许继承的回调扩展点，用于在 Agent、模型和工具执行前后插入业务逻辑。

| 函数接口 | 返回值 | 说明 |
| --- | --- | --- |
| `getPriority()` / `setPriority(priority)` | `int` / `void` | 获取或设置 Rail 优先级。 |
| `getTools()` / `getSkills()` | `List<ToolCard>` / `List<Object>` | 声明 Rail 附带的工具和技能。 |
| `init(agent)` / `uninit(agent)` | `void` | Agent 初始化和销毁钩子。 |
| `beforeInvoke` / `afterInvoke` | `void` | Agent 调用前后钩子。 |
| `beforeModelCall` / `afterModelCall` | `void` | 模型调用前后钩子。 |
| `onModelException(ctx)` | `void` | 模型异常钩子。 |
| `beforeToolCall` / `afterToolCall` | `void` | 工具调用前后钩子。 |
| `onToolException(ctx)` | `void` | 工具异常钩子。 |
| `getCallbacks()` | `Map<AgentCallbackEvent, Consumer<AgentCallbackContext>>` | 获取回调映射。 |

#### 2.7.2 Loggers、BaseError 与 ErrorHelper

- 类路径：`com.openjiuwen.core.common.logging.Loggers`
- 类路径：`com.openjiuwen.core.common.exception.BaseError`
- 类路径：`com.openjiuwen.core.common.exception.ErrorHelper`

| 类 | 函数接口 | 返回值 | 说明 |
| --- | --- | --- | --- |
| `Loggers` | `RUNNER`、`AGENT`、`LLM`、`TOOL`、`MCP` 等 | `LoggerProtocol` | 按模块输出日志；LoggerProtocol 提供 debug、info、warning、error、exception、setLevel、getConfig 和 reconfigure。 |
| `BaseError` | `BaseError(status[, params])` | `BaseError` | 创建带 StatusCode 和模板参数的框架异常。 |
| `BaseError` | `toMap()` / `toJson()` | `Map` / `String` | 转换为结构化 Map 或 JSON。 |
| `BaseError` | `getStatus()` / `getCode()` / `getParams()` / `getDetails()` | 对应字段 | 获取错误状态、编码、参数和详情。 |
| `BaseError` | `isRecoverable()` / `isFatal()` | `boolean` | 判断错误是否可恢复或致命。 |
| `ErrorHelper` | `buildError(status[, kvPairs])` | `BaseError` | 构造异常但不立即抛出。 |
| `ErrorHelper` | `raiseError(status[, details])` | 不返回 | 立即抛出 BaseError。 |
| `ErrorHelper` | `systemError` / `validateError` / `terminate` | 不返回 | 分别抛出 FrameworkError、ValidationError 或 Termination。 |

### 2.8 长期记忆

应用入口为 `com.openjiuwen.core.memory.LongTermMemory`，实现 `AutoCloseable`。通过 builder 选择 SQLite 或 `inMemory()`，配置模型和可选 embedding；实例提供用户记忆与摘要检索、分页、计数、变量管理、记忆删除与更新、消息历史和 scope 配置管理。

完整签名、返回语义、参数边界、脱敏规则、SQLite/向量索引持久化边界和资源释放约定见 [LongTermMemory 接口](jni/memory/long_term_memory.md)。低层 JSON 入口 `JniLongTermMemory.operate(...)` 供绑定实现使用；旧版 SDK 的 `create/search/destroy` 继续兼容。

## 3. Duplex Agent 扩展模块 API

本章重点说明 Duplex Agent、异步 MCP、A2A 委派和双工流式交互使用的扩展接口。接口按使用场景组织，实际可用范围以构建档位为准。

应用只应使用本章列出的公开门面和 SPI。`DuplexAbilityManager`、`DuplexDelegationRails`、内部 delegation store、JNI handle 及 `com.openjiuwen.jni.*` 不属于应用接口。

### 3.1 场景与接口组合

| 使用场景 | 必要接口 | 说明 |
| --- | --- | --- |
| 基础 Duplex Agent | `DuplexReActAgent`、`ReactRuntimeConfig`、`DuplexControllerConfig`、`TaskScopedAgentSessionApi` | 构建双工 Agent、配置控制器并提供任务级会话。 |
| 语音双工 | `DuplexVoiceRuntime`、`Config`、`Listener` | 从已注册的智能体创建本地语音运行时。 |
| 带过程标签的流式输出 | `DuplexAgentStream`、`AgentStreamEvent`、`AgentStreamEventType` | 输出模型、工具和 Agent 生命周期事件。 |
| Matcher 快速路由 | `AbstractTaskMatcher`、`MatchContext`、`MatchResult`、`MatcherToolCallUtils` | 在进入 LLM 前将请求路由到固定任务或 ToolCall。 |
| 异步 MCP 结果补推 | `McpAsyncTaskResultSink`、`McpAsyncTaskProgressPayload` | 主对话结束后继续向 UI 推送后台进度和结果。 |
| 后台委派与恢复 | `DuplexAsyncDelegationHandoff`、`DuplexDelegationSession`、`DuplexGatedToolKeys`、`DuplexRoundContext` | 管理 MCP/A2A 任务映射、挂起状态、门控恢复和轮次状态。 |
| 后台完成播报 | `BackgroundCompletionQueryFormatter`、`BackgroundDelegationCompletionPayload` | 委派完成后生成新的合成用户请求并再次进入 ReAct。 |
| 在途任务被打断 | `InFlightSyntheticTaFormatter`、`SyntheticTaContent` | 生成合成 Tool/Assistant 消息，闭合被打断的历史轮次。 |
| A2A 远程 Agent | `A2aCapableRemoteAgent`、`AgentCardResolver`、`JiuwenA2aExtensionBootstrap` | 初始化扩展、发现 AgentCard 并调用远程 Agent。 |
| A2A 服务端 | `OpenJiuwenA2aServer`、`A2aTaskStore` | 对外提供 AgentCard、JSON-RPC 和持久化任务服务。 |

### 3.2 Duplex 功能接口

| 类路径 | 主要接口 | 作用 | 使用条件 |
| --- | --- | --- | --- |
| `com.openjiuwen.core.context.SessionHistoryLoader` | `load(agentId, sessionId)`、`load(agentId, sessionId, session)` | 在新 Session 尚无持久化上下文时加载跨会话历史。通过 `ReactRuntimeConfig.Builder.sessionHistoryLoader(...)` 注入；三参数重载可读取 Session 环境。 | 仅跨会话或冷启动灌入历史时需要。 |
| `com.openjiuwen.core.duplexagent.async.api.McpAsyncTaskResultSink` | `publish(sessionId, data)`、`publishError(sessionId, error)`、`close(sessionId)` | 将异步 MCP 进度、最终结果或错误补推给 UI。通过 `DuplexReActAgent.setMcpAsyncTaskResultSink(...)` 挂载。 | UI 需要在主对话结束后继续接收后台结果时必须使用。 |
| `com.openjiuwen.core.duplexagent.DuplexAgentStream` | `prepareStreamingSession(session)`、`hasOutputStream(...)`、`hasAgentEvents(...)`、`replyIdFrom(...)`、`writeToolResultTextDelta(...)`、`isAgentResult(...)` | 双工流式门面，统一处理模型文本、工具增量和 Agent 生命周期事件。 | 需要过程标签、工具增量或 `AGENT_RESULT` 去重时必须使用。 |
| `com.openjiuwen.core.duplexagent.DuplexAsyncDelegationHandoff` | `cancelTask(...)`、`resolveProgressPayload(...)`、`completeSettle(...)`、`registerDeferredSettle(...)`、`refreshBridgeA2aTaskId(...)`、`hasPendingSettle(...)` | 关联 MCP task id 与 A2A task id，并在进度到达时完成 deferred settle。 | 使用异步 A2A 委派、leave-open 或 MCP task bridge 时必须使用。 |
| `com.openjiuwen.core.duplexagent.DuplexDelegationSession` | `pending(session)`、`hasPending(...)`、`upsertPending(...)`、`clearPending(...)`、`parkGatedTool(...)`、`publishBackgroundCompletion(...)`、`hasLiveOpen(...)`、`childConversationId(...)` | 会话级委派门面，管理 pending、gated park、in-flight 和后台完成事件。 | 存在跨 Agent 委派、门控恢复或后台完成播报时必须使用。 |
| `com.openjiuwen.core.duplexagent.DuplexGatedToolKeys` | `isResumeQuery(...)`、`isTaskTrue(...)`、`isGatedResult(...)`、`looksLikeGatedOutput(...)`、`formatGatedOutput(...)`；`RESUME_QUERY`、`META_*` 等常量 | 定义 SA 与远程 Agent 之间的门控工具线协议。 | park、approve、sticky resume 链路必须使用，不能在业务代码复制协议常量。 |
| `com.openjiuwen.core.duplexagent.DuplexRoundContext` | `bindTaskScope(...)`、`clearTaskScope()`、`isBackgroundCompletionRound()`、`getMcpAsyncTaskProgressPayload()`、`remoteProgress*()` | 暴露本轮 ReAct 的线程本地任务、后台轮次和远程进度状态。 | Rail 读取当前轮状态时使用；状态只在绑定线程有效。 |
| `com.openjiuwen.core.duplexagent.matcher.AbstractTaskMatcher` | 构造函数 `AbstractTaskMatcher(matcherId, priority)`；实现 `match(query, context)`；受保护辅助方法 `noMatch()` | Matcher 推荐扩展基类，在 LLM 调用前执行规则路由。 | 需要 Matcher 快路径时使用；`noMatch()` 仅供子类内部调用。 |
| `com.openjiuwen.core.duplexagent.matcher.MatcherToolCallUtils` | `fromMap(id, toolName, args)`、`single(...)` | 将 Matcher 产生的参数转换为框架 `ToolCall`。 | Matcher 需要直接生成工具调用时使用。 |
| `com.openjiuwen.core.duplexagent.DuplexReActAgent` | public：构造函数、`configure(...)`、`registerRail(...)`、`setParallelToolExecutionEnabled(...)`、`setMcpAsyncTaskResultSink(...)`、`executeTools(...)`、`releaseSession(...)`；protected：`addMatcher(...)`、`addTaskExecutor(...)` | Duplex Agent 主入口，组合 ReAct、Matcher、Controller、Rail、工具和流式能力。 | 所有 Duplex Agent 场景的标准入口。应用直接调用 public 门面；自定义子类仅通过标明的 protected 钩子装配 Matcher 或 TaskExecutor。 |
| `com.openjiuwen.core.duplexagent.DuplexAgentTurnRuntime` | `attach(agent)`、`startTurn(sessionId, messageJson, turnId)`、`cancelTurn(turnId)`、`status(turnId)`、`listTurns(sessionId)`、`sweep()` | 单 Agent duplex turn 运行时：把 turn registry 绑定到一个 Agent，新输入接管旧 turn，迟到的 DA/工具结果合并进后继回答。 | 需要单 Agent 多轮接管/合并播报时使用；与团队运行时共用进程级 registry，一个进程只保留一个 `TURN_*` 监听器。 |
| `com.openjiuwen.core.duplexagent.DuplexVoiceRuntime` | `attach`、`setListener`、`start`、`pushAudio`、`onAsrSpeechStarted`、`onAsrFinal`、`onVoiceState`、`state`、`stop`、`close` | 接入宿主音频、识别、工具和播报，详见第 3.4 节。 |
| `com.openjiuwen.core.duplexagent.schema.BackgroundCompletionQueryFormatter` | `format(BackgroundDelegationCompletionPayload)` | 自定义后台委派完成后送入模型的合成用户请求。通过 `ReactRuntimeConfig` 注册。 | 有后台完成播报时使用；未配置时使用框架默认实现。 |
| `com.openjiuwen.core.duplexagent.schema.InFlightSyntheticTaFormatter` | `format(toolName, userQuery)` | 在用户打断在途委派时生成合成 Tool/Assistant 文案。通过 `ReactRuntimeConfig` 注册。 | 启用 in-flight placeholder 或会话原子性时使用。 |
| `com.openjiuwen.core.runner.drunner.remoteclient.A2aCapableRemoteAgent` | `streaming(agentId, description, resolver, streaming)`、`invokeStreaming(inputs, consumer)` | 创建支持 A2A 的远程 Agent，并在调用时消费远程流。 | 注册远程 Agent 或执行 sticky resume 时必须使用。 |
| `com.openjiuwen.core.session.TaskScopedAgentSessionApi` | `builder()`、`create(...)`、`getAttr(...)`、`putAttr(...)`、`reopenStreamIfNeeded()` | 双工任务级 Session 和业务属性载体。 | Duplex 请求入口必须使用；该类为 `final`，不能继承。 |

### 3.3 装配顺序与约束

1. 需要 A2A 时，进程启动阶段先调用 `JiuwenA2aExtensionBootstrap.initialize()`。
2. 创建 `ReActAgentConfig`，再通过 `ReactRuntimeConfig` 注入历史加载器、后台完成 formatter、在途 formatter 和流式开关。
3. 使用 `DuplexReActAgent` 构造 Agent，并调用 `configure(DuplexControllerConfig)` 安装 HOST/WORKER 对应的内部能力。
4. 通过 `Runner.resourceMgr().addAgent(...)` 注册 Agent；Matcher、Rail 和异步结果 sink 通过 Agent 的公开接口挂载。
5. 每次请求创建独立 `TaskScopedAgentSessionApi`，不得存入 static 字段或跨线程复用。
6. 流式调用前使用 `DuplexAgentStream.prepareStreamingSession(...)`；按 `AgentStreamEventType` 消费事件。
7. 会话完成后调用 `Runner.release(sessionId)` 或 `DuplexReActAgent.releaseSession(sessionId)`；A2A Server 和外部连接同时执行对应的 `shutdown()` 或 `close()`。

`DuplexRoundContext` 是线程本地的 round-scoped 状态，切换线程后不可读取；`PendingRemoteView` 是只读视图，业务代码不得绕过 `DuplexDelegationSession` 修改内部 Store；门控协议必须使用 `DuplexGatedToolKeys`，不得在应用中复制常量。

### 3.4 DuplexVoiceRuntime

`com.openjiuwen.core.duplexagent.DuplexVoiceRuntime` 适用于 `cockipt_device`、`l2` 和 `full`。先注册并配置 `DuplexReActAgent`。同一智能体和会话 ID 可在文字与语音调用之间复用历史。宿主负责采集、ASR、DVM 和播报，核心负责轮次、模型请求、工具调用和事件。对应的 [Rust 模块](core/duplexagent/duplexagent.md) 提供可替换的端口。

1. 用 `new DuplexVoiceRuntime.Config(fcEndpoint, fcApiKey, fcModel, fcSystemPrompt)` 设置完整请求地址、可选凭据、模型名和系统提示。地址、模型名、系统提示和 `sessionId` 不能为空。凭据从运行环境读取。调试录音路径 `debugAudioPath` 默认关闭。
2. 调用 `attach(agent, sessionId, config)` 获得句柄。用 `setListener` 接收异步 JSON 事件，回调若需更新界面，请切换到 UI 线程。每个句柄的事件独立分发。
3. 调用 `start()`，使用 `pushAudio(byte[])` 输入 16 kHz 单声道 PCM16，或传入采样率和声道数。每帧必须包含完整采样。开始说话时调用 `onAsrSpeechStarted()` 保留最近 300 毫秒。用 `onAsrFinal(utteranceId, text, rejectionType)` 结束语音段。空标识由 JNI 生成，处理中不要复用同一标识。重复标识会触发错误并保留下一句的录音。`reject` 直接拒识，`multiturn` 和空值进入正常处理。`onVoiceState("interrupt")` 只标记可能的打断。
4. `state()` 返回 `idle`、`listening`、`thinking` 或 `speaking`。`stop()` 取消当前和排队的语音轮、清空缓冲，可重新启动。`close()` 注销监听器并释放句柄，再次操作已关闭的句柄会抛出 `IllegalStateException`。对话结束后另行释放 Agent 会话。

两段语音重叠时，模型拒识会保留上一轮回答。接受新指令后，工具只在正式会话提交计划后执行。

| 配置或事件 | 行为 |
| --- | --- |
| `fcToolsJson`、`toolCallConfigJson` | 传入工具定义和紧凑调用解析配置。工具仍需在智能体中注册。 |
| `fcTimeoutMs`、`maxToolRounds`、`includeHistoryInAudio` | 默认请求超时 90 秒，首轮音频后最多 3 轮工具续调，音频请求默认带历史。 |
| `mergeWindowMs`、`mergeExtendMs` | 语音后继轮在工具续调前等待前一轮结果，默认上限为 4000 毫秒。窗口内的结果由后继轮汇总一次。保留 `mergeExtendMs` 以兼容旧配置，JNI 只读取 `mergeWindowMs`。 |
| `textFallbackOnAudioReject` | 默认关闭。开启后，仅音频模型拒识才使用转写文本补试。 |
| `fcAnswerAfterTools` | 默认关闭。开启后优先使用宿主播报模板汇总工具结果。现有宿主可继续用 `JniVoiceRuntime.setToolResultSummarizer` 安装进程级汇总回调，卸载时传入 `null`。 |
| `TOOL_CALL`、`TOOL_RESULT` | `turnId` 关联已采纳的首批工具调用及工具返回。 |
| `REPLY`、`REJECT`、`ERROR` | 分别读取 `text`、`reason`、`message`。拒识时不播报新答案。 |
| `STATE`、`INTERRUPT`、`TTS_STOP`、`TTS_SPEAK`、`DVM_FEED_TEXT`、`DVM_TEXT_END` | 分别处理状态、打断、语音播放及 DVM 文本输入。 |

下面的片段接收已注册的智能体、配置和监听器。宿主需持有返回的运行时，等异步事件处理完成后再调用 `close()`。

```java
import com.openjiuwen.core.duplexagent.DuplexReActAgent;
import com.openjiuwen.core.duplexagent.DuplexVoiceRuntime;

final class VoiceSession {
    static DuplexVoiceRuntime open(DuplexReActAgent agent, String sessionId,
                                   DuplexVoiceRuntime.Config config,
                                   DuplexVoiceRuntime.Listener listener) {
        DuplexVoiceRuntime voice = DuplexVoiceRuntime.attach(agent, sessionId, config);
        voice.setListener(listener);
        voice.start();
        return voice;
    }
}
```

### 3.5 A2A 服务端兼容入口

`OpenJiuwenA2aServer.create(agentId, port, address, contextPath, cardSpec, taskStore, registries)` 保留旧项目使用的签名并标为弃用。新调用方将监听参数放入 `new OpenJiuwenA2aServer.Endpoint(port, address, contextPath)`，调用接收 `Endpoint` 的重载，结束时调用 `shutdown()`。该服务端需要提供 A2A 的构建档位。

### 3.6 AgentCommonSDK 会话

`com.openjiuwen.core.duplexagent.sessionloop.SessionEngine` 通过 `start`、`context` 组装 `api.session.SessionApi` 端口。`sessionadapter` 提供 MCP 目录和任务、A2A 委派及 HTTP 流式传输。Java 端使用 `com.openjiuwen.core.awareness.expression.ExpressionEngine.evaluate` 计算条件。详见 [接口、生命周期与 SDK 验证](jni/duplexagent/session_engine.md)。

## 4. OpenJiuwen-JNI使用示例

### 4.1 注册 Tool 并执行 Agent

~~~java
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.function.LocalFunction;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.runner.resourcemanager.ResourceMgr;
import java.util.Map;

ResourceMgr resources = Runner.resourceMgr();
ToolCard card = ToolCard.builder()
        .id("weather").name("weather").description("查询天气").build();
resources.addTool(new LocalFunction(card,
        input -> Map.of("city", input.get("city"), "temperature", 25)), "demo");

Runner.start();
try {
    Object result = Runner.runAgent("assistant",
            Map.of("query", "查询北京天气"), "demo-1", null);
    System.out.println(result);
} finally {
    Runner.release("demo-1");
    Runner.stop();
}
~~~

### 4.2 Model 同步和流式调用

~~~java
import com.openjiuwen.core.foundation.llm.Model;
import com.openjiuwen.core.foundation.llm.schema.*;
import java.util.Iterator;
import java.util.List;
import java.util.Map;

ModelClientConfig clientConfig = ModelClientConfig.builder()
        .clientProvider("openai")
        .apiKey(System.getenv("OPENAI_API_KEY"))
        .apiBase("https://api.openai.com/v1")
        .timeout(30).build();
ModelRequestConfig requestConfig = ModelRequestConfig.builder()
        .modelName("gpt-4o-mini").temperature(0.2).build();
Model model = new Model(clientConfig, requestConfig);

AssistantMessage answer = model.invoke(
        List.of(new UserMessage("介绍 openJiuwen")),
        List.of(), null, null, null, null, null, null, null, Map.of());
Iterator<AssistantMessageChunk> chunks = model.stream(
        List.of(new UserMessage("流式介绍 openJiuwen")),
        List.of(), null, null, null, null, null, null, null, Map.of());
while (chunks.hasNext()) {
    System.out.println(chunks.next().getContent());
}
~~~

### 4.3 Session 与 ContextEngine

~~~java
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.foundation.llm.schema.UserMessage;
import com.openjiuwen.core.session.AgentSessionApi;

AgentSessionApi session = new AgentSessionApi("context-demo");
ModelContext context = new ContextEngine().createContext("main", session);
context.addMessages(new UserMessage("记住我喜欢 Rust"));
System.out.println(context.getMessages());
System.out.println(context.statistic());
~~~

### 4.4 MCP 客户端调用

~~~java
import com.openjiuwen.core.foundation.tool.mcp.*;
import java.util.Map;

McpServerConfig config = McpServerConfig.builder()
        .serverName("demo-mcp")
        .serverPath("http://localhost:8080/mcp")
        .clientType("sse").build();
McpClient client = McpClientFactory.create(config);
try {
    client.connect(3, 30);
    System.out.println(client.listTools());
    System.out.println(client.callTool("weather", Map.of("city", "北京"), 30));
} finally {
    client.disconnect();
}
~~~

### 4.5 AgentRail 回调

~~~java
import com.openjiuwen.core.singleagent.rail.AgentRail;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;

AgentRail rail = new AgentRail() {
    @Override
    public void beforeToolCall(AgentCallbackContext context) {
        System.out.println("tool call begins");
    }

    @Override
    public void afterToolCall(AgentCallbackContext context) {
        System.out.println("tool call ends");
    }
};
rail.setPriority(100);
~~~

### 4.6 相对完整的 Demo

下面示例串联模型配置、Agent 注册、本地 Tool 注册、同步调用、流式调用和资源释放。API Key 通过环境变量读取，不能写入源码或日志。

~~~java
import com.openjiuwen.core.duplexagent.DuplexReActAgent;
import com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.function.LocalFunction;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.runner.resourcemanager.ResourceMgr;
import com.openjiuwen.core.session.AgentSessionApi;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import java.util.Iterator;
import java.util.List;
import java.util.Map;

public final class OpenJiuwenDemo {
    private static final String AGENT_ID = "demo-assistant";

    public static void main(String[] args) {
        String apiKey = requireEnv("OPENAI_API_KEY");
        String apiBase = System.getenv().getOrDefault(
                "OPENAI_API_BASE", "https://api.openai.com/v1");
        String modelName = System.getenv().getOrDefault(
                "OPENAI_MODEL", "gpt-4o-mini");

        ModelClientConfig clientConfig = ModelClientConfig.builder()
                .clientProvider("openai")
                .apiKey(apiKey)
                .apiBase(apiBase)
                .timeout(60)
                .maxRetries(2)
                .build();
        ModelRequestConfig requestConfig = ModelRequestConfig.builder()
                .modelName(modelName)
                .temperature(0.2)
                .build();
        ReActAgentConfig reactConfig = ReActAgentConfig.builder()
                .modelName(modelName)
                .modelProvider("openai")
                .apiKey(apiKey)
                .apiBase(apiBase)
                .modelClientConfig(clientConfig)
                .modelConfigObj(requestConfig)
                .maxIterations(5)
                .build();
        ReactRuntimeConfig runtimeConfig = ReactRuntimeConfig.builder()
                .agentId(AGENT_ID)
                .reactConfig(reactConfig)
                .systemPrompt("你是一个简洁的 Java 开发助手，可以调用已注册工具。")
                .llmStreaming(true)
                .build();

        AgentCard agentCard = AgentCard.builder()
                .id(AGENT_ID)
                .name("Demo Assistant")
                .description("OpenJiuwen Java/JNI 完整示例")
                .build();
        ToolCard toolCard = ToolCard.builder()
                .id("current_time")
                .name("current_time")
                .description("返回当前 Unix 时间戳")
                .build();
        LocalFunction timeTool = new LocalFunction(
                toolCard,
                inputs -> Map.of("timestamp", System.currentTimeMillis()));

        ResourceMgr resources = Runner.resourceMgr();
        String invokeSessionId = "demo-invoke";
        String streamSessionId = "demo-stream";
        Runner.start();
        try {
            resources.addAgent(
                    agentCard,
                    () -> new DuplexReActAgent(agentCard, runtimeConfig),
                    null);
            resources.addTool(timeTool, AGENT_ID);

            AgentSessionApi invokeSession = new AgentSessionApi(invokeSessionId);
            Object result = Runner.runAgent(
                    AGENT_ID,
                    Map.of("query", "调用 current_time 工具并解释结果"),
                    invokeSession,
                    null);
            System.out.println("invoke result: " + result);

            AgentSessionApi streamSession = new AgentSessionApi(streamSessionId);
            Iterator<Object> stream = Runner.runAgentStreaming(
                    AGENT_ID,
                    Map.of("query", "用三句话介绍 OpenJiuwen"),
                    streamSession,
                    null,
                    List.of(StreamMode.OUTPUT));
            while (stream.hasNext()) {
                System.out.println("stream chunk: " + stream.next());
            }
        } finally {
            Runner.release(invokeSessionId);
            Runner.release(streamSessionId);
            Runner.stop();
        }
    }

    private static String requireEnv(String name) {
        String value = System.getenv(name);
        if (value == null || value.isBlank()) {
            throw new IllegalStateException("Missing environment variable: " + name);
        }
        return value;
    }
}
~~~

### 4.7 Duplex Agent 使用说明

Duplex Agent 适用于需要任务路由、并行协调、后台委派和细粒度流式事件的场景。推荐按照“构建运行配置、配置角色、注册 Agent、为请求创建 Session、执行并释放资源”的顺序接入。

**1. 配置 Duplex Agent**

先构建 `ReActAgentConfig` 和 `ReactRuntimeConfig`，再创建 `DuplexReActAgent`。通过 `DuplexControllerConfig.setRailRole()` 指定 Agent 在委派链路中的角色，并调用 `configure()` 使配置生效。

| 角色 | 使用场景 | 内置 Rail 行为 |
| --- | --- | --- |
| `HOST` | 主控或协调 Agent | 自动安装 Host 委派 Rail，负责发起和接收委派任务 |
| `WORKER` | 被委派执行任务的 Agent | 开启 Session UA 原子性后，自动安装 Worker Rail |
| `NONE` | 不需要内置委派能力的普通 Agent | 不自动安装 Host 或 Worker 委派 Rail |

常用配置项如下：

| 配置方法 | 说明 |
| --- | --- |
| `setAllowParallelSessionQueries(boolean)` | 是否允许同一 Session 中存在并行查询 |
| `setEnableSessionUaAtomicity(boolean)` | 是否按 User/Assistant 消息对原子提交会话历史 |
| `setEnableInFlightDelegationPlaceholder(boolean)` | 是否为尚未完成的远程委派写入占位消息 |
| `setEnableBackgroundCompletionEvent(boolean)` | 后台委派完成时是否生成新的输入事件 |
| `setWorkerBgHistoryMode(WorkerBgHistoryMode)` | 设置 Worker 处理后台任务时可见的历史范围 |

**2. 最新 A2A Demo**

下面示例参考 `openjiuwen_demo` 的 `RemoteAgentRegistry`、`SystemAgentBootstrap`、`NaviAgentBootstrap` 和 A2A Spring Boot Starter，拆分为两个独立进程。先启动 WORKER，再启动 HOST。

**HOST 端**

HOST 使用 `AgentCardResolver.wellKnown(...)` 发现远程 WORKER，通过 `A2aCapableRemoteAgent.streaming(...)` 注册 A2A Client，并把 WORKER 的 `AgentCard` 加入 HOST 的能力列表。HOST 只保留完成远程委派所需的配置。

~~~java
import com.openjiuwen.core.duplexagent.DuplexAgentStream;
import com.openjiuwen.core.duplexagent.DuplexReActAgent;
import com.openjiuwen.core.duplexagent.base.DuplexControllerConfig;
import com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig;
import com.openjiuwen.core.duplexagent.stream.AgentStreamEvent;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.runner.drunner.remoteclient.A2aCapableRemoteAgent;
import com.openjiuwen.core.session.TaskScopedAgentSessionApi;
import com.openjiuwen.core.session.stream.StreamMode;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.openjiuwen.extensions.a2a.JiuwenA2aExtensionBootstrap;
import com.openjiuwen.extensions.a2a.client.discovery.card.AgentCardResolver;

import java.util.Iterator;
import java.util.List;
import java.util.Map;

public final class TravelHostApplication {
    private static final String HOST_ID = "travel-host-agent";
    private static final String WORKER_ID = "travel-worker-agent";
    private static final String WORKER_BASE_URL = "http://127.0.0.1:8091";
    private static final String HOST_PROMPT = """
            你是行程协调 Host Agent。
            处理行程规划请求时必须调用 travel-worker-agent，
            将用户原始需求放入 query 参数，然后汇总 Worker 的返回结果。
            """;

    public static void main(String[] args) {
        JiuwenA2aExtensionBootstrap.initialize();
        Runner.start();

        String conversationId = "travel-conversation-001";
        DuplexReActAgent hostAgent = null;
        A2aCapableRemoteAgent remoteWorker = null;
        try {
            AgentCardResolver resolver =
                    AgentCardResolver.wellKnown(WORKER_BASE_URL);
            AgentCard workerCard = AgentCard.builder()
                    .id(WORKER_ID)
                    .name(WORKER_ID)
                    .description("通过 A2A 提供周末行程规划")
                    .inputParams(Map.of(
                            "type", "object",
                            "properties", Map.of(
                                    "query", Map.of(
                                            "type", "string",
                                            "description", "需要规划的行程需求")),
                            "required", List.of("query")))
                    .build();

            remoteWorker = A2aCapableRemoteAgent.streaming(
                    WORKER_ID,
                    workerCard.getDescription(),
                    resolver,
                    true);
            A2aCapableRemoteAgent workerForRegistry = remoteWorker;
            Runner.resourceMgr().addAgent(
                    workerCard, () -> workerForRegistry, null);

            AgentCard hostCard = AgentCard.builder()
                    .id(HOST_ID)
                    .name(HOST_ID)
                    .description("接收请求并通过 A2A 委派给行程 Worker")
                    .build();
            hostAgent = createHostAgent(hostCard);

            // AgentCard 同时为 LLM 提供能力描述，并建立实际的 A2A 调用入口。
            hostAgent.getAbilityManager().add(workerCard);
            DuplexReActAgent hostForRegistry = hostAgent;
            Runner.resourceMgr().addAgent(
                    hostCard, () -> hostForRegistry, null);

            TaskScopedAgentSessionApi session =
                    TaskScopedAgentSessionApi.builder()
                            .sessionId(conversationId)
                            .envs(Map.of())
                            .card(hostCard)
                            .streamModes(List.of(StreamMode.OUTPUT))
                            .build();
            DuplexAgentStream.prepareStreamingSession(session);

            Iterator<Object> stream = Runner.runAgentStreaming(
                    HOST_ID,
                    Map.of("query", "规划一次北京周末两日游"),
                    session,
                    null,
                    List.of(StreamMode.OUTPUT));
            while (stream.hasNext()) {
                consumeStreamChunk(stream.next());
            }
        } finally {
            if (hostAgent != null) {
                hostAgent.releaseSession(conversationId);
            } else {
                Runner.release(conversationId);
            }
            if (remoteWorker != null) {
                remoteWorker.stop();
            }
            Runner.stop();
        }
    }

    private static DuplexReActAgent createHostAgent(AgentCard card) {
        ReActAgentConfig reactConfig = createReactConfig(HOST_PROMPT);
        ReactRuntimeConfig runtimeConfig = ReactRuntimeConfig.builder()
                .agentId(card.getId())
                .reactConfig(reactConfig)
                .systemPrompt(HOST_PROMPT)
                .llmStreaming(true)
                .build();

        DuplexReActAgent agent = new DuplexReActAgent(card, runtimeConfig);
        DuplexControllerConfig controllerConfig = new DuplexControllerConfig();
        controllerConfig.setRailRole(DuplexControllerConfig.RailRole.HOST);
        agent.configure(controllerConfig);
        return agent;
    }

    private static ReActAgentConfig createReactConfig(String prompt) {
        ReActAgentConfig config = ReActAgentConfig.builder()
                .promptTemplate(List.of(Map.of(
                        "role", "system",
                        "content", prompt)))
                .maxIterations(8)
                .build()
                .configureModelClient(
                        "openai",
                        requireEnv("OPENAI_API_KEY"),
                        System.getenv().getOrDefault(
                                "OPENAI_API_BASE", "https://api.openai.com/v1"),
                        System.getenv().getOrDefault(
                                "OPENAI_MODEL", "gpt-4o-mini"),
                        true);
        ModelRequestConfig requestConfig = config.getModelConfigObj();
        requestConfig.setTemperature(0.2);
        requestConfig.setMaxTokens(2048);
        return config;
    }

    private static void consumeStreamChunk(Object chunk) {
        AgentStreamEvent event = DuplexAgentStream.asEvent(chunk);
        if (event == null) {
            System.out.println("stream chunk: " + chunk);
            return;
        }
        switch (event.getType()) {
            case TEXT_BLOCK_DELTA -> System.out.print(event.getText());
            case TOOL_CALL_START, TOOL_CALL_END,
                    TOOL_RESULT_START, TOOL_RESULT_TEXT_DELTA, TOOL_RESULT_END ->
                    System.out.println("tool event: " + event.getType()
                            + ", payload=" + event.getPayload());
            case AGENT_RESULT ->
                    System.out.println("agent result: " + event.getPayload());
            default -> System.out.println("agent event: " + event.getType());
        }
    }

    private static String requireEnv(String name) {
        String value = System.getenv(name);
        if (value == null || value.isBlank()) {
            throw new IllegalStateException(
                    "Missing environment variable: " + name);
        }
        return value;
    }
}
~~~

**WORKER 端**

WORKER 使用与 `openjiuwen_demo` 相同的 A2A Spring Boot Starter。Starter 根据配置自动发布 `/.well-known/agent-card.json` 和 `/a2a/jsonrpc`；应用只负责初始化扩展、注册 `RailRole.WORKER` Agent。此代码需要引入 `spring-boot-starter-web` 和 `openjiuwen-a2a-spring-boot-starter`。

~~~java
import com.jiuwen.demo.a2a.springboot.OpenJiuwenA2aAutoConfiguration;
import com.openjiuwen.core.duplexagent.DuplexReActAgent;
import com.openjiuwen.core.duplexagent.base.DuplexControllerConfig;
import com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.openjiuwen.extensions.a2a.JiuwenA2aExtensionBootstrap;

import jakarta.annotation.PostConstruct;
import jakarta.annotation.PreDestroy;
import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.ImportAutoConfiguration;
import org.springframework.boot.autoconfigure.SpringBootApplication;

import java.util.List;
import java.util.Map;

@SpringBootApplication
@ImportAutoConfiguration(OpenJiuwenA2aAutoConfiguration.class)
public class TravelWorkerApplication {
    private static final String WORKER_ID = "travel-worker-agent";
    private static final String WORKER_PROMPT = """
            你是行程规划 Worker Agent。
            根据 query 返回包含时间、地点和活动的具体方案，不要再次委派。
            """;

    private DuplexReActAgent workerAgent;

    static {
        JiuwenA2aExtensionBootstrap.initialize();
    }

    public static void main(String[] args) {
        SpringApplication application =
                new SpringApplication(TravelWorkerApplication.class);
        application.setDefaultProperties(Map.of(
                "server.port", "8091",
                "server.address", "127.0.0.1",
                "openjiuwen.a2a.server.enabled", "true",
                "openjiuwen.a2a.server.agent-id", WORKER_ID,
                "openjiuwen.a2a.server.card.name", WORKER_ID,
                "openjiuwen.a2a.server.card.description",
                        "通过 A2A 提供周末行程规划",
                "openjiuwen.a2a.server.card.capabilities.streaming", "true"));
        application.run(args);
    }

    @PostConstruct
    void startWorker() {
        Runner.start();

        AgentCard workerCard = AgentCard.builder()
                .id(WORKER_ID)
                .name(WORKER_ID)
                .description("通过 A2A 提供周末行程规划")
                .build();
        ReActAgentConfig reactConfig = ReActAgentConfig.builder()
                .promptTemplate(List.of(Map.of(
                        "role", "system",
                        "content", WORKER_PROMPT)))
                .maxIterations(6)
                .build()
                .configureModelClient(
                        "openai",
                        requireEnv("OPENAI_API_KEY"),
                        System.getenv().getOrDefault(
                                "OPENAI_API_BASE", "https://api.openai.com/v1"),
                        System.getenv().getOrDefault(
                                "OPENAI_MODEL", "gpt-4o-mini"),
                        true);
        ModelRequestConfig requestConfig =
                reactConfig.getModelConfigObj();
        requestConfig.setTemperature(0.2);
        requestConfig.setMaxTokens(2048);

        ReactRuntimeConfig runtimeConfig = ReactRuntimeConfig.builder()
                .agentId(WORKER_ID)
                .reactConfig(reactConfig)
                .systemPrompt(WORKER_PROMPT)
                .llmStreaming(true)
                .build();
        workerAgent = new DuplexReActAgent(workerCard, runtimeConfig);

        DuplexControllerConfig controllerConfig =
                new DuplexControllerConfig();
        controllerConfig.setRailRole(
                DuplexControllerConfig.RailRole.WORKER);
        controllerConfig.setWorkerBgHistoryMode(
                DuplexControllerConfig.WorkerBgHistoryMode.ISOLATED);
        controllerConfig.setAllowParallelSessionQueries(true);
        controllerConfig.setEnableSessionUaAtomicity(true);
        workerAgent.configure(controllerConfig);

        Runner.resourceMgr().addAgent(
                workerCard, () -> workerAgent, null);
    }

    @PreDestroy
    void stopWorker() {
        workerAgent = null;
        Runner.stop();
    }

    private static String requireEnv(String name) {
        String value = System.getenv(name);
        if (value == null || value.isBlank()) {
            throw new IllegalStateException(
                    "Missing environment variable: " + name);
        }
        return value;
    }
}
~~~

启动顺序为 WORKER、HOST。WORKER 监听 `8091` 端口；HOST 通过 Well-Known AgentCard 自动取得 WORKER 的 JSON-RPC 地址。多轮对话可以保持同一个 `conversationId`，但每次 HOST 请求仍应创建独立的 `TaskScopedAgentSessionApi` 对象。

**3. 使用约束**

- 不要把 Session 对象保存到静态字段，也不要在并发请求之间复用同一个 Session 对象。
- `DuplexRoundContext` 使用线程本地状态，只能在当前 Agent 执行线程内读取；切换线程后不能依赖其中的数据。
- 工具门控相关的状态键应直接使用 `DuplexGatedToolKeys`，不要在业务代码中复制协议常量。
- `DuplexReActAgent.addMatcher()` 和 `addTaskExecutor()` 是 `protected` 扩展点，只能由子类在内部调用，不属于业务代码可直接调用的 public API。
- 业务侧可直接使用的扩展入口包括 `configure(...)`、`registerRail(...)`、`setMcpAsyncTaskResultSink(...)` 和 `releaseSession(...)`。
- 未持有 Agent 实例时，可调用 `Runner.release(sessionId)` 清理 Session 资源。

示例参考当前 `openjiuwen-jni` Java 源码和 `D:\Code\Jiuwen-BBP\openjiuwen_demo` 中的 Runner、Tool、Session 调用方式。
