# cockipt_device（设备档）Java/JNI API 汇总

[English](../../../../../en/2.开发指南/API文档/jni/cokpit_device/cokpit_device_api.md)

本文汇总 Android / JNI 档位 **`cockipt_device`** 的对外 Java API。完整方法签名与示例见 [OpenJiuwen Rust API（JNI）文档](<../../OpenJiuwen Rust API (JNI) 文档.md>)；档位与 feature 裁剪见 [JNI 编译特性与功能裁剪](../../../../../architecture/rust编译特性与功能裁剪/JNI编译特性与功能裁剪.md)、[Rust 编译特性与功能裁剪](../../../../../architecture/rust编译特性与功能裁剪/Rust编译特性与功能裁剪.md)。

## 1. 档位说明

JNI 专用设备档在 L0 的基础上增加自定义模型、SQLite、长期记忆、宿主 Embedding、本地多智能体和双工语音。设备档通过 `duplex_core` 提供本地双工能力，不包含 MCP 传输、A2A、Redis、外部记忆、DashScope、推理亲和、REST 和 Workflow 执行。目录 `cokpit_device` 对应 `core_profile=cockipt_device`。

构建配置：

```ini
core_profile=cockipt_device
```

### 1.1 文档版式与约束

1. **模块列**与 [JNI 编译特性与功能裁剪](../../../../../architecture/rust编译特性与功能裁剪/JNI编译特性与功能裁剪.md) 第 1.1 节「层级 / 模块」对齐（如 `models`、`tools`、`runner`、`react_agent`、`duplex_agent`、`multi_agent`、`a2a_client`）。本档未启用的模块不出现。
2. **`common（共享底座）`** 不在 feature 矩阵独立成行，表示 SysOperation / 日志 / 异常等各档共享能力，四档写法统一。
3. **表 1（功能接口）** 的「接口」列填写方法名 / 入口符号（代码标识），简介列用中文；细节签名见 [JNI 总文档](<../../OpenJiuwen Rust API (JNI) 文档.md>)。
4. **表 2（数据结构）** 只列 schema / config / result / enum 等类型名，简介列用中文。
5. **设备档非线性**：`cockipt_device` 不可按「L0 ⊂ L1 ⊂ L2」递推；以本页表格与矩阵 `cockipt_device` 列为准。

## 2. 功能接口

| 模块 | Java 类 | 接口 | 简介 |
| --- | --- | --- | --- |
| runner | `Runner` | `resourceMgr()` | 获取进程级 ResourceMgr 单例 |
| runner | `Runner` | `start()` / `stop()` | 启动或停止 Rust Runner |
| runner | `Runner` | `runAgent(...)` | 同步执行 Agent |
| runner | `Runner` | `runAgentStreaming(...)` | 流式执行 Agent，返回迭代器 |
| runner | `Runner` | `release(sessionId)` | 释放会话检查点与流资源 |
| runner | `ResourceMgr` | `addAgent` / `getAgent` / `removeAgent` | 注册、查找、删除 Agent 工厂 |
| runner | `ResourceMgr` | `addTool` / `getTool` / `listTools` | 注册与查找本地 Tool |
| runner | `ResourceMgr` | `addSysOperation` / `getSysOperation` | 注册与获取系统操作能力 |
| models | `Model` | `Model(config, requestConfig)` | 创建模型门面 |
| models | `Model` | `invoke(...)` | 同步调用模型 |
| models | `Model` | `stream(...)` | 流式调用模型 |
| models | `Model` | `registerFactory(factory)` | 注册 ModelClientFactory（含自定义模型） |
| models | `OpenAiCompatibleModelClient` | `invoke` / `stream` | L0 起可用的默认 OpenAI 兼容客户端 |
| tools | `Tool` | `invoke(...)` / `getToolInfo()` | Tool 顶层契约（扩展点） |
| tools | `LocalFunction` | `invoke(...)` | 本地函数工具 |
| store | `RedisStore` / `JniRedisStore` | `get` / `set` / `delete` | 各档保留的进程内 KV 包装，不代表网络 Redis |
| store | `JniCheckpointer` / `JniInMemoryCheckpointer` | `save` / `load` / `delete` | 会话检查点基础面；持久化后端随档位启用 |
| session | `AgentSessionApi` | `create` / `get` / `update` / `setStreamMode` | 会话顶层 API |
| session | `TaskScopedAgentSessionApi` | `create` / `get` / `update` | Duplex 任务作用域会话 |
| context | `ContextEngine` | `process` / `registerProcessor` | 消息窗口与 Processor 管线 |
| context | `ModelContext` | `getMessages` / `addMessage` | 单次调用上下文视图 |
| context | `ContextProcessor` | `process(...)` | 上下文处理器扩展点 |
| context | `SessionHistoryLoader` | `load(...)` | 跨会话 / 冷启动历史加载 |
| skills | `Skill` / `SkillManager` | `register` / `get` / `list` | Java 本地技能面；不等于 Core `skills` feature |
| memory | `LongTermMemory` | `search` / `add` / `manage` / `getHistory` | 长期记忆引擎入口 |
| memory | `LongTermMemory.Builder` | `hostEmbedding(providerId)` | 宿主 Embedding 回调（设备档推荐） |
| memory | `JniEmbeddingProvider` | `register(...)` | 注册宿主 Embedding 回调 |
| memory | `ReActAgentMemoryRail` | `onBeforeInvoke` / `onAfterInvoke` | 将长期记忆挂到 ReAct 执行轨 |
| react_agent | `ReActAgent` | `invoke` / `stream` | 单 Agent ReAct 入口 |
| react_agent | `BaseAgent` | `invoke` / `getCard` | Agent 公共契约（抽象扩展点） |
| react_agent | `AgentRail` | `onModelCall` / `onToolCall` | 模型/工具调用拦截扩展点 |
| duplex_agent | `DuplexReActAgent` | `invoke` / `stream` | 本地 Duplex 执行面；完整远程 A2A 仅 L2 |
| duplex_agent | `DuplexAgentStream` | `subscribe` / `iterator` | 订阅双工流事件 |
| duplex_agent | `DuplexDelegationSession` | `delegate` / `settle` | 本地委派会话 |
| duplex_agent | `AbstractTaskMatcher` | `match(...)` | Matcher 快路径扩展点 |
| duplex_agent | `DuplexAgentTurnRuntime` | `attach` / `startTurn` / `cancelTurn` / `status` / `listTurns` / `sweep` | 单 Agent duplex turn 运行时：接管旧 turn、合并迟到工具结果 |
| duplex_agent | `DuplexVoiceRuntime` | `attach` / `setListener` / `start` / `pushAudio` / `onAsrSpeechStarted` / `onAsrFinal` / `onVoiceState` / `state` / `stop` / `close` | 宿主送入 PCM16 和 ASR 结果，按运行时接收工具、回答、拒识和播报事件 |
| multi_agent | `JniMultiAgent` / `JniAgentTeamRuntime` | `run` / `addAgent` | 设备档与 L2 提供本地多智能体 |
| common（共享底座） | `SysOperation` | `executeCmd` / `readFile` / `writeFile` | 各档保留的系统操作面 |
| common（共享底座） | `Loggers` | `getLogger(...)` | 统一日志入口 |
| common（共享底座） | `BaseError` / `ErrorHelper` | `of(...)` / `throwIf` | 错误转换与抛出辅助 |

