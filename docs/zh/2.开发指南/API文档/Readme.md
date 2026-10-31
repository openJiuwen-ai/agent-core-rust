# OpenJiuwen Rust API 文档总入口

本目录集中维护 OpenJiuwen Core（Rust）的原生 Rust API 和 Java/JNI API 文档。系统定位、分层架构和能力说明请先阅读 [产品简介](../../1.产品简介.md)；具体类型、函数和示例从本页进入对应文档。

当前文档版本：`0.1.0`，与根目录 `Cargo.toml` 中的 workspace 版本保持一致。

![OpenJiuwen Core（Rust）分层架构](../../images/architecture-rust.svg)

## 1. 选择文档

| 使用方式 | 入口文档 | 适用读者 | 接口形式 |
| --- | --- | --- | --- |
| 原生 Rust | [OpenJiuwen Rust API 文档](<OpenJiuwen Rust API 文档.md>) | 直接依赖 `openjiuwen-core` 的 Rust 应用开发者 | Rust 模块、结构体、trait、异步函数和 Stream |
| 全量索引 | [OpenJiuwen Rust API 对外接口完整索引](<OpenJiuwen Rust API 对外接口完整索引.md>) | 需要按当前源码位置查找外部接口/数据结构的开发者 | `docs/api` 外部条目与长期记忆公开 API 补充（源码位置 + 说明） |
| Java/JNI | [OpenJiuwen Rust API（JNI）文档](<OpenJiuwen Rust API (JNI) 文档.md>) | Java、Android 或其他 JVM 宿主开发者 | `com.openjiuwen.*` Java 类、公开方法及跨语言调用约定 |

两份文档描述同一个 Rust Core，但面向不同调用边界，接口名称、所有权模型和生命周期管理方式不能直接混用。

- 原生 Rust 项目以 Rust 文档和 `openjiuwen-core` 公开源码为准。
- Java 项目以 Java/JNI 文档和 Java 对外类为准，不应直接套用 Rust 函数签名。
- Python 使用 `openjiuwenrust` 扩展包；当前目录暂未提供独立 Python API 文档，具体接口以 `crates/ffi/py` 的源码和包配置为准。

## 2. 模块导航

