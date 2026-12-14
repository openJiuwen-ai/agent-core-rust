# Rust 编译特性与功能裁剪

本文说明 `openjiuwen-core` 的 Cargo feature 划分、预设档位与主要依赖关系。[English](en/Rust编译特性与功能裁剪.md)

## 1. 一级、二级 feature 的划分

### 1.1 划分方式

| 类别 | 数量 | 作用 | 示例 |
| --- | ---: | --- | --- |
| 一级 feature | 19 | 按模块组织能力；其中 `models`、`tools`、`store`、`memory` 聚合各自全部二级 feature | `models`、`workflow`、`react_agent`、`skills` |
| 二级 feature | 21 | 按模型 provider、工具类型、存储后端或记忆引擎选择能力 | `models-openai`、`tools-mcp`、`store-sqlite` |
| 内部辅助 feature | 5 | 表达 Agent 实现或多个模块共享的能力，由上层 feature 自动带入；其中 `net-http` 额外携带外部依赖 `reqwest` | `controller`、`multi_agent_bridge`、`net-http` |
| 档位 feature | 4 | 提供预设能力组合，可以继续叠加其他 feature | `l0`、`l1`、`l2`、`full` |
| 默认入口 | 1 | 同时启用全量能力和默认日志上限 | `default = ["max_level_debug", "full"]` |
| 日志 feature | 6 | 独立控制编译期日志上限，每次最多选择一个 | `max_level_info` |

当前共声明 56 个 feature。一级、二级描述的是组织粒度，与 `l0/l1/l2` 档位及架构层级是不同概念；目前只有 `models`、`tools`、`store`、`memory` 四个模块设置了二级 feature。`skills` 是一级 feature，没有二级 feature。`duplex_core` 是 Duplex 本地核心（无 MCP）；`duplex_local = duplex_core + tools-mcp`；`duplex_agent = duplex_local + a2a_remote`。`net-http` 是跨模块的出站 HTTP(S) 客户端基座（`dep:reqwest`），不按目录切片，由十个网络消费刀自动带入（见 §3.1）。

### 1.2 一级、二级 feature 与档位对照

下表适用于 **Rust core 单独构建且关闭默认 feature** 的情况。`Yes` 表示对应行的 feature 被档位直接或间接启用；有二级 feature 时按二级名称判断，一级列仅表示归属。`—` 表示没有启用该 feature，不能据此推断整个模块都被移除。

JNI/AAR 的 `l0/l1/l2/full` 直接转发 core 同名预设；设备精简组合使用 JNI 专用
`cockipt_device`（SQLite / 长期记忆 / `multi_agent` + `duplex_local`，经 duplex 带入 MCP，
排除 A2A 与 `memory-external`）或 `cockipt_device_no_mcp`（同上但使用 `duplex_core`，
不包含 MCP），不改动 core 预设。
Redis 与 HTTP embedding/reranker 后端均不启用；设备档可用宿主 Embedding 回调。
构建配置、Java API 裁剪及迁移说明见 [JNI 编译特性与功能裁剪](JNI编译特性与功能裁剪.md)。