## 3. 数据结构

| 模块 | Java 类 / 数据结构 | 简介 |
| --- | --- | --- |
| runner | `Result` | Runner / ResourceMgr 操作结果包装 |
| runner | `TagMatchStrategy` | 资源标签匹配策略 |
| models | `ModelClientConfig` | 模型连接级配置 |
| models | `ModelRequestConfig` | 请求级推理参数 |
| models | `BaseMessage` / `UserMessage` / `SystemMessage` | 消息基类与用户/系统消息 |
| models | `AssistantMessage` / `AssistantMessageChunk` | 助手消息与流式分片 |
| models | `ToolCall` / `ToolMessage` | 工具调用描述与工具返回消息 |
| models | `UsageMetadata` | Token 用量元数据 |
| tools | `ToolCard` / `ToolInfo` | 工具卡片与元信息 |
| session | `StreamMode` / `OutputSchema` | 流式模式与输出格式定义 |
| context | `ContextEngine.ProcessorSpec` | 上下文处理器规格 |
| react_agent | `AgentCard` | Agent 能力卡片 |
| react_agent | `ReActAgentConfig` | ReAct Agent 配置 |
| react_agent | `AgentCallbackContext` / `ModelCallInputs` / `ToolCallInputs` | Rail 回调上下文与调用输入 |
| memory | LongTermMemory builder / scope config | 长期记忆构建与检索范围配置 |
| duplex_agent | `DuplexControllerConfig` / `ReactRuntimeConfig` | 双工控制器与 ReAct 运行时配置 |
| duplex_agent | `DuplexVoiceRuntime.Config` / `DuplexVoiceRuntime.Listener` | 音频模型配置和异步 JSON 事件回调 |
| duplex_agent | `AgentStreamEvent` / `AgentStreamEventType` | 双工流式事件体与类型 |
| duplex_agent | `MatchContext` / `MatchResult` | Matcher 输入与结果 |
| duplex_agent | `PendingRemoteView` / completion payloads | 远程/后台委派视图与载荷 |
| workflow | `WorkflowCard` / `WorkflowChunk` | 工作流卡片与分片；设备档可保留 schema 但不含执行 API |
| common（共享底座） | `StatusCode` | 状态码枚举 |

### 3.1 语音会话

注册智能体后调用 `DuplexVoiceRuntime.attach` 并设置监听器，再启动会话。`pushAudio` 默认接收 16 kHz 单声道 PCM16。`onAsrFinal` 提交一段语音，`reject` 只丢弃本次录音。不要复用处理中的语音段标识。`mergeWindowMs` 控制后继轮等待工具结果的时长（默认 4000 毫秒），`mergeExtendMs` 为兼容保留字段。两段语音重叠时，模型拒识会保留上一轮回答。接受新指令后，工具只在正式会话提交计划后执行。`stop` 取消在途轮次并清空缓冲。`close` 注销监听器并释放句柄。参见 [语音配置和调用示例](<../../OpenJiuwen Rust API (JNI) 文档.md#34-duplexvoiceruntime>)。

## 4. 相关链接

- [OpenJiuwen Rust API（JNI）文档](<../../OpenJiuwen Rust API (JNI) 文档.md>)
- [JNI 编译特性与功能裁剪](../../../../../architecture/rust编译特性与功能裁剪/JNI编译特性与功能裁剪.md)
- [memory（Java/JNI）](../memory.README.md)
- 同级其他档位：[L0](../L0/L0_api.md) · [cockipt_device](../cokpit_device/cokpit_device_api.md) · [L1](../L1/L1_api.md) · [L2](../L2/L2_api.md)
