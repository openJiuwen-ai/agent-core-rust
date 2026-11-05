# JNI 编译特性与功能裁剪

[返回 Core feature 说明](Readme.md) · [English](../../../en/2.开发指南/编译特性与功能裁剪/JNI编译特性与功能裁剪.md)

本文面向 Java / Android 调用方，说明如何通过配置同时裁剪 Rust Core、JNI 桥接和 AAR 的 Java 接口。Core 的 feature 定义以 [`crates/core/Cargo.toml`](../../../../crates/core/Cargo.toml) 为准；JNI 转发和设备组合定义在 [`crates/ffi/jni/Cargo.toml`](../../../../crates/ffi/jni/Cargo.toml)。

## 1. 标准档位与设备档位

JNI 的 `l0`、`l1`、`l2`、`full` 分别直接转发 Core 的同名预设。`cockipt_device` 是 **仅在 JNI 定义** 的设备专用组合，不新增或修改 Rust Core 预设。当前 Core 的 `l2 = ["full"]`，因此 JNI L2 与 Full 的能力和 Java API 相同。

### 1.1 与 Core 相同的模块对照

下表的层级、一级 feature、二级 feature 和能力说明与 [Core 对照表](Readme.md) 第 1.2 节相同。`L0`、`L1`、`L2 / Full` 转发同名预设，这三列与 Core 表一致；Core 把 L2 和 Full 分成两列，这里因二者相同而合并。`cockipt_device` 是 JNI 专用列。`Yes` 表示该档直接或间接启用该行 feature；`—` 表示没有启用该 feature，不能据此推断整个模块都被移除。

| 层级 / 模块 | 一级 feature | 二级 feature | 能力说明 | L0 | cockipt_device | L1 | L2 / Full |
| --- | --- | --- | --- | :---: | :---: | :---: | :---: |
| models | `models` | `models-core` | 模型接口、消息、配置与注册基础面 | Yes | Yes | Yes | Yes |
| models | `models` | `models-openai` | OpenAI 兼容模型客户端 | Yes | Yes | Yes | Yes |
| models | `models` | `models-dashscope` | DashScope 多模态客户端 | — | — | Yes | Yes |
| models | `models` | `models-inference-affinity` | Inference Affinity 客户端 | — | — | Yes | Yes |
| models | `models` | `models-custom` | 函数式自定义模型客户端 | — | Yes | Yes | Yes |
| tools | `tools` | `tools-core` | 工具接口、描述与执行上下文 | Yes | Yes | Yes | Yes |
| tools | `tools` | `tools-local` | 本地函数工具 `LocalFunction` | Yes | Yes | Yes | Yes |
| tools | `tools` | `tools-mcp` | MCP 客户端、传输与工具接入 | — | — | Yes | Yes |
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
| duplex_agent | `duplex_agent` | — | Duplex Agent | — | — | — | Yes |
| runner | `runner` | — | Runner 的 MQ / 服务适配扩展 | Yes | Yes | Yes | Yes |
| A2A Server | `a2a_server` | — | A2A 服务端及 Agent 托管执行 | — | — | — | Yes |
| A2A Client | `a2a_client` | — | A2A SDK 客户端 | — | — | Yes | Yes |
| A2A Remote | `a2a_remote` | — | A2A 远程 Agent 挂载、注册与流式包装 | — | — | — | Yes |
| multi_agent | `multi_agent` | — | 多 Agent 编排 | — | — | — | Yes |

一级聚合、`*-core`、`models-dashscope`、`memory-longterm` 和 `memory-external-openjiuwen` 的读法与 Core 第 1.2 节的易混淆项相同。设备档里的 `memory-core` 为 `Yes`，是因为 `memory-longterm` 会带入它；L0 仍为 `—`。设备档启用的 feature 都包含在标准 L1 中，因此设备档是标准 L1 的子集。

内部辅助 feature 的带入关系与 [Core 第 1.3 节](Readme.md) 相同。设备档与 L0 在这四项上一致：`operator` 和 `global_resource_registry` 由 `react_agent` 带入。

| feature | 自动带入方 | L0 | cockipt_device | L1 | L2 / Full |
| --- | --- | :---: | :---: | :---: | :---: |
| `controller` | `controller_agent`、`duplex_agent` | — | — | — | Yes |
| `operator` | `react_agent` | Yes | Yes | Yes | Yes |
| `global_resource_registry` | `react_agent`、`multi_agent` | Yes | Yes | Yes | Yes |
| `multi_agent_bridge` | `multi_agent` | — | — | — | Yes |

### 1.2 设备档组合

设备档在 `l0` 上增加 `models-custom`、`store-sqlite`、`memory-longterm`。标准 L1 另有 `models-dashscope`、`models-inference-affinity`、`tools-mcp`、`tools-rest`、`store-redis`、`store-net`、`memory-external`、`a2a_client`。确切组合如下：

