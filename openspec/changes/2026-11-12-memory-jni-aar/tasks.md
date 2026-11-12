# Tasks: memory-jni-aar

## 总览

新建 `crates/ffi/jni-memory`（`openjiuwen-memory-jni`，cdylib）+ Java 类
`com.openjiuwen.memory.JniLongTermMemory` + Maven/pom + Android 脚本复刻，
产出 `memory-core-rust-<version>.aar`。
**4 个任务**，按依赖顺序排列；主线 `crates/ffi/jni` 与 `crates/core` 全程
零改动。

| 阶段 | 任务 | 内容 | milestone |
|---|---|---|---|
| 1 Rust crate | T01 | 根 members + Cargo.toml + src 三文件 + helpers | `cargo check` / `test` 绿（含搬运的 3 个单测） |
| 2 Java 侧 | T02 | JniLongTermMemory.java + pom.xml | `mvn -Pandroid package` 绿 |
| 3 AAR 产物 | T03 | build-android.sh / assemble-aar.sh / assert-elf.sh 复刻 | `sh assemble-aar.sh` 产 AAR |
| 4 验证收尾 | T04 | AAR 内容核对 + 体积对账 + 清单/文档同步 | AAR 清单齐 + 记录落变更 |

## 阶段 1：Rust crate

- [x] **T01** 建 `crates/ffi/jni-memory/`：
  - 根 `Cargo.toml` `members` 增 `"crates/ffi/jni-memory"`
  - crate `Cargo.toml`：`openjiuwen-memory-jni`；
    `openjiuwen-core = { path = "../../core", default-features = false, features = ["memory-longterm","store-sqlite","store-net","models-openai","models-custom"] }`（models 两刀系 T04 冒烟暴露 provider 注册表为空后补的，design D2 实施期修正）；
    `[lib] name = "jiuwen_memory_jni", crate-type = ["cdylib"]`；
    feature 按主线 jni crate 同款钉法（`default = ["max_level_debug"]` +
    `max_level_*` 传递刀）
  - `src/long_term_memory.rs` / `src/agent_memory.rs` 从 `crates/ffi/jni/src/`
    复制；**仅改一处**：`CLASS_PATH` → `"com/openjiuwen/memory/JniLongTermMemory"`
  - `src/helpers.rs` 只留 `new_jstring` / `jni_error_json`
  - `src/lib.rs` 精简版：`TOKIO_RUNTIME`（lazy_static）+ `JNI_OnLoad`（只调
    `long_term_memory::register_long_term_memory_methods`）；不带 `JVM_RAW` /
    JUL 桥 / `cache_class_loader`（design D4）

## 阶段 2：Java 侧

- [x] **T02** `java/com/openjiuwen/memory/JniLongTermMemory.java`（17 行，
  `static { System.loadLibrary("jiuwen_memory_jni"); }`，三个 native 方法签名
  与 Rust 侧注册表逐字一致）+ `pom.xml`（artifactId `memory-core-rust`、
  `<sourceDirectory>java</sourceDirectory>`、android profile：release 17 +
  `-parameters` + build 目录 `target/android`、**无 `<dependencies>`**、
  无 native 拷贝插件——design D6）

## 阶段 3：AAR 产物

- [x] **T03** 从 `crates/ffi/jni` 复刻三脚本（design D7）：
  - `build-android.sh`：`cargo build -p openjiuwen-memory-jni`，Windows host
    的 generated cargo config（`.cmd` twin / `--target=aarch64-linux-android26` /
    16KB 对齐 rustflags）逐字保留
  - `scripts/android/assert-elf.sh`：原样复制
  - `scripts/android/assemble-aar.sh`：`.so` 名 `libjiuwen_memory_jni.so`、
    AAR 名 `memory-core-rust-<version>.aar`、Manifest
    `package="com.openjiuwen.android.memory"`、jniLibs.zip 同款
  - Git Bash 跑通：`sh crates/ffi/jni-memory/scripts/android/assemble-aar.sh`
    （依赖 NDK r28c + `ANDROID_NDK_HOME` + rustup target
    `aarch64-linux-android`，本机已就绪）

## 阶段 5：公共 API 面升级（upstream `7f189379` 移植，2026-11-12 追加）

> 背景变更：本仓 origin（`lili0088/jiuwen-core`）已将 `jiuwen_device/jiuwen-core`
> 设为 upstream 并 merge `upstream/main`（93 提交，含 `7f189379` 公共 API——
> 17 个记忆操作 + `native_operate` 统一入口 + core 引擎 builder/SPI + in-memory
> 预设 + `long_term_public_api.rs` 341 行引擎测试）。用户需求升级：memory AAR
> 须具备写入（`addMessages`）、召回（碎片/摘要/变量/消息检索）与管理
> （增删改/作用域）全套能力——即 demo `MemoryApiVerificationSuite` 所验证的
> 「长期记忆公共 API」面。

- [x] **T05** Rust 侧移植：`crates/ffi/jni/src/{long_term_memory,agent_memory}.rs`
  新版（823/265 行）覆盖复制进 `crates/ffi/jni-memory/src/`，`CLASS_PATH` 改
  `com/openjiuwen/memory/JniLongTermMemory`；新版 native 面 = 4 方法
  （create/search/**operate**/destroy），17 操作全部经 `operate` 统一入口
  （snake_case JSON 请求）；`lib.rs` 无需改（注册函数同名）。完成标准：
  `cargo check + test -p openjiuwen-memory-jni` 绿（新版自带单测随文件迁入）。
