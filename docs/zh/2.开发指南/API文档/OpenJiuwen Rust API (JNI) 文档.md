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

本地文本和语音使用 `DuplexReActAgent`，异步轮次使用 `DuplexAgentTurnRuntime`，音频使用 `DuplexVoiceRuntime`。AgentCommonSDK 通过 `SessionEngine` 自行装配端口。远端调用可使用会话协议适配器，通用 A2A 服务端有单独的生命周期。

| 类别 | 模块名称 | 类路径 | 类的说明 |
| --- | --- | --- | --- |
| 扩展模块·必选 | Runner | `com.openjiuwen.core.runner.drunner.remoteclient.A2aCapableRemoteAgent` | A2A 远程 Agent 契约 |
| 扩展模块·场景 | ContextEngine | `com.openjiuwen.core.context.SessionHistoryLoader` | 跨会话或冷启动时加载历史消息 |
| 扩展模块·场景 | Session | `com.openjiuwen.core.session.TaskScopedAgentSessionApi` | 任务级会话实现 |
| 扩展模块·必选 | Duplex Agent | `com.openjiuwen.core.duplexagent.DuplexReActAgent` | 双工 Agent 入口 |
| 扩展模块·必选 | Duplex Agent | `com.openjiuwen.core.duplexagent.DuplexAgentTurnRuntime` | 单 Agent duplex turn 运行时（接管与迟到结果合并） |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.DuplexVoiceRuntime` | 本地语音轮次管理和事件回调 |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.sessionloop.SessionEngine` | [会话、协议和工具端口](jni/duplexagent/session_engine.md) |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.DuplexVoiceRuntime.Listener` | 接收异步语音事件 |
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
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.base.DuplexControllerConfig` | 会话原子提交的只读配置 |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig` | ReAct 运行时配置 |
| 扩展模块 | Duplex Agent | `com.openjiuwen.core.duplexagent.DuplexAgentTurnRuntime.Listener` | 接收文本轮次事件 |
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

`DuplexReActAgent` 持有本地 Rust 会话引擎实例。释放实例前，宿主负责停止输入、处理剩余事件并关闭附带的文本和语音运行时。

### 3.1 场景与接口组合

| 场景 | 入口 |
| --- | --- |
| 一问一答 | `Runner.runAgent(agent, inputs, sessionId, null)` |
| 读取文本增量 | `agent.stream(inputs, session, modes)`，模型增量需开启 `llmStreaming`。JNI 收集完整帧序列后返回迭代器，当前实现未按 `modes` 过滤 |
| 接管上一轮并合并工具返回 | `DuplexAgentTurnRuntime.attach(agent)` |
| 语音输入和播报 | `DuplexVoiceRuntime.attach(agent, sessionId, config)` |
| 自定义会话端口和远程协议 | [SessionEngine 和 SessionApi](jni/duplexagent/session_engine.md) |

### 3.2 Duplex 功能接口

| 方法 | 行为 |
| --- | --- |
| `new DuplexReActAgent(card, runtime)` | 卡片 ID 不能为空，显式提供的运行时 ID 必须与其一致。需要模型客户端配置。 |
| `configure(options)`、`getConfig()` | 会话固定开启原子提交。可传 `DuplexControllerConfig`、只含 `enableSessionUaAtomicity=true` 的 Map，或在首次打开前传含 `mergeWaitMs` 和 `mergeWindowExtendMs` 两个非负整数毫秒值的 Map。 |
| `getController()` | 读取卡片、配置和能力。原生轮次不提供 Java 任务调度器。 |
| `getAbilityManager().add(card)` | 声明已按智能体 ID 注册到 `Runner.resourceMgr()` 的工具。 |
| `startTurn(sessionId, messageJson, turnId)` | 使用含 `query` 的 JSON 对象。轮次 ID 可留空。返回 `TurnHandle`，可用 `turnId()` 关联事件，`status()` 表示受理状态。 |
| `cancelTurn(turnId)` | 首次成功取消返回 `true`，轮次已经结束或不存在时返回 `false`。 |
| `releaseSession(id)` | 取消对应会话的活动输入并释放原生历史和 Runner 检查点，可重复调用。 |

### 3.3 装配顺序与约束

1. 创建智能体和模型配置，注册工具及能力。用同一个实例和会话 ID 共享已提交的文本与语音历史。
2. 每次 `attach` 创建独立的文本运行时。在 `startTurn` 前用 `setListener` 安装监听器，按 `sessionId` 和 `turnId` 分发异步事件。
3. 接管时旧轮收到 `TURN_SUPERSEDED`。首次开会话前可调用 `agent.configure(Map.of("mergeWaitMs", 2000L, "mergeWindowExtendMs", 0L))`。逐条输入只传业务字段。通过 `TURN_MERGED` 获取每次输出。晚到结果可以带有 `payload.background=true`。按轮次处理 `TURN_COMPLETED`、`TURN_CANCELLED` 和 `TURN_FAILED`。
4. 需要主动结束时先取消轮次。文本运行时的 `close()` 解除它所安装的监听器，智能体仍可用。停止并关闭语音运行时后，再调用 `releaseSession` 和 `agent.close()`。

旧的任务匹配器、后台委派、MCP 异步任务轮询和按 ID 查找双工实例的接口已经移除。需要 MCP 或 A2A 时，通过 [会话协议适配器](jni/duplexagent/session_engine.md) 接入。
### 3.4 DuplexVoiceRuntime

`com.openjiuwen.core.duplexagent.DuplexVoiceRuntime` 适用于 `cockipt_device`、`l2` 和 `full`。先创建并配置 `DuplexReActAgent`。同一智能体和会话 ID 可在文字与语音调用之间复用历史。宿主负责采集、ASR、DVM 和播报，核心负责轮次、模型请求、工具调用和事件。对应的 [Rust 模块](core/duplexagent/duplexagent.md) 提供可替换的端口。

1. 用 `new DuplexVoiceRuntime.Config(fcEndpoint, fcApiKey, fcModel, fcSystemPrompt)` 设置完整请求地址、可选凭据、模型名和系统提示。地址、模型名、系统提示和 `sessionId` 不能为空。凭据从运行环境读取。调试录音路径 `debugAudioPath` 默认关闭。
2. 调用 `attach(agent, sessionId, config)` 获得句柄。用 `setListener` 接收异步 JSON 事件，回调若需更新界面，请切换到 UI 线程。每个句柄的事件独立分发。
3. 调用 `start()`，使用 `pushAudio(byte[])` 输入 16 kHz 单声道 PCM16，或传入采样率和声道数。每帧必须包含完整采样。开始说话时调用 `onAsrSpeechStarted()` 保留最近 300 毫秒。用 `onAsrFinal(utteranceId, text, rejectionType)` 结束语音段。空标识由 JNI 生成，处理中不要复用同一标识。重复标识会触发错误并保留下一句的录音。`reject` 直接拒识，`multiturn` 和空值进入正常处理。`onVoiceState("interrupt")` 只标记可能的打断。
4. `state()` 返回 `idle`、`listening`、`thinking` 或 `speaking`。`stop()` 取消当前和排队的语音轮、清空缓冲，可重新启动。`close()` 注销监听器并释放句柄，再次操作已关闭的句柄会抛出 `IllegalStateException`。对话结束后另行释放 Agent 会话。

两段语音重叠时，模型拒识会保留上一轮回答。接受新指令后，工具只在正式会话提交计划后执行。

| 配置或事件 | 行为 |
| --- | --- |
| `fcToolsJson`、`toolCallConfigJson` | 传入工具定义和紧凑调用解析配置。工具仍需在智能体中注册。 |
| `fcTimeoutMs`、`maxToolRounds`、`includeHistoryInAudio` | 默认请求超时 90 秒，首轮音频后最多 3 轮工具续调，音频请求默认带历史。 |
| `mergeWindowMs`、`mergeExtendMs` | 后继语音轮默认等待 4000 毫秒。最新轮次工具仍在执行时，窗口可延长一次，默认 2000 毫秒。关窗后的迟到结果不再播报。 |
| `textFallbackOnAudioReject` | 默认关闭。开启后，仅音频模型拒识才使用转写文本补试。 |
| `fcAnswerAfterTools` | 默认关闭。开启后优先使用宿主播报模板汇总工具结果。现有宿主可继续用 `JniVoiceRuntime.setToolResultSummarizer` 安装进程级汇总回调，卸载时传入 `null`。 |
| `TOOL_CALL`、`TOOL_RESULT` | `turnId` 关联已采纳的首批工具调用及工具返回。 |
| `REPLY`、`REJECT`、`ERROR` | 分别读取 `text`、`reason`、`message`。拒识时不播报新答案。 |
| `STATE`、`INTERRUPT`、`TTS_STOP`、`TTS_SPEAK`、`DVM_FEED_TEXT`、`DVM_TEXT_END` | 分别处理状态、打断、语音播放及 DVM 文本输入。 |

下面的片段接收已创建的智能体、配置和监听器。宿主需持有返回的运行时，等异步事件处理完成后再调用 `close()`。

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

`OpenJiuwenA2aServer.create(agentId, port, address, contextPath, cardSpec, taskStore, registries)` 保留旧项目使用的签名并标为弃用。新调用方将监听参数放入 `new OpenJiuwenA2aServer.Endpoint(port, address, contextPath)`，调用接收 `Endpoint` 的重载，结束时调用 `shutdown()`。该服务端需要提供 A2A 的构建档位。 该入口按 ID 查找普通 ControllerAgent 或 ReActAgent，不能直接挂载本地双工实例。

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

在桌面 JDK 21 环境使用打包好的 JNI JAR 和对应 Maven 依赖。将示例保存为 `LocalDuplex.java`。需要一个兼容 OpenAI 的服务，通过 `MODEL_BASE`、`MODEL_NAME`、`MODEL_KEY` 设置地址、模型和认证信息。示例不需要注册远程智能体。

```java
import com.openjiuwen.core.duplexagent.DuplexReActAgent;
import com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import java.util.Map;
import java.util.Objects;

public class LocalDuplex {
    private static String required(String key) {
        return Objects.requireNonNull(System.getenv(key), key);
    }

    public static void main(String[] args) throws Exception {
        String id = "local_assistant";
        var card = AgentCard.builder().id(id).name(id).description("车控助手").build();
        var model = new ReActAgentConfig();
        model.configureModelClient("OpenAI", required("MODEL_KEY"),
                required("MODEL_BASE"), required("MODEL_NAME"), true);
        var config = ReactRuntimeConfig.builder().agentId(id).reactConfig(model)
                .systemPrompt("简短回答用户的问题。").llmStreaming(true).build();
        try (var agent = new DuplexReActAgent(card, config)) {
            agent.configure(Map.of("enableSessionUaAtomicity", true));
            String sessionId = "driver";
            try {
                Object result = Runner.runAgent(agent, Map.of("query", "你好"), sessionId, null);
                System.out.println(result);
            } finally {
                agent.releaseSession(sessionId);
            }
        }
    }
}
```

`Runner.runAgent` 返回一次调用的完整结果。多轮对话在结束时统一释放会话。异步调用可直接接入 [文本和语音运行时](jni/duplexagent/session_engine.md)。