| 层级 / 模块 | 一级 feature | 二级 feature | 能力说明 | L0 | L1 | L2 | FULL（默认能力） |
| --- | --- | --- | --- | :---: | :---: | :---: | :---: |
| models | `models` | `models-core` | 模型接口、消息、配置与注册基础面 | Yes | Yes | Yes | Yes |
| models | `models` | `models-openai` | OpenAI 兼容模型客户端 | Yes | Yes | Yes | Yes |
| models | `models` | `models-dashscope` | DashScope 多模态客户端 | — | Yes | Yes | Yes |
| models | `models` | `models-inference-affinity` | Inference Affinity 客户端 | — | Yes | Yes | Yes |
| models | `models` | `models-custom` | 函数式自定义模型客户端 | — | Yes | Yes | Yes |
| tools | `tools` | `tools-core` | 工具接口、描述与执行上下文 | Yes | Yes | Yes | Yes |
| tools | `tools` | `tools-local` | 本地函数工具 `LocalFunction` | Yes | Yes | Yes | Yes |
| tools | `tools` | `tools-mcp` | MCP 客户端、传输与工具接入 | — | Yes | Yes | Yes |
| tools | `tools` | `tools-rest` | REST / OpenAPI 工具适配 | — | Yes | Yes | Yes |
| store | `store` | `store-core` | 存储接口与检查点基础面 | Yes | Yes | Yes | Yes |
| store | `store` | `store-inmemory` | 进程内存储后端 | Yes | Yes | Yes | Yes |
| store | `store` | `store-sqlite` | SQLite 存储后端 | — | Yes | Yes | Yes |
| store | `store` | `store-redis` | Redis 存储后端 | — | Yes | Yes | Yes |
| store | `store` | `store-net` | HTTP embedding / reranker 后端 | — | Yes | Yes | Yes |
| plugin | `plugin` | — | 动态库插件加载 | — | — | Yes | Yes |
| session | `session` | — | 会话、状态与检查点管理 | Yes | Yes | Yes | Yes |
| context | `context` | — | 上下文管理 | Yes | Yes | Yes | Yes |
| skills | `skills` | — | `SKILL.md` 技能资产、GitHub 拉取与技能提示词 | — | — | Yes | Yes |
| memory | `memory` | `memory-core` | 记忆契约、错误与事件基础面 | — | Yes | Yes | Yes |
| memory | `memory` | `memory-longterm` | 长期记忆引擎（模型抽取 + 搜索 + 管理面） | — | Yes | Yes | Yes |
| memory | — | `memory-longterm-lite` | 独立 Lite 长期记忆引擎，按需显式开启 | — | — | — | — |
| memory | `memory` | `memory-graph` | 知识图谱记忆引擎 | — | — | Yes | Yes |
| memory | `memory` | `memory-lite` | 文件式编码记忆及 SQLite 索引 | — | — | Yes | Yes |
| memory | `memory` | `memory-external` | 外部记忆 provider 接入框架 | — | Yes | Yes | Yes |
| memory | `memory` | `memory-external-openjiuwen` | `OpenJiuwenMemoryProvider` 适配 | — | — | Yes | Yes |
| memory | `memory` | `memory-dreaming` | 空闲期后台记忆调度 | — | — | Yes | Yes |
| workflow | `workflow` | — | 工作流及其图执行引擎 | — | — | Yes | Yes |
| react_agent | `react_agent` | — | ReAct Agent | Yes | Yes | Yes | Yes |
| controller_agent | `controller_agent` | — | Controller Agent | — | — | Yes | Yes |
| duplex_agent | `duplex_core` | — | Duplex 本地核心（无 MCP / A2A：DuplexReActAgent、controller、duplex turns、进程内 P2P） | — | — | Yes | Yes |
| duplex_agent | `duplex_local` | — | Duplex 本地执行面 = `duplex_core` + MCP（无 A2A） | — | — | Yes | Yes |
| duplex_agent | `duplex_agent` | — | Duplex Agent 全量（本地执行面 + 远程 A2A） | — | — | Yes | Yes |
| runner | `runner` | — | Runner 的 MQ / 服务适配扩展 | Yes | Yes | Yes | Yes |
| A2A Server | `a2a_server` | — | A2A 服务端及 Agent 托管执行 | — | — | Yes | Yes |
| A2A Client | `a2a_client` | — | A2A SDK 客户端 | — | Yes | Yes | Yes |
| A2A Remote | `a2a_remote` | — | A2A 远程 Agent 挂载、注册与流式包装 | — | — | Yes | Yes |
| multi_agent | `multi_agent` | — | 多 Agent 编排 | — | — | Yes | Yes |

| 易混淆项 | 当前定义 |
| --- | --- |
| 一级聚合与二级选择 | `models`、`tools`、`store`、`memory` 分别启用本组全部二级 feature；按需裁剪时可直接选二级名称。例如 `tools-local` 不会自动启用整个 `tools` 聚合。 |
| `*-core` | 是已声明的 feature 名称，其对应基础接口当前常驻编译。因此 L0 未启用 `memory-core`，仍有记忆契约、错误与事件接口。 |
| `models-dashscope` | 控制多模态客户端；文本 chat 的 `DashScope` 注册由 `models-openai` 提供。 |
| `memory-longterm` | 当前有效名称，不是 `memory-long-term`。 |
| `memory-longterm-lite` vs `memory-lite` | 前者是长期记忆引擎的快链路精简版（三元组 K-V，宿主存储模式，memory AAR 0.2.0 的编译面）；后者是文件式编码记忆引擎（`memory::lite`，独立 SQLite 索引），两者互不相关。 |
| `memory-external-openjiuwen` | L1 不包含此适配；同时开启 `memory-longterm` 和 `memory-external` 也不会自动启用它。 |