- [x] **T06** Java 侧移植（**门面瘦身版**，design D8）：`JniLongTermMemory.java`
  新版（22 行 / 4 native 方法）与 `LongTermMemory.java` 门面迁入
  `com.openjiuwen.memory` 包。门面**不依赖**主线 AAR 的
  `ModelClientConfig`/`ModelRequestConfig`/`BridgeMappers`（并存时同名类会与
  主线 AAR 冲突，单装时根本不存在）：`Builder.model(..)` 改 JSON 字符串形态
  （`fromJson` 同构），其余 17 个操作方法 / `inMemory()` 预设 / `close` /
  `isClosed` / `nativeHandle` 原样保留；gson 依赖由消费方自补（同主线 AAR
  「本地 AAR 无 POM」口径）。完成标准：`mvn -Pandroid package` 绿。
- [x] **T07** 全链验收——**实施期口径**：①桌面 JVM 公共 API 冒烟 9/9 全绿
    （`fromJson` 创建 → `addMessages`(gen_mem=false 纯存) → `recentMessages` 读回
    2 条 → `searchMemory` 聚合 → `listMemories` 空态 → `deleteMessages`/
    `deleteUserMemory` 删后空 → Builder `inMemory()` 进程内后端往返 →
    `setScopeConfig/getScopeConfig` 往返且不回显密钥 → `close` 后调用拒绝；全程
    无网络）。②NDK 重编 AAR：`.so` 7,782,856 B（17 操作分发 + 新 core 面较
    3 方法版 +813 KB）≈ 主线全量 jniLibs 14,513,778 B 的 54%；AAR 7,795,401 B。
    ③demo `MemoryOnlyVerificationActivity` 升级为门面 API 版（9 步判定，gson
    运行时由 demo 既有的手工补依赖提供），新 AAR 已拷入 `app/libs/`。④主线
    `crates/ffi/jni` 的 Rust 面与本 crate 仍是**复制关系**（两份 `long_term_memory.rs`
    并存，各自 `CLASS_PATH` 区分归属——主线注册 `com/openjiuwen/jni/...`，本桥
    `com/openjiuwen/memory/...`）；后续主线若演进，需同步本桥（与 D1 同款
    「复制不剪除」对价，已在 design 记录）。

## 阶段 4：验证收尾

- [x] **T04** 验证与同步——**实施期口径**：①`check-coding-format.sh` 清单**不加**新文件：清单只覆盖
    `crates/core` 与 `crates/harness`，FFI 桥（含主线 `crates/ffi/jni`）从不在 CI fmt 强制面内，按既有口径不加；
    新 crate 的 4 个 `.rs` 已单独过 `rustfmt --edition 2021 --config skip_children=true --check`（零 diff）。
    ②`cargo check --workspace` 在本机红在 py 桥（`no Python 3.x interpreter found`）——awareness 变更在案的
    本机环境限制，`--exclude openjiuwen-py` 后全绿（33s）。③门禁六件（arch_*）全绿 23 tests。④体积对账：
    五刀 `.so` 6,969,304 B（修正前三刀 6,855,720 B）vs 主线全量 jniLibs.zip 14,513,778 B（≈48%）；
    AAR 3,337,575 B vs 主线 15,414,954 B（≈22%）。⑤**桌面 JVM 端到端冒烟**（本变更的验收证据）：
    `cargo build -p openjiuwen-memory-jni`（host dll）+ 临时 `Smoke.java` 走
    `create("OpenAI" provider) → search(空 query) → destroy → 再 search` 四步——三刀版在
    create 即 `MODEL_PROVIDER_INVALID: unavailable model provider: OpenAI`（模型客户端 factory
    注册表按 `models-*` 刀出图、无一默认开，触发 feature 面修正为五刀，design D2）；五刀版全绿：
    `{"status":"ok","memory_id":...}` / `{"memories":[],"variables":{},"total":0,...}` /
    `{"status":"ok","removed":true}` / 销毁后 search 报 `CONFIG_ERROR` 且不回显句柄。
    ⑥清单口径修正：`check-coding-format.sh` **不加**新文件——清单只覆盖 `crates/core` 与
    `crates/harness`，FFI 桥（含主线 `crates/ffi/jni`）从不在 CI fmt 强制面内；新 crate 的
    4 个 `.rs` 已单独过 `rustfmt --check`（零 diff）。
  - `unzip -l` 核对 AAR 内容：`AndroidManifest.xml` / `classes.jar`（只含
    `com/openjiuwen/memory/JniLongTermMemory.class`）/ `jni/arm64-v8a/
    libjiuwen_memory_jni.so` / `R.txt`（+ `proguard.txt`）
  - `AGENTS.md` workspace 结构表补 `crates/ffi/jni-memory` 一行
  - `crates/ffi/jni-memory/Android-接入说明.md`：依赖坐标 / minSdk / R8 下限
    / 调用样例（create → search → destroy 全周期 JSON 示例）
  - 汇报最终状态，走 `/opsx:archive` 前置检查

## 每任务完成标准

```bash
# T01
cargo check -p openjiuwen-memory-jni
cargo test  -p openjiuwen-memory-jni        # 3 个搬运单测全绿
cargo check --workspace                     # members 变更不破仓

# T02
cd crates/ffi/jni-memory && mvn -Pandroid -o -DskipTests package
# target/android/classes/com/openjiuwen/memory/JniLongTermMemory.class 存在

# T03
sh crates/ffi/jni-memory/scripts/android/assemble-aar.sh
# target/android-dist/ 下 AAR + jniLibs.zip 生成，assert-elf 三断言过

# T04
unzip -l crates/ffi/jni-memory/target/android-dist/memory-core-rust-*.aar
bash scripts/check-coding.sh                # 清单项过（若本机可跑）
cargo test -p openjiuwen-core               # 门禁六件随跑（core 未动，应全绿）
```
