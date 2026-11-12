# Design: memory-jni-aar

> 本文记录**决定方案形态的架构决策**与**关键事实**，供日后回溯。
> 复制来源：`crates/ffi/jni/src/{long_term_memory.rs, agent_memory.rs, helpers.rs, lib.rs}`（只读基准，主线零改动）。

## 1. 已核实的关键事实

1. **三刀组合可编译**（2026-11-12 本机验证）：
   `cargo check -p openjiuwen-core --lib --no-default-features --features memory-longterm,store-sqlite,store-net`
   通过（16s 级）。绑定层消费的全部 core 符号都在该闭包内：
   - `memory::long_term::{LongTermMemory, VariableNames}`、
     `memory::long_term_memory_contract::MemorySearchRequest`（`memory-longterm`）
   - `LongTermMemory::with_sqlite_store{,_without_embedding}`（**`#[cfg(feature =
     "store-sqlite")]` 门控**，`long_term/mod.rs:510/526`——`store-sqlite` 刀
     是硬前提，单 `memory-longterm` 刀编不出引擎构造器）
   - `store::{EmbeddingConfig, OpenAiCompatibleEmbedding}`（**`store-net` 刀**，
     `store/embedding/mod.rs:41-45` 门控——HTTP embedding 后端）
   - `models::{Model, ModelClientConfig, ModelRequestConfig}`、
     `common::exception::{build_error, BaseError, StatusCode}`（恒开底座）
2. **LTM 的 JNI 面极小**：3 个方法（create / search / destroy）+ 句柄注册表；
   `long_term_memory.rs` 211 行、`agent_memory.rs` 163 行、`helpers.rs` 只被
   用到 `new_jstring` / `jni_error_json` 两个函数。
3. **Java 类零依赖**：`JniLongTermMemory.java` 17 行，仅依赖 `NativeLibLoader`
   的 `loadLibrary` 路径（Android 上 AAR 的 `jni/` 目录自动进 APK native lib
   dir，`System.loadLibrary` 直接命中，无需 loader 的提取逻辑）。
4. **主线耦合点**：`react_memory_rail.rs` 依赖 `crate::long_term_memory::
   {MemoryHandle, get_memory}` 与 `crate::agent_memory::{config_error, response}`
   ——剪除主线 memory 面必断 `JniReActAgentMemoryRail`（Java+Rust 两侧），
   这是「复制不剪除」（D1）的直接依据。
5. **主线 AAR 流水线全链路现成且本机可跑**：`build-android.sh`（NDK r28c +
   Windows host 的 `.cmd` twin config 生成）→ `mvn -Pandroid package`（release
   17 + `-parameters`，产物进 `target/android/classes`）→ `assemble-aar.sh`
   （`zip -X` 拼 AAR + `assert-elf.sh` 校验）。
6. **主线 jni crate 钉 `full` 是 P1.0 既定策略**——裁剪必须在**另一座桥**里做，
   不能松动主线。
7. **`register_native_methods` 在 `JNI_OnLoad` 的 Java 帧上执行**：此刻
   ClassLoader 可用，`FindClass("com/openjiuwen/memory/JniLongTermMemory")`
   不需要 `helpers::cache_class_loader` 的 Android 补丁（那是给后续 attach 的
   native 线程用的）。

## 2. 架构决策（D1–D7）

