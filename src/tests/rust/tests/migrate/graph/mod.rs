//! `graph` 模块测试（迁移自
//! `openjiuwen_src/src/test/java/com/openjiuwen/core/graph`）。
//!
//! Rust 侧 `openjiuwen_core::graph` 的下沉进度（graph/workflow Rust 化，2026-10）：
//! `pregel` 包（`Interrupt` / `GraphInterrupt` / `ChannelManager` /
//! `TriggerChannel` / `BarrierChannel` / `TaskExecutorPool` / `Pregel` /
//! `PregelBuilder` 等，阶段 0+1 C01–C11）、`store`（`GraphStore` /
//! `GraphStoreState` / `InMemoryStore` + 异步 `Store` 面）、`stream_actor`
//! （`ActorManager`）已落地；`CompiledGraph`、`StreamProcessor` 等更高层仍未
//! 下沉。本模块按「有对应实现的部分」迁移；引擎高层（vertex/graph 根/
//! workflow）相关测试待后续阶段落地后再迁移，此处保持跳过。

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
//   pregel 包虽已在阶段 0+1 下沉（含 Rust 侧测试，见
//   `crates/openjiuwen-core/src/graph/pregel/`），但本模块按 Java 用例逐条迁移
//   的工作尚未排期（Java 用例断言风格与 Rust 侧移植的 Python 基准用例不同源）
//   → 暂跳过。
// - `store/GraphStoreTest.java` 的 `GraphStoreState` 结构化用例
//   （`testCreate` / `testCreateNullDefaults` / `testSerializeInterruptedCheckpoint`）
//   与 `testRecursiveIsolation`：迁移时 Rust `GraphStoreState` 还是 opaque
//   `Value` newtype；C13 已结构化（内包 `GraphState`，`PendingNode` / `Message`
//   亦已在 `graph::store::base` 落地），理论上可补迁移，属后续跟进 → 暂跳过。
// - `store/GraphStoreTest.java` 的 `GraphStoreDecoratorTests`：Java `GraphStore`
//   装饰器在 Rust 已折叠进 `GraphStore` trait，无独立装饰器对象 → 跳过。
// - `store/GraphMemoryExampleSupportTest.java`：`GraphMemoryExampleSupport` 工具类
//   Rust 侧不存在 → 跳过。
// - `stream_actor/StreamProcessorTest.java`：`StreamProcessor` / `StreamPayload`
//   Rust 侧仅下沉了 `ActorManager` 生命周期接口，无 Stream 引擎 → 跳过。
// - `CompiledGraphTest.java`：`CompiledGraph` 依赖 `Pregel` 引擎与 `Checkpointer` /
//   `WorkflowSession` / `InMemoryState`，均未随图引擎下沉 → 跳过。