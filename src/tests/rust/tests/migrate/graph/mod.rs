//! `graph` 模块测试（迁移自
//! `openjiuwen_src/src/test/java/com/openjiuwen/core/graph`）。
//!
//! Rust 侧 `openjiuwen_core::graph` 目前只下沉了**接口面**：`pregel`（`Interrupt` /
//! `GraphInterrupt`）、`store`（`GraphStore` / `GraphStoreState` / `InMemoryStore`）、
//! `stream_actor`（`ActorManager`）。真正的图执行引擎（`Pregel`、`CompiledGraph`、
//! `ChannelManager`、`TriggerChannel` / `BarrierChannel`、`TaskExecutorPool`、
//! `StreamProcessor` 等）作为 core-rust-sink 计划的一部分仍是 Java 薄壳，Rust 侧
//! 未实现。因此本模块仅迁移接口面有对应实现的部分，引擎相关测试全部跳过。

pub mod pregel;
pub mod store;

// ---------------------------------------------------------------------------
// 迁移说明
// ---------------------------------------------------------------------------
//
// ## 已迁移（Java 测试类/用例 → 本模块测试文件）
// - `pregel/PregelTest.java` 的 `InterruptAndConstantsTests`
//   （`testGraphInterrupt` / `testInterruptToString` / `testConstants`）   → `pregel.rs`
//   Rust `pregel` 模块有 `Interrupt` / `GraphInterrupt` 与 `PregelConstants` 常量。
// - `store/GraphStoreTest.java` 的 `InMemoryStore` CRUD 与 NS 前缀删除用例
//   （`testSaveGetDelete` / `testGetNotFound` / `testDeleteNonExistent` /
//   `testOverwrite` / `testIsolation` / `testDeleteByNsPrefix` /
//   `testDeleteSpecificNs`）                                              → `store.rs`
//   Rust `store` 模块有 `InMemoryStore`（实现 `GraphStore` trait）。
//
// ## 跳过及原因
// - `pregel/ChannelTest.java`、`pregel/PregelTest.java`（除上述
//   InterruptAndConstants 用例）、`pregel/TaskExecutorPoolTest.java`：
//   `Pregel` 图执行引擎、`PregelBuilder`、`PregelConfig`、`PregelNode`、
//   `StaticRouter` / `ConditionalRouter` / `BarrierRouter`、`ChannelManager` /
//   `TriggerChannel` / `BarrierChannel`、`TaskExecutorPool` / `NodeTask` 等在 Rust
//   侧均未下沉（图引擎仍为 Java 薄壳）→ 整体跳过。
// - `store/GraphStoreTest.java` 的 `GraphStoreState` 结构化用例
//   （`testCreate` / `testCreateNullDefaults` / `testSerializeInterruptedCheckpoint`）
//   与 `testRecursiveIsolation`：Rust `GraphStoreState` 是不透明 `Value` newtype
//   （`ns`/`step`/`channelValues`/`pendingBuffer`/`pendingNode`/`nodeVersion` 字段由
//   Java 图引擎解释，Rust 未下沉），且无 `PendingNode` / `Message` 类型 → 跳过。
// - `store/GraphStoreTest.java` 的 `GraphStoreDecoratorTests`：Java `GraphStore`
//   装饰器在 Rust 已折叠进 `GraphStore` trait，无独立装饰器对象 → 跳过。
// - `store/GraphMemoryExampleSupportTest.java`：`GraphMemoryExampleSupport` 工具类
//   Rust 侧不存在 → 跳过。
// - `stream_actor/StreamProcessorTest.java`：`StreamProcessor` / `StreamPayload`
//   Rust 侧仅下沉了 `ActorManager` 生命周期接口，无 Stream 引擎 → 跳过。
// - `CompiledGraphTest.java`：`CompiledGraph` 依赖 `Pregel` 引擎与 `Checkpointer` /
//   `WorkflowSession` / `InMemoryState`，均未随图引擎下沉 → 跳过。