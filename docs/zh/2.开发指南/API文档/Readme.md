# OpenJiuwen Rust API 文档总入口

本目录集中维护 OpenJiuwen Core（Rust）的原生 Rust API 和 Java/JNI API 文档。系统定位、分层架构和能力说明请先阅读 [产品简介](../../1.产品简介.md)；具体类型、函数和示例从本页进入对应文档。

当前文档版本：`0.1.0`，与根目录 `Cargo.toml` 中的 workspace 版本保持一致。

![OpenJiuwen Core（Rust）分层架构](../../images/architecture-rust.svg)

## 1. 选择文档

| 使用方式 | 入口文档 | 适用读者 | 接口形式 |
| --- | --- | --- | --- |
| 原生 Rust | [core 模块 API](core.README.md) | 直接依赖 `openjiuwen-core` 的 Rust 应用开发者 | Rust 模块、结构体、trait、异步函数和 Stream |
| 接口统计 | [Rust API Excel（0.1.0）](rust-api-0.1.0.xlsx) | 需要查找接口名称、定义文件及模块统计的开发者 | 源码文本近似统计，包含接口清单和三张统计表；不代替 API 兼容性检查 |
| Java/JNI | [OpenJiuwen Rust API（JNI）文档](<OpenJiuwen Rust API (JNI) 文档.md>) | Java、Android 或其他 JVM 宿主开发者 | `com.openjiuwen.*` Java 类、公开方法及跨语言调用约定 |
| Android 档位 API 汇总 | [L0](jni/L0/L0_api.md) · [cockipt_device](jni/cokpit_device/cokpit_device_api.md) · [L1](jni/L1/L1_api.md) · [L2](jni/L2/L2_api.md) | 按 `core_profile` 核对 AAR 公开面的开发者 | 各档能力边界与 Java 源文件清单 |
| memory 专属 AAR | [jni-memory 模块 API](jni-memory/memory.README.md) | 只需长期记忆能力的 Android 轻端（独立轻量 AAR `memory-core-rust`） | `com.openjiuwen.memory` Java 门面与原生记忆操作 |
| Python 绑定 | [Python 绑定 API 索引](py.README.md) | 通过 `openjiuwen_py` 使用 Rust Core 的 Python 开发者 | `openjiuwen_py.*` Python 类与函数、异步约定、跨语言调用边界 |

Rust 和 Java/JNI 文档描述同一个 Rust Core，但面向不同调用边界，接口名称、所有权模型和生命周期管理方式不能直接混用。

- 原生 Rust 项目以 Rust 文档和 `openjiuwen-core` 公开源码为准。
- Java 项目以 Java/JNI 文档和 Java 对外类为准，不应直接套用 Rust 函数签名。

## 2. 模块导航

原生 Rust 的模块 API 按当前 `openjiuwen-core` crate 门面组织在 `core/<模块>.README.md`（模块总览）和 `core/<模块>/`（具体接口页），模块列表和 feature 条件见[模块 API 索引](core.README.md)。旧版聚合文档保留模块导航；Rust 接入代码应以模块页及当前 Rustdoc 为准。

