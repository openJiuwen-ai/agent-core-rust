# 编译特性与功能裁剪

本文说明 `openjiuwen-core` 的 Cargo feature 划分、预设档位、实际裁剪边界，以及多语言绑定的选择方式。[English](../../../en/2.开发指南/编译特性与功能裁剪/Readme.md)

## 1. 一级、二级 feature 的划分

### 1.1 划分方式

| 类别 | 数量 | 作用 | 示例 |
| --- | ---: | --- | --- |
| 一级 feature | 16 | 按模块组织能力；其中 `models`、`tools`、`store`、`memory` 聚合各自全部二级 feature | `models`、`workflow`、`react_agent` |
| 二级 feature | 21 | 按模型 provider、工具类型、存储后端或记忆引擎选择能力 | `models-openai`、`tools-mcp`、`store-sqlite` |
| 内部辅助 feature | 4 | 表达 Agent 实现依赖的共享能力，由上层 feature 自动带入 | `controller`、`multi_agent_bridge` |
| 档位 feature | 4 | 提供预设能力组合，可以继续叠加其他 feature | `l0`、`l1`、`l2`、`full` |
| 默认入口 | 1 | 同时启用全量能力和默认日志上限 | `default = ["max_level_debug", "full"]` |
| 日志 feature | 6 | 独立控制编译期日志上限，每次最多选择一个 | `max_level_info` |

当前共声明 52 个 feature。一级、二级描述的是组织粒度，与 `l0/l1/l2` 档位及架构层级是不同概念；目前只有 `models`、`tools`、`store`、`memory` 四个模块设置了二级 feature。

### 1.2 一级、二级 feature 与档位对照

下表适用于 **Rust core 单独构建且关闭默认 feature** 的情况。`Yes` 表示对应行的 feature 被档位直接或间接启用；有二级 feature 时按二级名称判断，一级列仅表示归属。`—` 表示没有启用该 feature，不能据此推断整个模块都被移除，实际边界见第 3 章。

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
| memory | `memory` | `memory-core` | 记忆契约、错误与事件基础面 | — | Yes | Yes | Yes |
| memory | `memory` | `memory-longterm` | 长期记忆引擎 | — | Yes | Yes | Yes |
| memory | `memory` | `memory-graph` | 知识图谱记忆引擎 | — | — | Yes | Yes |
| memory | `memory` | `memory-lite` | 文件式编码记忆及 SQLite 索引 | — | — | Yes | Yes |
| memory | `memory` | `memory-external` | 外部记忆 provider 接入框架 | — | Yes | Yes | Yes |
| memory | `memory` | `memory-external-openjiuwen` | `OpenJiuwenMemoryProvider` 适配 | — | — | Yes | Yes |
| memory | `memory` | `memory-dreaming` | 空闲期后台记忆调度 | — | — | Yes | Yes |
| workflow | `workflow` | — | 工作流及其图执行引擎 | — | — | Yes | Yes |
| react_agent | `react_agent` | — | ReAct Agent | Yes | Yes | Yes | Yes |
| controller_agent | `controller_agent` | — | Controller Agent | — | — | Yes | Yes |
| duplex_agent | `duplex_agent` | — | Duplex Agent | — | — | Yes | Yes |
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
| `tools-skill` | 当前没有这个 feature；技能资产能力位于常驻的 `skills` 模块，经 `agents::skills` 公开。 |
| `memory-longterm` | 当前有效名称，不是 `memory-long-term`。 |
| `memory-external-openjiuwen` | L1 不包含此适配；同时开启 `memory-longterm` 和 `memory-external` 也不会自动启用它。 |

### 1.3 内部辅助 feature

| feature | 自动带入方 | L0 | L1 | L2 | FULL |
| --- | --- | :---: | :---: | :---: | :---: |
| `controller` | `controller_agent`、`duplex_agent` | — | — | Yes | Yes |
| `operator` | `react_agent` | Yes | Yes | Yes | Yes |
| `global_resource_registry` | `react_agent`、`multi_agent` | Yes | Yes | Yes | Yes |
| `multi_agent_bridge` | `multi_agent` | — | — | Yes | Yes |

