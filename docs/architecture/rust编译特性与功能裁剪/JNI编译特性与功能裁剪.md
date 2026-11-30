# JNI 编译特性与功能裁剪

[返回 Core feature 说明](Rust编译特性与功能裁剪.md) · [English](en/JNI编译特性与功能裁剪.md)

本文面向 Java / Android 调用方，说明如何通过配置同时裁剪 Rust Core、JNI 桥接和 AAR 的 Java 接口。Core 的 feature 定义以 [`crates/core/Cargo.toml`](../../../crates/core/Cargo.toml) 为准；JNI 转发和设备组合定义在 [`crates/ffi/jni/Cargo.toml`](../../../crates/ffi/jni/Cargo.toml)。

## 1. 标准档位与设备档位

JNI 的 `l0`、`l1`、`l2`、`full` 分别直接转发 Core 的同名预设，与 Rust 档位保持一致。`cockipt_device` 是 **仅在 JNI 定义** 的设备专用组合，不新增或修改 Rust Core 预设。当前 Core 的 `l2 = ["full"]`，因此 JNI L2 与 Full 的能力和 Java API 相同。

`cockipt_device` 是**非线性**档位：在 `l0` 上增加自定义模型、SQLite、长期记忆，以及 core 的 `multi_agent` / `duplex_local`（后者会带入 `tools-mcp`），但排除标准 L1 的 A2A、`store-net` embedding / reranker、`memory-external`，以及 Workflow / ControllerAgent / 完整 `duplex_agent`（含远程 A2A）。JNI 桥接与 Java API 都以档位名为唯一开关，不再另设 `multi_agent` / `duplex_local` 本地 feature。

`cockipt_device_no_mcp` 是 `cockipt_device` 的**去 MCP** 变体：保留设备基础面（自定义模型、SQLite、长期记忆、宿主 Embedding）、`multi_agent` 与 `duplex_core`（Duplex 本地核心），但**不包含** `tools-mcp`，因此不链 `rmcp` / `reqwest-sdk`，也不注册 MCP JNI 方法或打包 MCP Java 类。它面向只用 local-function 工具、但需要本地异步工具与合并播报的设备宿主。

| 能力 | cockipt_device | cockipt_device_no_mcp |
| --- | :---: | :---: |
| 自定义模型 / SQLite / 长期记忆 / 宿主 Embedding | ✓ | ✓ |
| `multi_agent` + Duplex 本地核心 | ✓（`duplex_local`） | ✓（`duplex_core`） |
| MCP client/tool/async-task（`tools-mcp`） | ✓ | — |
| A2A / Workflow / ControllerAgent / `memory-external` | — | — |

### 1.1 与 Core 相同的模块对照

下表的层级、一级 feature、二级 feature 和能力说明与 [Core 对照表](Rust编译特性与功能裁剪.md) 第 1.2 节相同。`L0`、`L1`、`L2 / Full` 转发同名预设；`cockipt_device` 是 JNI 专用列。`Yes` 表示该档直接或间接启用该行 feature；`—` 表示没有启用该 feature。

