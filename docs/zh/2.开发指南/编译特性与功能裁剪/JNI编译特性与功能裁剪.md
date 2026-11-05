# JNI 编译特性与功能裁剪

[返回 Core feature 说明](Readme.md) · [English](../../../en/2.开发指南/编译特性与功能裁剪/JNI编译特性与功能裁剪.md)

本文面向 Java / Android 调用方，说明如何通过配置同时裁剪 Rust Core、JNI 桥接和 AAR 的 Java 接口。Core 的 feature 定义以 [`crates/core/Cargo.toml`](../../../../crates/core/Cargo.toml) 为准；JNI 转发和设备组合定义在 [`crates/ffi/jni/Cargo.toml`](../../../../crates/ffi/jni/Cargo.toml)。

## 1. 标准档位与设备档位

JNI 的 `l0`、`l1`、`l2`、`full` 分别直接转发 Core 的同名预设。`cockipt_device` 与 `device_multi_agent` 是 **仅在 JNI 定义** 的设备专用组合，不新增或修改 Rust Core 预设。当前 Core 的 `l2 = ["full"]`，因此 JNI L2 与 Full 的能力和 Java API 相同。

`device_multi_agent` 是**非线性**档位：它在 `cockipt_device` 的基础上增加 L2 的多智能体与 Duplex 本地执行面，但排除标准 L1 的 A2A、embedding / reranker，以及 Workflow / ControllerAgent。

| 能力 / 模块 | L0 | cockipt_device | device_multi_agent | 标准 L1 | L2 / Full |
| --- | :---: | :---: | :---: | :---: | :---: |
| OpenAI 兼容模型、ReAct、本地工具 | ✓ | ✓ | ✓ | ✓ | ✓ |
| 上下文、基础 Session / Runner、SysOperation | ✓ | ✓ | ✓ | ✓ | ✓ |
| 自定义模型 Core feature `models-custom` | — | ✓ | ✓ | ✓ | ✓ |
| MCP 基础客户端、工具注册 | — | — | ✓ | ✓ | ✓ |
| SQLite、长期记忆、ReAct 记忆 Rail | — | ✓ | ✓ | ✓ | ✓ |
| 宿主 Embedding 回调 `JniEmbeddingProvider` / `hostEmbedding(...)` | — | ✓ | ✓ | ✓ | ✓ |
| 外部记忆框架 Core feature `memory-external` | — | — | ✓ | ✓ | ✓ |
| DashScope 多模态、Inference Affinity Core feature / Java 客户端类 | — | — | — | ✓ | ✓ |
| REST / OpenAPI 工具 Core feature `tools-rest` | — | — | — | ✓ | ✓ |
| Redis 后端 Core feature `store-redis` | — | — | — | ✓ | ✓ |
| HTTP embedding / reranker Core feature `store-net` | — | — | — | ✓ | ✓ |
| `LongTermMemory.Builder.embedding(...)`（内置 HTTP） | — | — | — | ✓ | ✓ |
| A2A 基础客户端：发现、卡片转换、任务取消 | — | — | — | ✓ | ✓ |
| 多智能体、Duplex 本地执行面、Controller 运行时 | — | — | ✓ | — | ✓ |
| Workflow、ControllerAgent | — | — | — | — | ✓ |
| A2A 服务端、远程 Agent 挂载 / 流式调用 | — | — | — | — | ✓ |
| 图记忆、Lite / Dreaming 记忆、动态插件等 Core feature | — | — | — | — | ✓ |

