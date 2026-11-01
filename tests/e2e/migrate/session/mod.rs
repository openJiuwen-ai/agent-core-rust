//! `session` 模块测试（迁移自
//! `openjiuwen_src/src/test/java/com/openjiuwen/core/session`）。
//!
//! session 子模块已收 `pub(crate)`（2026-09，见 docs/jiuwen-core-agents门面-方案与计划.md
//! §14），外部统一经 `openjiuwen_core::session::` 摊平门面访问；依赖 crate 内部
//! 类型的用例随之挪入对应源文件 `#[cfg(test)] mod migrate_tests`：
//! - `state.rs` → crate 内 `state_traits::migrate_tests`
//! - `session.rs` → crate 内 `internal::migrate_tests`
//! - `tracer.rs` → crate 内 `tracer::migrate_tests`
//! - `checkpointer.rs` → crate 内 `checkpointer::migrate_tests`
//! - `utils.rs` → crate 内 `utils::migrate_tests`
//! - `interaction.rs` → crate 内 `interaction::migrate_tests`
//! - `stream.rs` 的 writer/emitter/manager 用例 → crate 内
//!   `stream_emitter::migrate_tests` 与 `stream::migrate_tests`
//!
//! 本目录仅保留纯门面项用例：[`stream`]（`OutputSchema` / `StreamMode` /
//! `TraceSchema` schema 纯函数）。

pub mod stream;

// ---------------------------------------------------------------------------
// 迁移说明
// ---------------------------------------------------------------------------
//
// ## 已迁移（Java 类 → 去向）
// - `state/StateTest.java`                                     → crate 内 `state_traits::migrate_tests`
// - `stream/StreamOutputTest.java`（writer/emitter/manager）    → crate 内 `stream_emitter::migrate_tests`
// - `stream/StreamOutputTest.java`（CustomSchema）              → crate 内 `stream::migrate_tests`
// - `stream/StreamOutputTest.java`（schema 纯函数）             → 本目录 `stream.rs`
// - `interaction/InteractiveInputTest.java`                    → crate 内 `interaction::migrate_tests`
// - `SessionUtilsTest.java`                                    → crate 内 `utils::migrate_tests`
// - `tracer/TracerTest.java`                                   → crate 内 `tracer::migrate_tests`
// - `SessionBasicTest.java`                                    → crate 内 `internal::migrate_tests`
// - `checkpointer/InMemoryCheckpointerTest.java`               → crate 内 `checkpointer::migrate_tests`
// - `checkpointer/CheckpointerFactorySpiTest.java`（in_memory 部分）→ crate 内 `checkpointer::migrate_tests`
//
// ## 跳过及原因
// - `checkpointer/CheckpointerFactorySpiTest.java` 中依赖外部扩展
//   （`RedisCheckpointer` / `PersistenceCheckpointer` / `InMemoryKVStore` /
//   `RunnerConfig`）的用例：Rust 侧仅内建 `in_memory` 提供者，无 redis /
//   persistence 提供者，也无 `RunnerConfig` 全局配置 → 跳过。
// - `interaction/InteractiveInputFullTest.java`：`InteractiveInput` 的
//   `setRawInputs` / 多字段更新等在当前 Rust `InteractiveInput` 上无对应
//   可变入口（`update` 已覆盖其核心契约）→ 主要契约并入 interaction 用例。
// - `InMemoryCheckpointerTest.testPreWorkflowExecuteRestoresRawInteractiveInput`
//   / `testPreWorkflowExecuteRestoresNodeInteractiveInput`：Rust 的
//   `pre_workflow_execute` 在 `inputs.is_some()` 时仅恢复 workflow state 并打出
//   "interactive-input processing deferred" 警告（`NodeSession` 的 interactive
//   input 处理留待后续提交），不把 raw / node inputs 写入 workflow / node state
//   → 跳过这两个用例（见 crate 内 `checkpointer::migrate_tests` 顶部说明）。
// - `InMemoryCheckpointerTest.testWorkflowCheckpointSaveAndClear` /
//   `testReleaseClearsGraphStore` 中"异常时 postWorkflowExecute 抛异常并 rethrow"
//   的断言：Rust 的 `post_workflow_execute` 在 `exception` 时保存 checkpoint 并
//   返回 `Ok`（`BaseError` 不可 `Clone`，异常由调用方 workflow 运行时自行传播），
//   不 rethrow → 迁移为断言 `session_exists_sync == true` 的保存语义。
//
// ## 行为差异（Rust 侧按自身语义断言）
// - `TracerTest` 的 `startTime`：Java 用 `LocalDateTime`，Rust `Span.start_time`
//   为 epoch millis `Option<i64>` → 用数值毫秒断言。
// - `CheckpointerFactory` 的默认 checkpointer 覆盖语义：Rust 用
//   `std::sync::OnceLock` 实现"首次设置生效、后续忽略"（Java 是 volatile 覆盖）。
//   因此"setDefaultCheckpointer 后 get 返回新实例 / setDefault(null) 复位"等用例
//   无法迁移，仅保留注册表、`create`、`CheckpointerConfig`、provider 单例等用例。
// - `InMemoryState.create()`（Java 无参）→ Rust `InMemoryState::create_empty()`；
//   `create(io, global, comp, workflow, trace)` 5 个 `Option<Map>` 参数对应 Java
//   的 5 参重载。