| # | 决策 | 要点 |
|---|---|---|
| **D1** | **复制，不剪除**（第一刀） | 主线 `crates/ffi/jni` 零改动（事实 4）；两桥短期并存 `long_term_memory.rs` 的两份拷贝，用 `CLASS_PATH`（见 D3）区分归属。第二刀（主线摘除 memory 面）待本 AAR 验证稳定后另行提案——届时的对价是 `react_memory_rail` 的去留与主线 AAR 回归 |
| **D2** | **feature 五刀，不钉 `full`** | `openjiuwen-core = { path, default-features = false, features = ["memory-longterm","store-sqlite","store-net","models-openai","models-custom"] }`。**实施期修正（T04 桌面冒烟）**：原三刀组合编译可过，但 JVM 端到端冒烟（create → `MODEL_PROVIDER_INVALID: unavailable model provider: OpenAI`）暴露 `Model::new` 构造期就要过 `get_factory(client_provider)`——模型客户端**运行期注册表**按 `models-*` 刀出图（`model_clients/mod.rs:22-35`，无一默认开），无 models 刀则任何 `client_provider` 都不可用。补 `models-openai`（"OpenAI"，OpenAI 兼容端点）+ `models-custom`（"Custom"）两刀；宿主需要 DashScope 时加 `models-dashscope` 即可（组内传递会带 openai）。修正后五刀冒烟全绿。`rusqlite`（bundled）经 `store-sqlite` 传递进图，NDK 下从源码编 sqlite——主线 Android 构建同款，无新增风险 |
| **D3** | **Java 包名换 `com.openjiuwen.memory`** | 与主线 AAR（`com.openjiuwen.jni`）可同 App 共存不撞类名；Rust 侧 `CLASS_PATH = "com/openjiuwen/memory/JniLongTermMemory"` 同步。库名 `jiuwen_memory_jni`（`System.loadLibrary("jiuwen_memory_jni")`）——Rust cdylib 符号默认隐藏，双 `.so` 并存无符号冲突，代价是 core 子集各链一份（App 体积双份，本 AAR 的定位是「轻端只接 memory」） |
| **D4** | **`lib.rs` 精简面** | 只留 `TOKIO_RUNTIME`（`lazy_static`，native 方法 `block_on` 用）+ `JNI_OnLoad`（注册 memory 三方法）。**不带**：`JVM_RAW`（无 Java 上行回调）、JUL 日志桥（`jni_jul_log`）、`cache_class_loader`（事实 7）。`register` 失败仅 `log::warn`（保留主线「类缺失不阻断」的宽容语义——本 AAR 场景类恒在，此为防御纵深） |
| **D5** | **`helpers.rs` 最小集** | 只搬 `new_jstring` / `jni_error_json`（`agent_memory::response` 的两个依赖），其余主线 helpers 不带。`agent_memory.rs` / `long_term_memory.rs` 文件体**原样复制**（含 3 个单测），仅改 `CLASS_PATH` 一处 |
| **D6** | **pom 极简** | artifactId `memory-core-rust`、`<sourceDirectory>java</sourceDirectory>`、android profile（`--release 17` + `-parameters` + build 目录 `target/android`，与主线 pom 的 android profile 三差异同款理由：R8 4.0.63 兼容性）。**无任何 `<dependencies>`**（事实 3）；主线 pom 的 native 拷贝插件（`maven-resources-plugin`）不要——AAR 的 `.so` 由 assemble 脚本从 cargo 产物拼入，classes.jar 只装 `com/` |
| **D7** | **脚本复刻参数化** | `build-android.sh`：`cargo build -p openjiuwen-memory-jni`，Windows host 的 generated config 逻辑（`.cmd` twin / `--target=aarch64-linux-android26` / 16KB 对齐）**逐字保留**；`assemble-aar.sh`：`.so` 名 `libjiuwen_memory_jni.so`、AAR 名 `memory-core-rust-<version>.aar`、AndroidManifest `package="com.openjiuwen.android.memory"`；`assert-elf.sh` 原样复制（ELF 机器 / 16KB 段对齐 / `JNI_OnLoad` 导出三断言不变） |
| **D8** | **公共 API 面升级（阶段 5 追加，upstream `7f189379` 移植）** | ①Rust：主线新版 `long_term_memory.rs`（823 行）/ `agent_memory.rs` 覆盖复制，`CLASS_PATH` 改 `com/openjiuwen/memory/...`；native 面 = 4 方法（create/search/**operate**/destroy），17 个记忆操作全经 `operate` 统一入口（snake_case JSON），引擎能力由 upstream 的 core 扩展（builder/SPI/in-memory 预设）承载。②**档位门控适配**：主线的 `#[cfg(any(l1/l2/full))]`（HTTP embedding）与 `cockipt_device` 档位在本 crate 不存在——本桥恒带 `store-net`，HTTP embedding 恒可用（去门控）；`host_embedding`（`JniEmbeddingProvider` JVM 上行回调）依赖主线回调基建，本桥不支持：JSON 字段保留（兼容主线配置格式）但 `validate`/`resolve_embedding` 显式拒绝并指向主线 AAR。③Java 门面**瘦身版**：`LongTermMemory` + `JniLongTermMemory`（4 native）迁入 `com.openjiuwen.memory`；不携带主线 `ModelClientConfig`/`ModelRequestConfig`/`BridgeMappers`（并存时与主线 AAR 撞类、单装时不存在），`Builder.model(..)` 取 JSON 字符串形态（与 `fromJson` 同构）；gson 由消费方自补（主线 AAR「本地 AAR 无 POM」同口径）；`ANDROID_PROFILE_*` 裁剪标记与 `hostEmbedding()` 整体移除。④**复制关系的对价**（D1 同款）：主线与本桥两份绑定文件并存，主线演进需同步本桥——单一来源化留待后续提案 |