| 模块 | 主要能力 | 推荐查阅位置 |
| --- | --- | --- |
| Runner / ResourceMgr | 运行时启动停止，Agent、Tool、Model、Prompt 和 MCP 资源管理 | [Rust](core/runner.README.md) / [Java/JNI 2.1](<OpenJiuwen Rust API (JNI) 文档.md#21-runner-与-resourcemgr>) |
| Agents | `BaseAgent`、`ReActAgent`、Agent Card 和能力管理 | [Rust](core/agents.README.md) · [ReActConfig](core/agents/agent.md#reactconfig) / [Java/JNI 完整示例](<OpenJiuwen Rust API (JNI) 文档.md#46-相对完整的-demo>) |
| Models | Model、模型客户端、消息、流式增量和输出解析器 | [Rust](core/models.README.md) · [ModelClientConfig](core/models/model.md#modelclientconfig) / [Java/JNI 2.2](<OpenJiuwen Rust API (JNI) 文档.md#22-llm-功能-api>) |
| Context | 上下文创建、消息窗口、Processor、压缩和持久化 | [Rust](core/context.README.md) / [Java/JNI 2.3](<OpenJiuwen Rust API (JNI) 文档.md#23-contextengine-与-modelcontext>) |
| Session | 会话配置、状态、检查点和流式输出 | [Rust](core/session.README.md) · [Session](core/session/session.md) / [Java/JNI 2.4](<OpenJiuwen Rust API (JNI) 文档.md#24-agentsessionapi>) |
| Controller | 任务、事件、TaskExecutor、TaskManager 和 TaskScheduler | [Rust](core/controller.README.md) / [Java/JNI 2.5](<OpenJiuwen Rust API (JNI) 文档.md#25-controllertaskexecutor-与-dataframe>) |
| Tools / MCP | 本地函数 Tool、MCP 客户端、Provider 和资源访问 | [Rust](core/tools.README.md) · [ToolCard](core/tools/tool.md#struct-toolcard) / [Java/JNI 2.6](<OpenJiuwen Rust API (JNI) 文档.md#26-tool-与-mcp>) |
| AgentRail | Agent、模型和 Tool 生命周期回调 | [Rust](core/agents/rail.README.md) / [Java/JNI 2.7](<OpenJiuwen Rust API (JNI) 文档.md#27-agentrail日志与异常>) |
| Memory | Rust 后端注入、Java/JNI 记忆管理、消息历史和 scope 配置 | [Rust](core/memory.README.md) / [Java/JNI](jni/memory.README.md) |
| Duplex Agent | 本地文本和语音轮次、会话引擎、工具调用与协议适配 | [Rust](core/duplexagent.README.md) / [Java/JNI 第 3 章](<OpenJiuwen Rust API (JNI) 文档.md#3-duplex-agent-扩展模块-api>) / [Java/JNI 示例](<OpenJiuwen Rust API (JNI) 文档.md#47-duplex-agent-使用说明>) · [AgentCommonSDK 会话](jni/duplexagent/session_engine.md) |
| A2A | 远程 Agent 客户端、服务端和流式协议数据 | [Rust](core/a2a.README.md) / [Java/JNI 扩展接口](<OpenJiuwen Rust API (JNI) 文档.md#112-扩展模块>) |
| Common / Logging / Error | 日志初始化、`BaseError` 和 `StatusCode` | [Rust](core/common.README.md) / [Java/JNI 2.7.2](<OpenJiuwen Rust API (JNI) 文档.md#272-loggersbaseerror-与-errorhelper>) |

## 3. 推荐阅读顺序

### 3.1 原生 Rust 开发

1. 阅读 [core 总览](core.README.md)，确认公开模块、导入路径和所需 feature。
2. 进入 `core/<模块>.README.md`，按类型、trait 或子模块选择具体接口页。
3. 在接口页查阅签名、参数、返回值、默认行为和示例。
4. 按 [Runner](core/runner/runner.md)、[ResourceMgr](core/runner/resource_manager/resource_manager.md) 和 [Agents](core/agents.README.md) 完成运行装配。

### 3.2 Java/JNI 开发

1. 阅读 [Java/JNI API 文档第 1 章](<OpenJiuwen Rust API (JNI) 文档.md#1-对外接口>)，选择 Java 对外类。
2. 在第 2 章确认公开方法、返回类型和异常行为。
3. 按第 4 章示例完成 Tool、Model、Session、MCP 和 Agent 集成。
4. 使用 Duplex Agent 时，同时阅读第 3 章的装配约束和第 4.7 节的 Java 示例。

## 4. 当前边界

- `openjiuwen-core` 是原生 Rust API 的事实来源；中文文档只整理稳定且适合业务接入的公开接口。
- `run_workflow*` 和 `run_agent_group*` 当前仍是占位能力，实际调用会返回配置错误。
- [Rust 会话示例](core/duplexagent/duplexagent.md)使用本地模型。接入 A2A 时还需要配置远端服务、路由和传输。
- Java/JNI 文档描述的是 Java 对外能力，其中部分装配和桥接由 Java 层或 `openjiuwen-jni` 完成，不能据此推断原生 Rust 已存在同名的一体化接口。
- Android、HarmonyOS 和其他端侧接口仍在建设时，以产品简介和各目标 crate 的最新状态为准。

## 5. 文档维护

API 文档按“语言/绑定 → 模块 → 接口页”归档；同一主题涉及多种语言时分别维护并互相链接。目录根层维护总入口、包级/语言聚合入口和版本化统计文件，独立接口页统一使用小写下划线文件名，放入所属模块目录。

| 文档类别 | 存放形式 |
| --- | --- |
| 原生 Rust 模块总览 / 接口页 | `core/<模块>.README.md` / `core/<模块>/<接口>.md` |
| Java/JNI 模块总览 / 接口页 | `jni/<模块>.README.md` / `jni/<模块>/<接口>.md` |
| 其他语言绑定 | 独立绑定目录，沿用“模块总览 + 同名模块目录”的结构（Python：`py.README.md` / `py/<模块>.README.md` / `py/<模块>/<接口>.md`） |
| Rust API 统计 | `rust-api-<crate版本>.xlsx` |

移动或新增接口页时，同步维护模块总览、中英文对应页、本入口和文档目录导航；跨语言内容通过链接关联。

| 变更类型 | 需要更新的文档 |
| --- | --- |
| `openjiuwen-core` 新增、删除或修改公开 Rust 接口 | Rust API 文档及本入口的模块导航 |
| Java 对外类、公开方法或生命周期发生变化 | Java/JNI API 文档 |
| JSON 字段、流式事件、MCP 或 A2A 协议边界变化 | 两份 API 文档和对应示例 |
| 新增完整语言绑定 | 本入口的文档选择和阅读路径 |
| 能力从占位状态变为可用 | 对应接口说明、当前边界和可编译示例 |

发布版本应保存对应版本的 Rustdoc 和中文 API 文档。主分支文档反映当前源码状态，不覆盖已经发布的历史版本文档。