这些名称主要用于表达内部依赖，通常由业务 feature 自动启用。`controller` 控制运行时的局部裁剪，其共享数据继续常驻；其余三个辅助 feature 对应的模块目前常驻编译。

## 2. `l0/l1/l2/full` 的能力组合

| 档位 | 组合方式 | 主要能力 | 典型选择依据 |
| --- | --- | --- | --- |
| `l0` | 模型 / 工具 / 存储的基础二级 feature，加会话、上下文、ReAct 和 Runner | OpenAI 兼容调用、本地函数工具、进程内存储、单 Agent 执行 | 使用基础 ReAct 链路，避免 MCP、SQLite、Redis 和 A2A SDK 依赖 |
| `l1` | `l0` 加模型 provider、MCP / REST、SQLite / Redis / HTTP 存储后端、长期 / 外部记忆和 A2A 客户端 | 扩展模型、工具、持久化与客户端集成 | 需要后端集成，但暂不需要 Workflow、Duplex、多 Agent 和 A2A 服务端 |
| `l2` | 当前为 `l2 = ["full"]` | core 全量功能 | 按预设档位接入全量能力 |
| `full` | 聚合全部 16 个一级 feature | core 全量功能 | 使用全部能力；也是默认构建的功能集合 |

core 当前满足 `l0 ⊆ l1 ⊆ l2 = full`。`l0/l1/l2/full` 都不指定日志上限；只有默认入口额外选择 `max_level_debug`。因此 `--no-default-features --features full` 的日志配置与默认构建不同。

Cargo feature 按并集合并：开启 `l0` 不会关闭已经启用的 `full`。裁剪时需要关闭默认 feature，并检查其他依赖方是否仍在启用全量能力；例如同时构建固定依赖 core `full` 的 Python / JNI 绑定，会扩大 core 的实际 feature 集合。

## 3. 依赖关系与实际裁剪边界

### 3.1 主要自动依赖

除四个一级聚合外，以下依赖会影响组合后的能力和依赖图。表内列出直接依赖，其依赖也会继续展开；`dep:` 项为可选三方依赖。

| 启用的 feature | 自动启用的 feature / 依赖 | 影响 |
| --- | --- | --- |
| `context` | `session` | 上下文组合包含会话 |
| `react_agent` | `operator`、`global_resource_registry` | 带入执行和资源管理基础能力；不启用 Controller 运行时 |
| `controller_agent` | `controller` | 带入共享 Controller |
| `workflow` | `react_agent`、`dep:pest`、`dep:pest_derive` | 包含 ReAct 组件依赖；图引擎随 Workflow 编译 |
| `duplex_agent` | `react_agent`、`controller`、`tools-mcp`、`a2a_remote` | 自动包含 MCP、A2A 远程接入和 SDK 客户端 |
| `multi_agent` | `react_agent`、`multi_agent_bridge`、`global_resource_registry` | 自动包含 ReAct 及团队桥接能力 |
| `a2a_server` | `duplex_agent`、`controller_agent`、`store-redis`、`dep:a2a-server-lf`、`dep:axum`、`dep:a2a-pb` | 服务端会连带 Duplex、客户端和 Redis |
| `a2a_client` | `dep:a2a-client-lf`、`dep:reqwest-sdk` | 引入 A2A SDK 客户端及其 HTTP 依赖 |
| `a2a_remote` | `a2a_client` | 启用 A2A 远程接入；可与 `react_agent` 组合，无需 Duplex 或 Controller 运行时 |
| `plugin` | `dep:libloading` | 引入动态库加载 |
| `models-dashscope` | `models-core`、`models-openai` | 多模态实现复用 OpenAI 兼容 chat |
| `tools-mcp` | `tools-core`、`dep:rmcp`、`dep:reqwest-sdk` | 引入 MCP SDK 和 HTTP 依赖 |
| `store-sqlite` / `store-redis` | `store-core`，分别加 `dep:rusqlite` / `dep:redis` | 引入对应数据库依赖 |
| `memory-lite` | `memory-core`、`memory-longterm`、`dep:rusqlite` | 引入长期记忆和自身 SQLite 索引；不会启用 `store-sqlite` |
| `memory-external-openjiuwen` | `memory-external`、`memory-longterm` | 启用 OpenJiuwen 记忆适配所需的两个引擎面 |