```toml
# crates/ffi/jni/Cargo.toml 的 [features]
cockipt_device = [
    "openjiuwen-core/l0",
    "openjiuwen-core/models-custom",
    "openjiuwen-core/store-sqlite",
    "openjiuwen-core/memory-longterm",
]
```

设备档通过上面的显式列表启用能力，不引用 `core/l1`。SQLite 变量、消息、配置和不依赖向量的管理操作仍可用；未配置任何 embedding 时向量检索返回空列表。设备档的 Java Builder 没有网络 `embedding(...)`（依赖 `store-net`）；通过 `fromJson(...)` 或 Agent JSON 传入该 HTTP 配置会返回配置错误。设备档可用 `JniEmbeddingProvider.register` + `Builder.hostEmbedding(providerId)` 注入宿主回调（应用内 HTTP 或端侧模型），无需编入 `store-net`。模型调用仍需要网络。`store-net` 只控制内置 HTTP embedding / reranker 后端。设备档不启用 `tools-mcp`，因此不加载 `rmcp` 和 `reqwest-sdk`。

### 1.3 Java 公开面与 Core feature 的差别

上表描述的是 Rust feature 是否编进该档 `.so`。某一行是 `Yes`，只说明 Core 能力进入了原生库；Java 类和方法还要看 `java-api-tiers.tsv` 和源码里的档位标记。Java 公开接口见 [JNI API 文档](<../API文档/OpenJiuwen Rust API (JNI) 文档.md>)。Android 的 Java 模型客户端仍受 `java.net.http` 平台限制，模型调用应走既有 JNI 路径，详见 [JNI README](../../../../crates/ffi/jni/README.md#known-limitation-javanethttp)。

| Java 表面 | 最低档位 | 与 Core 行的关系 |
| --- | --- | --- |
| `SysOperation` | 全部档位 | JNI 共享 API，Core 对照表中没有同名 feature |
| `RedisStore` / `JniRedisStore` | L0 | 桥接进程内 KV `InProcessRedisClient`。Core `store-redis` 仍只在标准 L1 及以上为 `Yes` |
| `LongTermMemory`、`ReActAgentMemoryRail` | cockipt_device | 跟随 `memory-longterm`，Rail 不是独立 feature |
| 多智能体 Java 类（如 `MultiAgentTeam`） | L2 | 与 Core `multi_agent` 同档。JNI 桥接还依赖 `duplex_agent`，只开 `multi_agent` 编不进这些类 |
| `LongTermMemory.Builder.embedding(...)` | L1 | Java 方法依赖 `store-net`。设备档已有长期记忆，Builder 没有该方法 |
| `JniEmbeddingProvider` / `Builder.hostEmbedding(...)` | cockipt_device | 宿主回调注入 `Embedding`，不依赖 `store-net`；与网络 `embedding(...)` 互斥 |
| `Skill` / `SkillManager` / `SkillTool` | L0 | Java 侧本地技能注册。Core `skills`（`SKILL.md` 与 GitHub 拉取）仍只在 L2 / Full 为 `Yes` |
| `tools-rest`、联网 Redis、`memory-external` 的 provider、图记忆 / Lite / Dreaming / `OpenJiuwenMemoryProvider`、`plugin` | 按第 1.1 节 | Core feature 按上表启用；当前没有与这些 feature 同名的完整 Java 包装，可配置范围以实际类和 JNI 实现为准 |

## 2. 按配置构建 AAR

在仓库根目录使用 Bash，Windows 使用 Git Bash。环境要求：Rust 1.86+、`aarch64-linux-android` target、NDK r28+、JDK 21、Maven，以及 ELF 校验使用的 `file`、`readelf`、`nm`。Android 产物为 arm64-v8a，minSdk 26，Java 17 字节码；首次构建需要访问依赖仓库。

编辑 [`android-build.conf`](../../../../crates/ffi/jni/scripts/android/android-build.conf)：

```ini
core_profile=cockipt_device
cargo_profile=release
log_feature=max_level_debug
```

| 配置项 | 可选值 | 作用 |
| --- | --- | --- |
| `core_profile` | `l0`、`l1`、`l2`、`cockipt_device`、`full` | 同时选择 Core、JNI 与 Java API 边界 |
| `cargo_profile` | `release`、`size` | 选择优化设置与原生输出目录；`size` 使用 `opt-level = "z"` |
| `log_feature` | `max_level_off/error/warn/info/debug/trace`（分别为完整 feature 名） | 选择一个编译期日志上限，与能力档位独立 |

配置使用无多余空格的 `key=value`，三项必须且只能各出现一次；未知键、未知档位或重复项会使构建失败。`build-config.sh` 是共享配置解析器，由构建 / 打包脚本加载，无需单独执行。

```sh
# 仓库根目录，Bash；路径替换为实际 NDK 根目录。
export ANDROID_NDK_HOME="<Android NDK root>"
rustup target add aarch64-linux-android
sh crates/ffi/jni/scripts/android/assemble-aar.sh

# 仅重编原生库，使用相同配置。
sh crates/ffi/jni/build-android.sh
```

也可通过 `ANDROID_BUILD_CONFIG="<配置文件路径>"` 使用独立配置。Android 脚本传递 `--no-default-features --features <core_profile>,<log_feature>`；Cargo feature 是并集，不关闭默认 feature 就会继续带入默认 Full。桌面 Cargo / Maven 默认仍为 Full，并使用完整 Java 源码。

各档独立输出到 `crates/ffi/jni/target/android-dist/<core_profile>/`：

- `agent-core-rust-<version>-<core_profile>.aar`：包含 `classes.jar`、arm64-v8a `.so`、consumer ProGuard 规则与 `build-info.properties`。
- `agent-core-rust-android-<version>-<core_profile>-jniLibs.zip`：同档原生库。

原生中间产物默认位于根目录 `target/aarch64-linux-android/<cargo_profile>/libjiuwenrust_jni.so`；同优化 profile 的不同能力档位共用此路径，构建脚本会记录配置及 SHA-256。`--skip-native` 只允许复用匹配配置及内容指纹的原生库；`--skip-java` 也会继续核验 Java 产物。切换档位时应重新构建整套 AAR，不要手动替换包中的 `.so`。

## 3. Java 与 JNI 如何同步裁剪

Android 构建会生成 `crates/ffi/jni/target/android/<profile>/sources`，不覆盖 `java/` 下供桌面使用的完整源码。

1. `scripts/android/java-api-tiers.tsv` 为每个 Java 源文件声明最低能力档位。新增 / 删除文件必须更新清单，否则构建报错。
2. 共享文件中使用 `ANDROID_PROFILE_BEGIN:cockipt_device`、`:l1` 或 `:l2`，与 `ANDROID_PROFILE_END` 配对，控制方法、字段及相关代码。标签表示最低档位，比较顺序为 `l0 < cockipt_device < l1 < l2 = full`。Core feature 也满足 `l0 ⊆ cockipt_device ⊆ l1 ⊆ l2 = full`；标准 L1 比设备档多 `tools-mcp`、`memory-external` 等能力。
3. Rust 的模块声明、相关引用与 `JNI_OnLoad` 注册使用第 1.1 节同一套模块边界。设备档及以上注册长期记忆和自定义模型；标准 L1 及以上注册 MCP 与 A2A 客户端；L2 / Full 注册 Workflow、Controller、Duplex、多智能体，以及 A2A 服务端和远程挂载。
4. `JavaApiProfiles.java` 校验最终 `classes.jar` 的精确类集合、Java 17 字节码和常量池类型引用，并以外部消费方的正反向编译验证支持接口可编译、越档接口不可编译。

例如设备档可引用 `LongTermMemory`，但调用 `LongTermMemory.builder().embedding(...)`、引用 MCP 或 A2A 客户端类，或调用 `Runner.runWorkflow(...)` 会在 Java 编译时失败。标准 L1 可以引用 MCP 和 A2A 发现 / 卡片 / 取消接口，但不提供 `A2aCapableRemoteAgent` 的远程挂载和流式工厂。

这些保证针对 Java 类型和方法；字符串、反射及 Map / JSON 动态配置仍需在调用时满足所选能力。应用只能依赖一套档位 AAR，切换后应重新编译。

## 4. 验证与迁移

以下命令均在仓库根目录的 Bash 执行：

```sh
# 只需 JDK 21 / Maven：生成并验证全部五档 Java API。
sh crates/ffi/jni/scripts/android/profile-matrix.sh --java-only

# 需要完整 Android 构建环境：交叉编译、校验 ELF，并打包全部五档。
sh crates/ffi/jni/scripts/android/profile-matrix.sh

# 检查设备档实际启用的 Core feature，不应含 multi_agent / memory-external / store-redis / store-net / l1 / full。
cargo tree --locked -p openjiuwen-jni --target aarch64-linux-android \
  --no-default-features --features cockipt_device,max_level_debug \
  --depth 1 --prefix none --format '{p}|{f}'
```

完整矩阵还会检查标准 L1 恢复其依赖能力、设备档排除指定 feature，验证 `.so` 为 AArch64、LOAD 段至少按 16 KB 对齐且导出 `JNI_OnLoad`。这些是构建与包边界检查，不能替代真机上模型、MCP 和持久化功能验证。

之前使用“精简 JNI L1”的调用方应改选 `cockipt_device`；若仍需网络 embedding / Redis 或 A2A 基础客户端，应选标准 `l1`。设备档比此前精简组合进一步移除了 `store-redis` 与 `store-net`，不能直接沿用调用 `Builder.embedding(...)` 的业务源码，即使该调用位于运行时关闭的分支中也需要调整。Rust Core 的既有预设、其他语言绑定和桌面默认 Full 不受此设备组合影响。
