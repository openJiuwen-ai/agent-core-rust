# L0 档位 Java/JNI API 汇总

[English](../../../../../en/2.开发指南/API文档/jni/L0/L0_api.md)

本文汇总 Android / JNI 档位 **`l0`** 的对外 Java API。完整方法签名与示例见 [OpenJiuwen Rust API（JNI）文档](<../../OpenJiuwen Rust API (JNI) 文档.md>)；档位与 feature 裁剪见 [JNI 编译特性与功能裁剪](../../../../../architecture/rust编译特性与功能裁剪/JNI编译特性与功能裁剪.md)、[Rust 编译特性与功能裁剪](../../../../../architecture/rust编译特性与功能裁剪/Rust编译特性与功能裁剪.md)。

## 1. 档位说明

最小可运行面：OpenAI 兼容模型、本地 Tool、Context / Session、ReAct、Runner / SysOperation。不含 MCP、长期记忆、A2A、Duplex、Workflow 执行。

构建配置：

```ini
core_profile=l0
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
| models | `OpenAiCompatibleModelClient` | `invoke` / `stream` | L0 起可用的默认 OpenAI 兼容客户端 |
| tools | `Tool` | `invoke(...)` / `getToolInfo()` | Tool 顶层契约（扩展点） |
| tools | `LocalFunction` | `invoke(...)` | 本地函数工具 |
| store | `RedisStore` / `JniRedisStore` | `get` / `set` / `delete` | 各档保留的进程内 KV 包装，不代表网络 Redis |
| store | `JniCheckpointer` / `JniInMemoryCheckpointer` | `save` / `load` / `delete` | 会话检查点基础面；持久化后端随档位启用 |
| session | `AgentSessionApi` | `create` / `get` / `update` / `setStreamMode` | 会话顶层 API |
| context | `ContextEngine` | `process` / `registerProcessor` | 消息窗口与 Processor 管线 |
| context | `ModelContext` | `getMessages` / `addMessage` | 单次调用上下文视图 |
| context | `ContextProcessor` | `process(...)` | 上下文处理器扩展点 |
| skills | `Skill` / `SkillManager` | `register` / `get` / `list` | Java 本地技能面；不等于 Core `skills` feature |
| react_agent | `ReActAgent` | `invoke` / `stream` | 单 Agent ReAct 入口 |
| react_agent | `BaseAgent` | `invoke` / `getCard` | Agent 公共契约（抽象扩展点） |
| react_agent | `AgentRail` | `onModelCall` / `onToolCall` | 模型/工具调用拦截扩展点 |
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
| common（共享底座） | `StatusCode` | 状态码枚举 |

## 4. 相关链接

- [OpenJiuwen Rust API（JNI）文档](<../../OpenJiuwen Rust API (JNI) 文档.md>)
- [JNI 编译特性与功能裁剪](../../../../../architecture/rust编译特性与功能裁剪/JNI编译特性与功能裁剪.md)
- [memory（Java/JNI）](../memory.README.md)
- 同级其他档位：[L0](../L0/L0_api.md) · [cockipt_device](../cokpit_device/cokpit_device_api.md) · [L1](../L1/L1_api.md) · [L2](../L2/L2_api.md)