### 3.2 实际裁剪边界

| 模块 / 能力 | 当前编译边界 | 关闭 feature 后的结果 |
| --- | --- | --- |
| ReAct / Controller Agent / Duplex / Multi-Agent / Plugin | 实现模块由对应 feature 门控 | 移除对应实现，保留共享 Agent 基础契约 |
| Workflow / 图执行 | 两者都随 `workflow`，没有独立 `graph` feature | 工作流和图执行模块一起移除 |
| `models` / `tools` / `store` / `memory` | 门面常驻；provider、工具、后端和引擎由二级 feature 门控 | 保留基础接口，移除未选择的实现 |
| `session` / `context` | 模块目前常驻编译 | 关闭同名 feature 不会移除整个模块 |
| `controller` | `task` / `schema` / `config` 及其公开数据接口常驻；`base` / `controller_access` / `modules` 及其运行时导出需要 `controller` | 移除任务执行、调度、任务管理和事件队列；保留 `TaskStatus` 等类型供 `AgentResult` 等基础契约使用。`controller_agent` 和 `duplex_agent` 自动启用它，独立 `react_agent` 不启用 |
| `ReactTaskExecutor` | 实现与 `agents::ReactTaskExecutor` 导出同时要求 `react_agent` 和 `controller` | 接入 Controller 任务调度时可用；直接调用 `ReActAgent` 不需要此适配器 |
| `operator` / 资源注册表 / 团队桥接 | 内部基础模块目前常驻编译 | 未启用辅助 feature 名称时，模块仍参与编译 |
| `store-inmemory` / `*-core` | 基础实现和接口目前常驻编译 | 不启用这些 feature 名称仍保留基础代码 |
| Runner | 主入口常驻；MQ / 服务适配随 `runner`，MCP 随 `tools-mcp`，团队随 `multi_agent` | 关闭 `runner` 不会移除 `Runner` 类型 |
| A2A | 公共类型常驻；SDK 客户端随 `a2a_client`，服务端随 `a2a_server` | 关闭客户端 / 服务端 feature 不会移除全部 A2A 公共代码 |
| 远程 Agent 接入 | 共享客户端抽象需要 `runner` 或 `a2a_remote`；A2A 挂载与包装随 `a2a_remote`，MQ 随 `runner` | 单独选择 `a2a_client` 只提供 SDK 客户端，不含远程 Agent 挂载 |
| 技能和 Agent 契约 | `skills` 和 `agent_base` 常驻编译 | 没有 `tools-skill` 或独立 `agent_base` feature 可关闭 |

外部记忆 `PluginMemoryProvider` 同时要求 `memory-external` 和 `plugin`。编译进来的能力仍需在运行时配置模型、数据库、远程服务或插件，feature 不负责初始化。

迁移时，若原先只启用 `react_agent` 或 `l0/l1`，却使用了 `ReactTaskExecutor` 或 Controller 运行时接口，需要额外启用 `controller`。默认构建和 `full` 已包含该 feature，共享数据接口保持可用。

L0 仍保留 core 的非可选依赖，例如 `reqwest` 0.12 和 A2A 公共类型依赖 `a2a-lf`。即使只选 `--no-default-features` 空集，也会保留基础模块。依赖数量、产物体积和 RSS 应在相同平台、工具链与构建参数下实测，不能直接从能力矩阵推算。

## 4. 选择 feature 与构建

以下命令在仓库根目录使用 PowerShell / Bash 执行，需要 Rust 1.86+。命令使用已有 `Cargo.lock`，首次下载依赖可能需要网络；编译检查不需要模型密钥或运行中的数据库。