| 模块 | 主要能力 | 推荐查阅位置 |
| --- | --- | --- |
| Runner / ResourceMgr | 运行时启动停止，Agent、Tool、Model、Prompt 和 MCP 资源管理 | [Rust 2.1](<OpenJiuwen Rust API 文档.md#21-runner-与-resourcemgr>) / [Java/JNI 2.1](<OpenJiuwen Rust API (JNI) 文档.md#21-runner-与-resourcemgr>) |
| SingleAgent | `BaseAgent`、`ReActAgent`、Agent Card 和能力管理 | [Rust 核心接口](<OpenJiuwen Rust API 文档.md#111-核心模块>) / [Rust 完整示例](<OpenJiuwen Rust API 文档.md#46-相对完整的-agent-demo>) / [Java/JNI 完整示例](<OpenJiuwen Rust API (JNI) 文档.md#46-相对完整的-demo>) |
| LLM | Model、模型客户端、消息、流式增量和输出解析器 | [Rust 2.2](<OpenJiuwen Rust API 文档.md#22-llm-功能-api>) / [Rust 示例](<OpenJiuwen Rust API 文档.md#42-model-普通和流式调用>) / [Java/JNI 2.2](<OpenJiuwen Rust API (JNI) 文档.md#22-llm-功能-api>) |
| ContextEngine | 上下文创建、消息窗口、Processor、压缩和持久化 | [Rust 2.3](<OpenJiuwen Rust API 文档.md#23-contextengine-与-modelcontext>) / [Rust 示例](<OpenJiuwen Rust API 文档.md#43-session-与-contextengine>) / [Java/JNI 2.3](<OpenJiuwen Rust API (JNI) 文档.md#23-contextengine-与-modelcontext>) |
| Session | 会话配置、状态、检查点和流式输出 | [Rust 2.4](<OpenJiuwen Rust API 文档.md#24-session>) / [Rust 示例](<OpenJiuwen Rust API 文档.md#43-session-与-contextengine>) / [Java/JNI 2.4](<OpenJiuwen Rust API (JNI) 文档.md#24-agentsessionapi>) |
| Controller | 任务、事件、TaskExecutor、TaskManager 和 TaskScheduler | [Rust 2.5](<OpenJiuwen Rust API 文档.md#25-controllertaskexecutor-与-dataframe>) / [Java/JNI 2.5](<OpenJiuwen Rust API (JNI) 文档.md#25-controllertaskexecutor-与-dataframe>) |
| Tool / MCP | 本地函数 Tool、MCP 客户端、Provider 和资源访问 | [Rust 2.6](<OpenJiuwen Rust API 文档.md#26-tool-与-mcp>) / [Rust Tool 示例](<OpenJiuwen Rust API 文档.md#41-注册-tool-并执行>) / [Rust MCP 示例](<OpenJiuwen Rust API 文档.md#44-mcp-客户端调用>) / [Java/JNI 2.6](<OpenJiuwen Rust API (JNI) 文档.md#26-tool-与-mcp>) |
| AgentRail | Agent、模型和 Tool 生命周期回调 | [Rust 2.7](<OpenJiuwen Rust API 文档.md#27-agentrail日志与异常>) / [Rust 示例](<OpenJiuwen Rust API 文档.md#45-agentrail-回调>) / [Java/JNI 2.7](<OpenJiuwen Rust API (JNI) 文档.md#27-agentrail日志与异常>) |
| LongTermMemory | Rust 后端注入、Java/JNI 记忆管理、消息历史和 scope 配置 | [长期记忆公开 API](LongTermMemory.md) / [English](../../../en/2.开发指南/API文档/LongTermMemory.md) |
| Duplex Agent | 双工 Controller、并行任务、Matcher、流事件和异步任务 | [Rust 第 3 章](<OpenJiuwen Rust API 文档.md#3-duplex-agent-扩展模块-api>) / [Java/JNI 第 3 章](<OpenJiuwen Rust API (JNI) 文档.md#3-duplex-agent-扩展模块-api>) / [Java/JNI 示例](<OpenJiuwen Rust API (JNI) 文档.md#47-duplex-agent-使用说明>) |
| A2A | 远程 Agent 客户端、服务端和流式协议数据 | [Rust 扩展接口](<OpenJiuwen Rust API 文档.md#112-扩展模块>) / [Java/JNI 扩展接口](<OpenJiuwen Rust API (JNI) 文档.md#112-扩展模块>) |
| Logging / Error | 日志初始化、`BaseError` 和 `StatusCode` | [Rust 2.7.2](<OpenJiuwen Rust API 文档.md#272-日志与异常>) / [Java/JNI 2.7.2](<OpenJiuwen Rust API (JNI) 文档.md#272-loggersbaseerror-与-errorhelper>) |

## 3. 推荐阅读顺序

### 3.1 原生 Rust 开发

1. 阅读 [Rust API 文档第 1 章](<OpenJiuwen Rust API 文档.md#1-对外接口>)，确认需要的功能接口和数据结构。
2. 在第 2 章查阅核心模块的函数签名、返回值和生命周期要求。
3. 从第 4.1 至 4.5 节选择 Tool、Model、Session、MCP 或 Rail 示例。
4. 参考第 4.6 节完成 Runner、资源、Agent 和 Session 的整体装配。

### 3.2 Java/JNI 开发

1. 阅读 [Java/JNI API 文档第 1 章](<OpenJiuwen Rust API (JNI) 文档.md#1-对外接口>)，选择 Java 对外类。
2. 在第 2 章确认公开方法、返回类型和异常行为。
3. 按第 4 章示例完成 Tool、Model、Session、MCP 和 Agent 集成。
4. 使用 Duplex Agent 时，同时阅读第 3 章的装配约束和第 4.7 节的 Java 示例。

## 4. 当前边界

- `openjiuwen-core` 是原生 Rust API 的事实来源；中文文档只整理稳定且适合业务接入的公开接口。
- `run_workflow*` 和 `run_agent_group*` 当前仍是占位能力，实际调用会返回配置错误。
- 原生 Rust 已提供 Duplex Agent 的核心类型和部分 A2A 基础组件，但完整 Duplex A2A Host/Worker 接入仍在完善，因此 Rust 文档暂不提供对应完整示例。
- Java/JNI 文档描述的是 Java 对外能力，其中部分装配和桥接由 Java 层或 `openjiuwen-jni` 完成，不能据此推断原生 Rust 已存在同名的一体化接口。
- Android、HarmonyOS 和其他端侧接口仍在建设时，以产品简介和各目标 crate 的最新状态为准。

## 5. 文档维护

| 变更类型 | 需要更新的文档 |
| --- | --- |
| `openjiuwen-core` 新增、删除或修改公开 Rust 接口 | Rust API 文档及本入口的模块导航 |
| Java 对外类、公开方法或生命周期发生变化 | Java/JNI API 文档 |
| JSON 字段、流式事件、MCP 或 A2A 协议边界变化 | 两份 API 文档和对应示例 |
| 新增完整语言绑定 | 本入口的文档选择和阅读路径 |
| 能力从占位状态变为可用 | 对应接口说明、当前边界和可编译示例 |

发布版本应保存对应版本的 Rustdoc 和中文 API 文档。主分支文档反映当前源码状态，不覆盖已经发布的历史版本文档。