## 3. 模块映射

```
crates/ffi/jni-memory/
  Cargo.toml                            ← 新写（D2/D3/D5 feature 与 lib 名）
  src/
    lib.rs                              ← 精简版（D4，~40 行）
    long_term_memory.rs                 ← 复制自 crates/ffi/jni/src/（改 CLASS_PATH）
    agent_memory.rs                     ← 复制自 crates/ffi/jni/src/（零改动）
    helpers.rs                          ← 只留 new_jstring / jni_error_json（D5）
  java/com/openjiuwen/memory/
    JniLongTermMemory.java              ← 复制改头（包名 + loadLibrary 名，D3）
  pom.xml                               ← 新写（D6）
  build-android.sh                      ← 复刻（D7）
  scripts/android/
    assemble-aar.sh                     ← 复刻（D7）
    assert-elf.sh                       ← 原样复制（D7）
  Android-接入说明.md                    ← 新写（memory AAR 的最小接入指南）
```

消费的 core 符号面（全部在三刀闭包内，事实 1）：

```
openjiuwen_core::common::exception::{build_error, BaseError, StatusCode}
openjiuwen_core::memory::long_term::{LongTermMemory, VariableNames}
openjiuwen_core::memory::long_term_memory_contract::MemorySearchRequest
openjiuwen_core::models::{Model, ModelClientConfig, ModelRequestConfig}     ← models-openai/models-custom 提供 factory
openjiuwen_core::store::{EmbeddingConfig, OpenAiCompatibleEmbedding}        ← store-net
```

## 4. AAR 产物形态（D7）

```
memory-core-rust-<version>.aar
  AndroidManifest.xml     package="com.openjiuwen.android.memory", minSdk 26
  classes.jar             仅 com/openjiuwen/memory/JniLongTermMemory.class
  jni/arm64-v8a/libjiuwen_memory_jni.so
  proguard.txt            （随 assemble 脚本惯例，consumer keep 规则）
  R.txt                   （空，AGP 期望存在）

memory-core-rust-android-<version>-jniLibs.zip
  arm64-v8a/libjiuwen_memory_jni.so   ← 自管 native 的项目用
```

## 5. 测试策略

- **绑定层单测**：`long_term_memory.rs` 自带 3 个（句柄生命周期 × 1、句柄
  不回显 × 1、凭据不泄漏 × 1）随复制保留——`cargo test -p
  openjiuwen-memory-jni` 即回归。
- **ELF 门禁**：`assert-elf.sh`（与 CI `scripts/ci/android-arm64.sh` 同款）
  在组装前必跑。
- **AAR 内容核对**：`unzip -l` 核对 §4 清单（manifest / classes.jar / jni /
  R.txt 四项齐全，classes.jar 只含一个类）。
- **Java 侧冒烟**：`mvn -Pandroid package` 编译通过即 T02 完成标准（真机 /
  模拟器联调不在本变更范围，接入说明里给调用样例）。
- **体积对账**：T04 记录三刀 `.so` 与主线 `.so`（full）的字节数对比，写进
  变更总结——这是本变更存在理由的量化证据。

## 6. 不做清单

- core 引擎搬家（proposal「不做」#1）
- 主线 `crates/ffi/jni` 任何改动（proposal「不做」#2）
- 桌面 `.so` / jar（proposal「不做」#3）
- core feature 增删 / feature-matrix 调整（proposal「不做」#4）
- `NativeLibLoader` 的 jar 内嵌提取逻辑（Android AAR 场景用不到；桌面 jar
  若日后补，届时再带）
- 真机 e2e 联调（宿主侧验证，另行安排）
