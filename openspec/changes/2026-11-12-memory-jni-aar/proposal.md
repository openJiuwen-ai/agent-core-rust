# Proposal: memory-jni-aar

## Why

Android 端存在**只需要长期记忆（LTM）能力**的接入场景：宿主 App 自带 agent
编排，只想用 Rust 侧的 `LongTermMemory`（创建 / 检索 / 销毁）做记忆持久化，
不需要 workflow / a2a / mcp / multi-agent 等其余能力。

当前唯一的 Android 产物是全量 AAR（`crates/ffi/jni` 产的
`agent-core-rust-0.1.12.aar`）：

- 其 Rust 侧 `openjiuwen-jni` crate 按 P1.0 策略**钉 `full` feature**（core 的
  全量闭包），`.so` 体积为十几 MB 级；
- Java 侧 `classes.jar` 携带 500+ 个类（agent / workflow / a2a / mcp 全家桶）；
- LTM 的 JNI 面只有 3 个方法（create / search / destroy）、Java 类 17 行。

「只需要 memory 的端」被迫吞下全量体积与全量 API 面。core 的 feature 切刀
（P6 已落）本就为这类裁剪准备了 `memory-longterm` 等刀，但 `openjiuwen-jni`
作为主线桥**有意钉 full**，不可能在同一 crate 内既全量又裁剪——需要一座
**memory 专属 FFI 桥**。

本仓 FFI 桥全部是「薄绑定层 crate，path 依赖 core，core 不动」的模式
（`crates/ffi/{jni,capi,napi,py}` 四座 + `plugins/`），本变更是同一模式的
第五次应用，不引入新形态。

## What Changes

新建 `crates/ffi/jni-memory/`（crate `openjiuwen-memory-jni`，cdylib
`libjiuwen_memory_jni.so`），把 `crates/ffi/jni` 里 LTM 的**JNI 绑定层**
复制过来，配一套独立的 Java 类与 Maven 工程，复刻 Android 构建脚本，产出
独立的 `memory-core-rust-<version>.aar`。

### 范围

**做**：

- 新 crate `crates/ffi/jni-memory`：
  - `src/long_term_memory.rs` + `src/agent_memory.rs`（从 `crates/ffi/jni/src/`
    复制，`CLASS_PATH` 改 `com/openjiuwen/memory/JniLongTermMemory`）
  - `src/helpers.rs`（只留 `new_jstring` / `jni_error_json`）
  - `src/lib.rs`（精简版：`TOKIO_RUNTIME` + `JNI_OnLoad` 只注册 memory 方法）
  - 依赖 `openjiuwen-core`，feature 面限定五刀：
    `memory-longterm, store-sqlite, store-net, models-openai, models-custom`
    （**不钉 `full`**——体积收益的全部来源；models 两刀系实施期修正，
    见 design D2）
- Java 侧（新包 `com.openjiuwen.memory`）：
  - `JniLongTermMemory.java`（17 行，`System.loadLibrary("jiuwen_memory_jni")`，
    零第三方依赖）
  - `pom.xml`（artifactId `memory-core-rust`，android profile `--release 17` +
    `-parameters`，无任何 `<dependencies>`）
- 构建脚本（从 `crates/ffi/jni` 复刻，改 crate / 库名 / 产物名四处）：
  - `build-android.sh`（NDK r28c 交叉编 `.so`，Windows host 的 `.cmd` twin
    逻辑原样保留）
  - `scripts/android/assemble-aar.sh`（.so + classes → AAR + jniLibs.zip）
  - `scripts/android/assert-elf.sh`（原样复制：ARM aarch64 / 16KB 对齐 /
    `JNI_OnLoad` 导出）
- 验证：绑定层 3 个单测随文件搬运保留；三刀组合编译已预先验证
  （2026-11-12 本机 `cargo check -p openjiuwen-core --lib --no-default-features
  --features memory-longterm,store-sqlite,store-net` 通过）。

**不做**（已与用户确认锁定）：

1. **不搬 core 引擎**——`crates/core/src/memory/long_term/`（3066 行）留在
   core 第 2 层原位。真拆需连 `store` / `models` / `common` 面一起抽 crate
   （数周级重构 + 触发 §7.3 规则先行），本变更不碰。
2. **不剪主线**——`crates/ffi/jni` 的 `long_term_memory.rs` / `agent_memory.rs`
   原样保留：`react_memory_rail.rs`（`JniReActAgentMemoryRail` 的 Rust 半边）
   依赖 `crate::long_term_memory::MemoryHandle`，剪除会破主线 AAR 的
   agent+memory 集成面。「主线摘除」是独立的第二刀，待 memory AAR 验证
   稳定后另行提案。
3. **不做桌面 jar**——本变更只产 Android AAR（+ jniLibs.zip）；桌面 `.so` /
   jar 走主线 `crates/ffi/jni` 不变。
4. **不给 core 加 feature**——三刀全是既有刀，`full` 闭包断言
   （`feature-matrix.sh` ①）不受影响，无需动 feature 矩阵。

### 已锁定的决策

| # | 决策 | 结论 |
|---|---|---|
| 1 | 迁移 vs 复制 | **复制**（主线零改动，PoC 可独立验证；摘除留第二刀） |
| 2 | Java 包名 | `com.openjiuwen.memory`（与主线 AAR 的 `com.openjiuwen.jni` 隔离，两者可装进同一 App 而不撞类名） |
| 3 | feature 面 | 五刀 `memory-longterm, store-sqlite, store-net, models-openai, models-custom`（引擎 + sqlite 仓 + HTTP embedding + LLM 客户端两 factory；三刀版被 JVM 冒烟证伪——`Model::new` 构造期过 `get_factory`，无 models 刀则任何 provider 都 `MODEL_PROVIDER_INVALID`） |
| 4 | 产物命名 | crate `openjiuwen-memory-jni`；lib `jiuwen_memory_jni`；AAR `memory-core-rust-<version>.aar` |
| 5 | 日志钉法 | 与主线 jni crate 同款：`default = ["max_level_debug"]` + `default-features = false`（防 feature 合并冲掉级别上限） |

## Impact

| 项 | 影响 |
|---|---|
| 根 `Cargo.toml` | `members` 增一行 `crates/ffi/jni-memory` |
| `crates/ffi/jni`（主线） | **零改动** |
| `crates/core` | **零改动** |
| 分层规则 `.claude/rules/...structure-rules.md` | **零改动**——新 crate 是 core 外的 FFI 桥（第 5 层消费方），与 `jni` / `capi` / `napi` / `py` 同位；不新增任何 `openjiuwen-core/src` 内模块边，不触分层判据（§7.3 无需先行） |
| `scripts/check-coding-format.sh` | 新 crate 的 `.rs` 文件进显式清单 |
| `AGENTS.md` | Workspace 结构表加一行（`crates/ffi/jni-memory`：memory JNI 桥 / AAR） |
| CI | 无新门禁（无 core 改动、无分层变化）；AAR 组装是本机脚本，同主线一样不进 CI |

## 依赖方向（定义时放对位置）

```
openjiuwen-memory-jni → openjiuwen-core (path dep, 三刀)   ← 下行，同 jni crate
openjiuwen-memory-jni → jni / tokio / serde_json / ...      ← 外部 crate
openjiuwen-memory-jni ↛ openjiuwen-harness                  ← 成环禁止（断言十一同源约束）
crates/core / crates/ffi/jni → openjiuwen-memory-jni        ← 零引用（复制关系，非依赖关系）
```