`device_multi_agent` 仍保留 `WorkflowCard` schema 类型（`Ability` 路由所需），但不包含 workflow 执行 API / JNI bridge、ControllerAgent 或 A2A。表中的 Core feature 表示 Rust 依赖能力，不能据此推断 JNI 已为其提供完整的 Java 包装。例如外部记忆框架、REST 工具和完整 Redis 后端的可配置范围，应结合实际 Java API 与 JNI 实现判断；Java 公开接口见 [JNI API 文档](<../API文档/OpenJiuwen Rust API (JNI) 文档.md>)。Android 的 Java 模型客户端仍受 `java.net.http` 平台限制，模型调用应走既有 JNI 路径，详见 [JNI README](../../../../crates/ffi/jni/README.md#known-limitation-javanethttp)。

`RedisStore` / `JniRedisStore` 虽然名称含 Redis，当前桥接使用的是 `InProcessRedisClient`，属于进程内 KV，不是联网 Redis 后端。因此这些基础包装类在 L0 和设备档仍保留，不表示启用了 `store-redis`。SysOperation 是上下文及工具链共享 API，所有档位保留。

设备档的确切组合如下：

```toml
# crates/ffi/jni/Cargo.toml 的 [features]
cockipt_device = [
    "openjiuwen-core/l0",
    "openjiuwen-core/models-custom",
    "openjiuwen-core/store-sqlite",
    "openjiuwen-core/memory-longterm",
]

device_multi_agent = [
    "openjiuwen-core/l0",
    "openjiuwen-core/models-custom",
    "openjiuwen-core/tools-mcp",
    "openjiuwen-core/store-sqlite",
    "openjiuwen-core/memory-longterm",
    "openjiuwen-core/memory-external",
    "multi_agent",
    "duplex_local",
]
```

`duplex_local` 只包含 Duplex 的本地执行面（`DuplexReActAgent`、controller、duplex turns、进程内 P2P）；`duplex_agent` 才是 `duplex_local + a2a_remote`。因此 `device_multi_agent` 的 `.so` 不链 `a2a_client`，也不注册 JNI 的 A2A 桥接方法。

`cockipt_device` 不启用 `tools-mcp`、`memory-external`、`store-redis`、`store-net`，也不通过 `core/l1` 间接启用它们。SQLite 变量、消息、配置和不依赖向量的管理操作仍可用；未配置任何 embedding 时向量检索返回空列表。设备档 Java Builder 没有网络 `embedding(...)`（依赖 `store-net`）；JSON 传入该 HTTP 配置会返回配置错误。可用 `JniEmbeddingProvider.register` + `Builder.hostEmbedding(providerId)` 注入宿主回调（应用内 HTTP 或端侧模型）。`device_multi_agent` 额外启用 MCP 与外部记忆框架。模型调用仍可能需要网络；移除 `store-net` 并不表示完全移除 HTTP / TLS 依赖。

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
| `core_profile` | `l0`、`l1`、`l2`、`cockipt_device`、`device_multi_agent`、`full` | 同时选择 Core、JNI 与 Java API 边界 |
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
2. 共享文件中使用 `ANDROID_PROFILE_BEGIN:cockipt_device`、`:l1`、`:l2`、`:workflow`、`:a2a_remote` 或 `:controller_agent`，与 `ANDROID_PROFILE_END` 配对，控制方法、字段及相关代码。标准档位的包含关系为 `l0 ⊆ cockipt_device ⊆ l1 ⊆ l2 = full`；`device_multi_agent` 是非线性分支（`cockipt_device ⊂ device_multi_agent`，包含部分 L2 但排除 L1 的 A2A / embedding），其精确 Java 成员集合由 `java-api-device-multi-agent.tsv` 维护。
3. Rust 的模块声明、相关引用与 `JNI_OnLoad` 注册使用相同能力边界。长期记忆与宿主 Embedding 回调进入 `cockipt_device` 及以上；MCP 进入 `device_multi_agent` / 标准 L1 及以上；A2A 基础客户端进入标准 L1 及以上；Workflow / Duplex / A2A 服务端等进入 L2 / Full。
4. `JavaApiProfiles.java` 校验最终 `classes.jar` 的精确类集合、Java 17 字节码和常量池类型引用，并以外部消费方的正反向编译验证支持接口可编译、越档接口不可编译。

例如 `cockipt_device` 可引用 `LongTermMemory` 与 `hostEmbedding(...)`，但不能使用 MCP API、网络 `embedding(...)`、A2A 客户端或 `Runner.runWorkflow(...)`。`device_multi_agent` 可使用 MCP，但仍无标准 L1 的 HTTP embedding / A2A。标准 L1 可以引用 A2A 发现 / 卡片 / 取消接口，但不提供 `A2aCapableRemoteAgent` 的远程挂载和流式工厂。

这些保证针对 Java 类型和方法；字符串、反射及 Map / JSON 动态配置仍需在调用时满足所选能力。应用只能依赖一套档位 AAR，切换后应重新编译。

## 4. 验证与迁移

以下命令均在仓库根目录的 Bash 执行：

```sh
# 只需 JDK 21 / Maven：生成并验证全部六档 Java API。
sh crates/ffi/jni/scripts/android/profile-matrix.sh --java-only

# 需要完整 Android 构建环境：交叉编译、校验 ELF，并打包全部六档。
sh crates/ffi/jni/scripts/android/profile-matrix.sh

# 检查设备档实际启用的 Core feature，不应含 store-redis / store-net / l1 / full。
cargo tree --locked -p openjiuwen-jni --target aarch64-linux-android \
  --no-default-features --features cockipt_device,max_level_debug \
  --depth 1 --prefix none --format '{p}|{f}'
```

完整矩阵还会检查标准 L1 恢复其依赖能力、设备档排除指定 feature，验证 `.so` 为 AArch64、LOAD 段至少按 16 KB 对齐且导出 `JNI_OnLoad`。这些是构建与包边界检查，不能替代真机上模型、MCP 和持久化功能验证。

之前使用“精简 JNI L1”的调用方应改选 `cockipt_device`；需要 MCP / 外部记忆 / 多智能体本地 Duplex 时选 `device_multi_agent`；需要内置 HTTP embedding、Redis 或 A2A 基础客户端时选标准 `l1`。`cockipt_device` 不再包含 MCP，也不能直接沿用网络 `Builder.embedding(...)`，可改用宿主 Embedding 回调。Rust Core 的既有预设、其他语言绑定和桌面默认 Full 不受此设备组合影响。