### 1.3 内部辅助 feature

| feature | 自动带入方 | L0 | L1 | L2 | FULL |
| --- | --- | :---: | :---: | :---: | :---: |
| `controller` | `controller_agent`、`duplex_agent` | — | — | Yes | Yes |
| `operator` | `react_agent` | Yes | Yes | Yes | Yes |
| `global_resource_registry` | `react_agent`、`multi_agent` | Yes | Yes | Yes | Yes |
| `multi_agent_bridge` | `multi_agent` | — | — | Yes | Yes |
| `net-http` | `models-openai`、`models-inference-affinity`、`tools-rest`、`tools-mcp`、`store-net`、`memory-external`、`memory-lite`、`skills`、`workflow`、`a2a_remote`（`models-dashscope` 经 `models-openai` 传递） | Yes | Yes | Yes | Yes |

`net-http` 携带 `dep:reqwest`（0.12 + rustls）。恒在底座中的两个触点随刀门控：`common::security` 的三个 TLS `ClientBuilder` 函数随 `net-http`；`a2a/client/discovery` 的 well-known 卡片解析器折叠进 `a2a_remote`（唯一消费方）。L0 经 `models-openai` 带入，与 reqwest optional 化之前「无条件依赖」的行为一致。

## 2. `l0/l1/l2/full` 的能力组合

| 档位 | 组合方式 | 主要能力 | 典型选择依据 |
| --- | --- | --- | --- |
| `l0` | 模型 / 工具 / 存储的基础二级 feature，加会话、上下文、ReAct 和 Runner | OpenAI 兼容调用、本地函数工具、进程内存储、单 Agent 执行 | 使用基础 ReAct 链路，避免 MCP、SQLite、Redis 和 A2A SDK 依赖 |
| `l1` | `l0` 加模型 provider、MCP / REST、SQLite / Redis / HTTP 存储后端、长期 / 外部记忆和 A2A 客户端 | 扩展模型、工具、持久化与客户端集成 | 需要后端集成，但暂不需要 Workflow、Duplex、多 Agent 和 A2A 服务端 |
| `l2` | 当前为 `l2 = ["full"]` | core 全量功能 | 按预设档位接入全量能力 |
| `full` | 聚合全部 19 个一级 feature | core 全量功能 | 使用全部能力；也是默认构建的功能集合 |

core 当前满足 `l0 ⊆ l1 ⊆ l2 = full`。`l0/l1/l2/full` 都不指定日志上限；只有默认入口额外选择 `max_level_debug`。因此 `--no-default-features --features full` 的日志配置与默认构建不同。

Cargo feature 按并集合并：开启 `l0` 不会关闭已经启用的 `full`。裁剪时需要关闭默认 feature，并检查其他依赖方是否仍在启用全量能力；例如同时构建启用了 core `full` 的 Python 绑定或默认 Full 的 JNI 绑定，会扩大 core 的实际 feature 集合。

## 3. 依赖关系

### 3.1 主要自动依赖

除四个一级聚合外，以下依赖会影响组合后的能力和依赖图。表内列出直接依赖，其依赖也会继续展开；`dep:` 项为可选三方依赖。

