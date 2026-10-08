# 迁移记录（src/tests/rust/tests/migrate）

本目录是 `openjiuwen_src/src/test/java/com/openjiuwen/core/**` 到 Rust UT 的迁移结果。
使用 Rust `#[test]` / `#[tokio::test]`，通过公开 API `use openjiuwen_core::<module>::...`
调用真实生产代码，**不修改生产代码**。

> 本目录原位于 crates 内（`crates/openjiuwen-core/src/tests`），先后物理迁移为 workspace
> 独立测试工程（包名 `openjiuwen-tests`，根目录 `src/tests/rust`）。当前按 Cargo 集成测试
> 约定位于 `src/tests/rust/tests/migrate`，入口为 `src/tests/rust/tests/migrate.rs`。

## 总览

| Rust 模块 | 对应 Java 命名空间 | 迁移文件 | 通过用例数 |
| --- | --- | --- | --- |
| `common` | `com.openjiuwen.core.common` | `common/{exception,security,utils,reactive,logging}.rs` | 39 |
| `foundation` | `com.openjiuwen.core.foundation` | `foundation/{llm,prompt,tool}.rs` | 121 |
| `session` | `com.openjiuwen.core.session` | `session/{state,stream,interaction,utils,tracer,session,checkpointer}.rs` | 136 |
| `single_agent` | `com.openjiuwen.core.singleagent` | `single_agent/*.rs`（11 文件） | 163 |
| `graph` | `com.openjiuwen.core.graph` | `graph/{pregel,store}.rs` | 10 |
| `operator` | `com.openjiuwen.core.operator` | `operator/{base,llm_call,memory_call,tool_call,legacy_llm_call}.rs` | 27 |
| `controller` | `com.openjiuwen.core.controller` | `controller/{task_manager,task_executor_registry}.rs` | 56 |
| `sys_operation` | `com.openjiuwen.core.sysop` | `sys_operation/{card,config,runtime}.rs` | 27 |
| `context` | `com.openjiuwen.core.context` | `context/{context_engine,model_context,schema,session_memory,token}.rs` | 63 |
| **合计** | | | **642** |

> 各子模块 `mod.rs` 顶部有更细的「Java 类 → Rust 文件」对照、行为差异与跳过清单。
> 本文件是全局汇总。

## 集成测试（已并入各模块，原 it 目录不保留）

`multiagent` / `application` / `systemtest` 三个 Java **集成/系统级**测试包的原生 Rust
迁移用例（25 个）已**按模块并入**本目录对应文件（以「原 src/tests/migrate/it，已按模块
并入本文件」分隔注释标记）：
- `multiagent/MultiAgentFacadeTest` + `systemtest/SessionSystemTest` → `session/session.rs`（+9）
- `systemtest/GraphStoreSystemTest` → `graph/store.rs`（+5）
- `systemtest/SysOpSystemTest` → `sys_operation/card.rs`（+4）
- `systemtest/CommonModuleSystemTest`（常量/错误）→ `common/{constants.rs,exception.rs}`（+4）
- `application/schema/ConstrainConfigValidationTest` → `single_agent/legacy_config.rs`（+3）

迁移规则、用例清单与未迁移原因见下方「未迁移清单」。

## 迁移规则

1. 逐个测试用例迁移，保持子目录结构相似（Java 命名空间目录可简化）。
2. 被测试对象的接口在 Rust 侧不存在（当前开发仅部分迁移）→ **不迁移**，在下方
   「未迁移清单」记录并说明原因。
3. 集成测试不强制代码直译，宏观查找匹配的 Rust 模块后对照；接口调用、验证点按
   Rust 语法/语义适配。

## 未迁移清单及原因（汇总）

### 接口在 Rust 侧不存在 → 整类跳过
- `common/utils/DictUtilsTest`：无 `DictUtils`。
- `common/logging/events/StructuredLogEventTest`：无结构化事件 API。
- `common/clients/*`、`common/task_manager/TaskManagerTest`：无对应子模块。
- `graph` 图引擎族（`PregelTest` 引擎部分、`ChannelTest`、`TaskExecutorPoolTest`、
  `CompiledGraphTest`、`GraphMemoryExampleSupportTest`、`StreamProcessorTest`、
  `GraphStoreDecoratorTests`）：`Pregel`/`CompiledGraph`/`ChannelManager`/`TaskExecutorPool`/
  `StreamProcessor` 等图执行引擎未随 Rust 下沉（仍为 Java 薄壳）。
- `sysop` 一族：`OperationRegistryTest`、`CustomOperationExtensionTest`、
  `CwdContextTest`、`ToolIdProxyTest`、`SysOperationTest`、`SysOperationToolAdapterTest`、
  `ShellTypeCompatibilityTest`、`sandbox/*`（8 类）：对应类型均未迁移。
- `context/KVCacheManagerTest`：Rust 无 `KVCacheManager`（KV cache release 为 stub）。
- `context/OffloadMessageBufferTest`：Rust 无独立 `OffloadMessageBuffer`（内置于
  `ModelContext.offload_buffer`），语义由 `ModelContext` offload 测试覆盖。

### 集成/系统级（依赖真实 LLM / Redis / PG / Pulsar / 解释器 / Mockito 打桩）→ 宏观对照后跳过
- `single_agent`：`ControllerAgentTest`、`ReActAgent*` / `BaseAgent*` 中依赖真实 LLM
  的 `invoke`/`stream` 部分、`ReActAgentInterruptRegressionTest` 的完整 ReAct 循环用例。
- `context/processor/compressor/*`（5 类）与 `processor/offloader/*`（3 类）：依赖真实
  `Model`/`ModelClient` LLM 回调，且位于 `processor/` 子模块。
- `controller/EventHandlerWithIntentRecognitionTest`：依赖 Mockito 对多接口打桩 + 反射
  注入；Rust 构造方式完全不同，无法等价 mock 直译。
- `operator/LegacyLLMCallReactiveTest`：依赖 Reactor `StepVerifier` 取消语义。
- `session/checkpointer` 的 redis / persistence / `RunnerConfig` 外部扩展用例：Rust 仅
  内建 `in_memory` 提供者。
- `sys_operation` 依赖真实解释器/Shell 的时长类用例（超时/大输出/流式）按可用性门控。

### 部分用例跳过（Rust 语义差异）
- `single_agent/skills`：`refresh_incrementally` 的 stale 清理用 canonicalize 键匹配
  Windows 存储目录不命中（生产代码 bug，不改动 → 跳过）。
- `session/checkpointer`：`pre_workflow_execute` 的 interactive-input 恢复、工作流
  checkpoint 异常 rethrow 等按 Rust 实际行为迁移。
- `context`：`reloaderTool`、`saveState/loadState`、KV cache、`formatReloadedMessages`
  等 Rust 无对应实现。

## 行为差异（Rust 侧按自身语义断言）

- 类型系统：Java 子类（`UserMessage`/`AssistantMessage`/`ToolMessage`）→ Rust 统一
  `BaseMessage`；Java `null` → Rust `Option`。
- 错误处理：Java 具体 `StatusCode` → Rust `BaseError`（统一
  `StatusCode::SysOperationError` 等）。
- 并发：`tokio::spawn` + `join_all` 需 `Result::unwrap()`；`Box<dyn trait>` 非 `Debug`，
  用 `err()` / `match` 代替 `unwrap_err()`。
- 单例身份：`Arc<dyn Checkpointer>` 类型名无法反映具体类型，用 `Arc::ptr_eq` 验证
  in-memory 单例。