| 层级 / 模块 | 一级 feature | 二级 feature | 能力说明 | L0 | cockipt_device | L1 | L2 / Full |
| --- | --- | --- | --- | :---: | :---: | :---: | :---: |
| models | `models` | `models-core` | 模型接口、消息、配置与注册基础面 | Yes | Yes | Yes | Yes |
| models | `models` | `models-openai` | OpenAI 兼容模型客户端 | Yes | Yes | Yes | Yes |
| models | `models` | `models-dashscope` | DashScope 多模态客户端 | — | — | Yes | Yes |
| models | `models` | `models-inference-affinity` | Inference Affinity 客户端 | — | — | Yes | Yes |
| models | `models` | `models-custom` | 函数式自定义模型客户端 | — | Yes | Yes | Yes |
| tools | `tools` | `tools-core` | 工具接口、描述与执行上下文 | Yes | Yes | Yes | Yes |
| tools | `tools` | `tools-local` | 本地函数工具 `LocalFunction` | Yes | Yes | Yes | Yes |
| tools | `tools` | `tools-mcp` | MCP 客户端、传输与工具接入 | — | Yes | Yes | Yes |
| tools | `tools` | `tools-rest` | REST / OpenAPI 工具适配 | — | — | Yes | Yes |
| store | `store` | `store-core` | 存储接口与检查点基础面 | Yes | Yes | Yes | Yes |
| store | `store` | `store-inmemory` | 进程内存储后端 | Yes | Yes | Yes | Yes |
| store | `store` | `store-sqlite` | SQLite 存储后端 | — | Yes | Yes | Yes |
| store | `store` | `store-redis` | Redis 存储后端 | — | — | Yes | Yes |
| store | `store` | `store-net` | HTTP embedding / reranker 后端 | — | — | Yes | Yes |
| plugin | `plugin` | — | 动态库插件加载 | — | — | — | Yes |
| session | `session` | — | 会话、状态与检查点管理 | Yes | Yes | Yes | Yes |
| context | `context` | — | 上下文管理 | Yes | Yes | Yes | Yes |
| skills | `skills` | — | `SKILL.md` 技能资产、GitHub 拉取与技能提示词 | — | — | — | Yes |
| memory | `memory` | `memory-core` | 记忆契约、错误与事件基础面 | — | Yes | Yes | Yes |
| memory | `memory` | `memory-longterm` | 长期记忆引擎 | — | Yes | Yes | Yes |
| memory | `memory` | `memory-graph` | 知识图谱记忆引擎 | — | — | — | Yes |
| memory | `memory` | `memory-lite` | 文件式编码记忆及 SQLite 索引 | — | — | — | Yes |
| memory | `memory` | `memory-external` | 外部记忆 provider 接入框架 | — | — | Yes | Yes |
| memory | `memory` | `memory-external-openjiuwen` | `OpenJiuwenMemoryProvider` 适配 | — | — | — | Yes |
| memory | `memory` | `memory-dreaming` | 空闲期后台记忆调度 | — | — | — | Yes |
| workflow | `workflow` | — | 工作流及其图执行引擎 | — | — | — | Yes |
| react_agent | `react_agent` | — | ReAct Agent | Yes | Yes | Yes | Yes |
| controller_agent | `controller_agent` | — | Controller Agent | — | — | — | Yes |
| duplex_agent | `duplex_local` | — | Duplex 本地执行面（无 A2A） | — | Yes | — | Yes |
| duplex_agent | `duplex_agent` | — | Duplex Agent 全量（本地 + 远程 A2A） | — | — | — | Yes |
| runner | `runner` | — | Runner 的 MQ / 服务适配扩展 | Yes | Yes | Yes | Yes |
| A2A Server | `a2a_server` | — | A2A 服务端及 Agent 托管执行 | — | — | — | Yes |
| A2A Client | `a2a_client` | — | A2A SDK 客户端 | — | — | Yes | Yes |
| A2A Remote | `a2a_remote` | — | A2A 远程 Agent 挂载、注册与流式包装 | — | — | — | Yes |
| multi_agent | `multi_agent` | — | 多 Agent 编排 | — | Yes | — | Yes |

`cockipt_device` 不是标准 L1 的子集：它比 L1 多了 `multi_agent` / `duplex_local`，又缺少 A2A 客户端、`store-net`、`store-redis`、`memory-external`、DashScope / Inference Affinity、`tools-rest` 等。

| feature | 自动带入方 | L0 | cockipt_device | L1 | L2 / Full |
| --- | --- | :---: | :---: | :---: | :---: |
| `controller` | `controller_agent`、`duplex_agent` / `duplex_local` | — | Yes | — | Yes |
| `operator` | `react_agent` | Yes | Yes | Yes | Yes |
| `global_resource_registry` | `react_agent`、`multi_agent` | Yes | Yes | Yes | Yes |
| `multi_agent_bridge` | `multi_agent` | — | Yes | — | Yes |

### 1.2 设备档组合

确切组合如下（只开 core feature；JNI 侧 `cfg` 认的是档位名 `cockipt_device` / `l2` / `full`）：

```toml
# crates/ffi/jni/Cargo.toml 的 [features]
cockipt_device = [
    "openjiuwen-core/l0",
    "openjiuwen-core/models-custom",
    "openjiuwen-core/store-sqlite",
    "openjiuwen-core/memory-longterm",
    "openjiuwen-core/multi_agent",
    "openjiuwen-core/duplex_local",
]

cockipt_device_no_mcp = [
    "openjiuwen-core/l0",
    "openjiuwen-core/models-custom",
    "openjiuwen-core/store-sqlite",
    "openjiuwen-core/memory-longterm",
    "openjiuwen-core/multi_agent",
    "openjiuwen-core/duplex_core",
]
```