| 启用的 feature | 自动启用的 feature / 依赖 | 影响 |
| --- | --- | --- |
| `context` | `session` | 上下文组合包含会话 |
| `skills` | `net-http` | GitHub 拉取走 reqwest（`remote_skill_util.rs`） |
| `react_agent` | `operator`、`global_resource_registry` | 带入执行和资源管理基础能力；不启用 Controller 运行时 |
| `controller_agent` | `controller` | 带入共享 Controller |
| `workflow` | `react_agent`、`dep:pest`、`dep:pest_derive`、`dep:regex`、`net-http` | 包含 ReAct 组件依赖；条件表达式与 llm 组件解析用 regex；http 工具组件走 reqwest；图引擎随 Workflow 编译 |
| `duplex_core` | `react_agent`、`controller`、`dep:regex` | Duplex 本地核心：controller、turns、P2P，不含 MCP / A2A；XML 对齐/闭合/进度解析用 regex |
| `duplex_local` | `duplex_core`、`tools-mcp` | Duplex 本地执行面：在本地核心上增加 MCP task，不含 A2A |
| `duplex_agent` | `duplex_local`、`a2a_remote` | 在本地执行面上增加 A2A 远程接入和 SDK 客户端 |
| `multi_agent` | `react_agent`、`multi_agent_bridge`、`global_resource_registry` | 自动包含 ReAct 及团队桥接能力 |
| `a2a_server` | `duplex_agent`、`controller_agent`、`store-redis`、`dep:a2a-server-lf`、`dep:axum`、`dep:a2a-pb` | 服务端会连带 Duplex、客户端和 Redis |
| `a2a_client` | `dep:a2a-client-lf`、`dep:reqwest-sdk` | 引入 A2A SDK 客户端及其 HTTP 依赖 |
| `a2a_remote` | `a2a_client`、`net-http` | 启用 A2A 远程接入；可与 `react_agent` 组合，无需 Duplex 或 Controller 运行时；well-known 卡片拉取走 reqwest |
| `plugin` | `dep:libloading` | 引入动态库加载 |
| `models-dashscope` | `models-core`、`models-openai` | 多模态实现复用 OpenAI 兼容 chat |
| `models-openai` / `models-inference-affinity` | `models-core`、`net-http` | OpenAI 兼容与 Inference Affinity 客户端走 reqwest |
| `tools-mcp` | `tools-core`、`dep:rmcp`、`dep:reqwest-sdk`、`net-http` | 引入 MCP SDK 和 HTTP 依赖 |
| `tools-rest` | `tools-core`、`net-http` | REST 工具的 HTTP 调用 |
| `store-sqlite` / `store-redis` | `store-core`，分别加 `dep:rusqlite` / `dep:redis` | 引入对应数据库依赖 |
| `store-net` | `store-core`、`net-http` | HTTP embedding / reranker 后端的 HTTP 客户端 |
| `memory-lite` | `memory-core`、`memory-longterm`、`dep:rusqlite`、`dep:regex`、`net-http` | 引入长期记忆和自身 SQLite 索引；分词与文件名判定用 regex；HTTP embedding 通道走 reqwest；不会启用 `store-sqlite` |
| `memory-longterm-lite` | `memory-core` | 长期记忆 lite 引擎（2026-12 从 `memory::long_term` 拆出的快链路精简实现，**不依赖 `memory-longterm`**：fastpath 数据文件为复制件独立演化）；无模型抽取、无 SQL 存储、无三方依赖 |
| `memory-graph` | `memory-core`、`dep:regex` | LLM 响应解析用 regex |
| `memory-external` | `memory-core`、`net-http` | mem0 / HTTP provider 走 reqwest |
| `memory-external-openjiuwen` | `memory-external`、`memory-longterm` | 启用 OpenJiuwen 记忆适配所需的两个引擎面 |
| `net-http` | `dep:reqwest` | 出站 HTTP(S) 客户端基座（reqwest 0.12 + rustls）与 `common::security` 的 TLS 助手面；窄面（不带任何网络刀）出图省约 900KB |

依赖收窄说明（2026-11-26 AAR 瘦身）：

- `regex` 已 optional 化（随 `duplex_core` / `memory-graph` / `memory-lite` / `workflow` 四刀）；fastpath 词典匹配、session 与 context 底座解析已改为确定性手写扫描器。workspace 的 `env_logger` 关闭了 default 中的 `regex`（`env_filter` 传递路径）：`RUST_LOG` 的 `/regex/` 形式过滤器随之不可用，level / target 过滤不受影响。
- `reqwest`（0.12）随 `net-http` 刀 optional 化；0.13（`reqwest-sdk`）维持随 `a2a_client` / `tools-mcp` 两刀，两版本互不干扰。