| 目标 | 命令 |
| --- | --- |
| 默认全量构建，日志上限为 debug | `cargo build -p openjiuwen-core --locked --release` |
| L0，日志上限为 info | `cargo build -p openjiuwen-core --locked --release --no-default-features --features l0,max_level_info` |
| L1，日志上限为 info | `cargo build -p openjiuwen-core --locked --release --no-default-features --features l1,max_level_info` |
| L2，日志上限为 info | `cargo build -p openjiuwen-core --locked --release --no-default-features --features l2,max_level_info` |
| 全量能力，日志上限为 info | `cargo build -p openjiuwen-core --locked --release --no-default-features --features full,max_level_info` |
| 独立 ReAct，使用 OpenAI 客户端与本地工具，不启用 Controller 运行时 | `cargo build -p openjiuwen-core --locked --release --no-default-features --features react_agent,models-openai,tools-local,max_level_info` |
| ReAct 加 Controller 任务适配器 | `cargo build -p openjiuwen-core --locked --release --no-default-features --features react_agent,controller,models-openai,tools-local,max_level_info` |
| L0 增加 MCP | `cargo check -p openjiuwen-core --lib --locked --no-default-features --features l0,tools-mcp,max_level_info` |
| L1 增加 OpenJiuwen 记忆适配 | `cargo check -p openjiuwen-core --lib --locked --no-default-features --features l1,memory-external-openjiuwen,max_level_info` |
| 只检查常驻基础面 | `cargo check -p openjiuwen-core --lib --locked --no-default-features` |
| 查看 L0 的正常依赖 | `cargo tree -p openjiuwen-core --locked --no-default-features --features l0 -e normal` |

Rust 消费方可在 `Cargo.toml` 中使用下列依赖片段；示例假设消费方位于 `crates/<consumer>/`：

```toml
[dependencies]
openjiuwen-core = { path = "../core", default-features = false, features = ["l0", "tools-mcp", "max_level_info"] }
```

| 日志 feature | 编译期上限 |
| --- | --- |
| `max_level_off` | 关闭全部日志 |
| `max_level_error` | error |
| `max_level_warn` | warn |
| `max_level_info` | info |
| `max_level_debug` | debug；默认入口选择此项 |
| `max_level_trace` | trace |

日志与能力档位相互独立。每次最多选择一个 `max_level_*`；不选时，不通过这些 feature 设置日志上限。`RUST_LOG` 可以在编译期上限内调整运行时过滤。全量能力使用 `full`，`--all-features` 会同时启用六个互斥的日志选项。

## 5. 多语言绑定的差异

### 5.1 支持范围

| 入口 | 档位选择 | 绑定自身的能力 feature | 当前限制 |
| --- | --- | --- | --- |
| Rust `openjiuwen-core` | `l0/l1/l2/full` | 16 个一级 feature 与 21 个二级 feature | 可直接组合；需要遵守依赖展开和常驻边界 |
| C / C++ `openjiuwen-capi` | `l0/l1/l2/full` | `react_agent`、`tools`、`workflow`、`duplex_agent` | 默认 `full`；只为已有 C ABI 能力设置开关 |
| HarmonyOS / ArkTS `openjiuwen-napi` | `l0/l1/l2/full` | `react_agent`、`controller_agent`、`models`、`tools`、`store`、`plugin`、`memory`、`workflow`、`runner`、`a2a_client`、`a2a_server`、`duplex_agent`、`multi_agent` | 默认 `full`；绑定接口集合与 core 功能集合分别受控 |
| Python `openjiuwen-py` | 固定 core `full` | 仅日志 feature | `--no-default-features` 不会移除依赖声明中固定的 core `full` |
| Java / JNI `openjiuwen-jni` | 固定 core `full` | 仅日志 feature | 当前没有绑定层的 `l0/l1/l2` 选择 |

### 5.2 绑定档位与 core 档位的对应

下表仅列绑定层新增的能力 feature；基础接口在各档位常驻。相同档位名不代表各语言暴露完全相同的 API。

| 入口 / 档位 | 绑定层启用的能力 feature | 对 core 的影响 |
| --- | --- | --- |
| C ABI `l0` | `react_agent` | core `l0` |
| C ABI `l1` | `l0` 的集合 + `tools` | core `l1`，并启用一级聚合 `tools` |
| C ABI `l2` | `l1` 的集合 + `workflow` | core `l2`，即全量功能 |
| C ABI `full` | `react_agent`、`tools`、`workflow`、`duplex_agent` | core `full`；比 C ABI `l2` 多出绑定层 `duplex_agent` 接口 |
| NAPI `l0` | 无额外能力 feature，保留绑定基础接口 | core `l0`；core 的 ReAct 能力不会自动开启 NAPI 的 `react_agent` 接口 |
| NAPI `l1` | `react_agent`、`controller_agent`、`models`、`tools`、`store` | core `l1` 加 `controller_agent` 和三个一级聚合，范围大于 core 单独选择 `l1` |
| NAPI `l2` | `l1` 的集合 + `a2a_server`、`duplex_agent`、`memory`、`workflow`、`multi_agent` | core `l2`；绑定层未启用 `plugin`、`runner`、`a2a_client` 三个 feature |
| NAPI `full` | 全部 13 个绑定能力 feature | core `full`；比 NAPI `l2` 多出上述三个绑定开关 |