`duplex_core` 只包含 Duplex 本地核心（controller / turns / 本地 delegation / 进程内 P2P），不含 MCP；`duplex_local = duplex_core + tools-mcp`；`duplex_agent = duplex_local + a2a_remote`。因此 `cockipt_device_no_mcp` 的 `.so` 不链 `rmcp` / `reqwest-sdk`，也不注册 MCP 或 A2A 桥接方法。

SQLite 变量、消息、配置和不依赖向量的管理操作仍可用。设备档 Java Builder 没有网络 `embedding(...)`；可用 `JniEmbeddingProvider.register` + `Builder.hostEmbedding(providerId)` 注入宿主回调。模型调用仍可能需要网络。

### 1.3 Java 公开面与 Core feature 的差别

上表描述 Rust feature 是否编进 `.so`。Java 类和方法还要看 `java-api-tiers.tsv` / `java-api-cockipt-device.tsv` / `java-api-cockipt-device-no-mcp.tsv` 和源码档位标记。

| Java 表面 | 最低档位 | 与 Core 行的关系 |
| --- | --- | --- |
| `SysOperation` | 全部档位 | JNI 共享 API |
| `RedisStore` / `JniRedisStore` | L0 | 进程内 KV；Core `store-redis` 仍从标准 L1 起 |
| `LongTermMemory`、`ReActAgentMemoryRail` | cockipt_device | 跟随 `memory-longterm` |
| 多智能体 / Duplex 本地 Java 类 | cockipt_device | 跟随 `multi_agent` + `duplex_local`；完整远程 A2A Duplex 仍在 L2 / Full |
| `LongTermMemory.Builder.embedding(...)` | L1 | 依赖 `store-net` |
| `JniEmbeddingProvider` / `Builder.hostEmbedding(...)` | cockipt_device | 宿主回调，不依赖 `store-net` |
| `Skill` / `SkillManager` / `SkillTool` | L0 | Java 本地技能注册；Core `skills` 仍只在 L2 / Full |

设备档仍保留 `WorkflowCard` schema 类型，但不含 workflow 执行 API、ControllerAgent 或 A2A。

## 2. 按配置构建 AAR

编辑 [`android-build.conf`](../../../crates/ffi/jni/scripts/android/android-build.conf)：

```ini
core_profile=cockipt_device
cargo_profile=release
log_feature=max_level_debug
```

| 配置项 | 可选值 | 作用 |
| --- | --- | --- |
| `core_profile` | `l0`、`l1`、`l2`、`cockipt_device`、`cockipt_device_no_mcp`、`full` | 同时选择 Core、JNI 与 Java API 边界 |
| `cargo_profile` | `release`、`size` | 优化与原生输出目录 |
| `log_feature` | `max_level_off/error/warn/info/debug/trace` | 编译期日志上限 |

```sh
export ANDROID_NDK_HOME="<Android NDK root>"
rustup target add aarch64-linux-android
sh crates/ffi/jni/scripts/android/assemble-aar.sh
```

## 3. Java 与 JNI 如何同步裁剪

1. `java-api-tiers.tsv` 声明每个 Java 源文件的最低档位标记。
2. 共享文件使用 `ANDROID_PROFILE_BEGIN:...` / `END`。标准档位可按阶梯理解；`cockipt_device` / `cockipt_device_no_mcp` 是非线性档位，精确成员分别由 `java-api-cockipt-device.tsv` / `java-api-cockipt-device-no-mcp.tsv` 维护。MCP 专用区域内标记为 `:mcp`，仅 `cockipt_device` 与标准 L1+ 包含。
3. Rust 模块与 `JNI_OnLoad` 与第 1.1 节边界一致：长期记忆、宿主 Embedding、MCP、本地多智能体 / Duplex 进入 `cockipt_device`；A2A 基础客户端进入标准 L1；Workflow / 完整 Duplex（含远程 A2A）进入 L2 / Full。
4. `JavaApiProfiles.java` 校验 `classes.jar` 精确类集合与消费方正反向编译。

## 4. 验证与迁移

```sh
# 六档 Java API
sh crates/ffi/jni/scripts/android/profile-matrix.sh --java-only

cargo tree --locked -p openjiuwen-jni --target aarch64-linux-android \
  --no-default-features --features cockipt_device,max_level_debug \
  --depth 1 --prefix none --format '{p}|{f}'
```

需要内置 HTTP embedding、Redis、外部记忆或 A2A 基础客户端时选标准 `l1`；需要全量 Duplex / Workflow 时选 L2 / Full。设备档不能直接沿用网络 `Builder.embedding(...)`，可改用宿主 Embedding 回调。