NAPI 的 `tools`、`duplex_agent` 会自动带入绑定层的 `react_agent`，`runner` 会带入 `react_agent` 和 `controller_agent`。NAPI 的 `controller_agent` 还会启用 core 的 `react_agent`，以提供内置 ReAct 任务执行器，但不会额外打开绑定层的 ReAct 接口；NAPI 单独选择 `react_agent` 不启用 Controller 运行时。按单项扩展 NAPI 时以 `l0,<能力>` 为组合起点。

| 检查目标 | 仓库根目录命令（PowerShell / Bash） |
| --- | --- |
| C ABI L0 | `cargo check -p openjiuwen-capi --lib --locked --no-default-features --features l0,max_level_info` |
| NAPI L1 | `cargo check -p openjiuwen-napi --lib --locked --no-default-features --features l1,max_level_info` |

NAPI 的 host 检查用于验证 Rust 侧组合；实际 OHOS 库构建、注册与设备运行还需要 HarmonyOS SDK 和对应目标工具链，见[鸿蒙集成与构建](../基础功能/鸿蒙版本/集成与构建.md)。

## 6. 定义、维护与验证

本指南为人工维护的说明文档，Cargo 不从本文读取配置，本文也不是从源码自动生成的。可执行定义在 manifest 中，实际编译边界在 Rust 条件编译中。

| 内容 | 维护位置 / 依据 |
| --- | --- |
| core 名称、默认值、依赖和档位 | [`crates/core/Cargo.toml`](../../../../crates/core/Cargo.toml) 的 `[features]` |
| 整模块门控 | [`crates/core/src/lib.rs`](../../../../crates/core/src/lib.rs) 中的 `#[cfg(feature = "...")]` |
| 二级实现与导出 | [`models.rs`](../../../../crates/core/src/models.rs)、[`tools.rs`](../../../../crates/core/src/tools.rs)、[`store.rs`](../../../../crates/core/src/store.rs)、[`memory.rs`](../../../../crates/core/src/memory.rs) 及其子模块 |
| 绑定能力与档位 | [`capi/Cargo.toml`](../../../../crates/ffi/capi/Cargo.toml)、[`napi/Cargo.toml`](../../../../crates/ffi/napi/Cargo.toml)、[`py/Cargo.toml`](../../../../crates/ffi/py/Cargo.toml)、[`jni/Cargo.toml`](../../../../crates/ffi/jni/Cargo.toml) |
| 架构依赖约束 | [`docs/architecture/ARCHITECTURE.zh.md`](../../../architecture/ARCHITECTURE.zh.md) |
| core 组合检查 | [`feature-matrix.sh`](../../../../scripts/ci/feature-matrix.sh)：`full` 覆盖、档位、单项 feature 和 FFI 检查 |
| L0 依赖与资源检查 | [`feature-gate-l0.sh`](../../../../scripts/ci/feature-gate-l0.sh)：依赖、体积和 RSS；[`feature-gate-size.sh`](../../../../scripts/ci/feature-gate-size.sh)：绑定产物体积 |
| NAPI 组合与接口集合 | [`napi-tiers.sh`](../../../../scripts/ci/napi-tiers.sh)、[`surfaces.toml`](../../../../crates/ffi/napi/surfaces.toml) |

feature 名称、默认值、依赖、档位或实际 `cfg` 边界变化时，须同步更新中英文文档、绑定和示例。使用按包指定的 `cargo check --lib --locked --no-default-features --features <组合>` 验证裁剪；测试与 workspace 联合构建可能合并其他消费方请求的 feature，因此还需单独检查实际依赖图。全量测试用于验证行为与兼容性。
