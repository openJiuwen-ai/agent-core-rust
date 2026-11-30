//! `controller` 模块测试（迁移自
//! `openjiuwen_src/src/test/java/com/openjiuwen/core/controller`）。
//!
//! controller 子模块已收 `pub(crate)`（2026-09，见 docs/jiuwen-core-agents门面-方案与计划.md
//! §15），外部统一经 `openjiuwen_core::controller::` 摊平门面访问；依赖 crate 内部
//! 类型的用例随之挪入对应源文件 `#[cfg(test)] mod migrate_tests`：
//! - `task_executor_registry.rs` → crate 内 `task_executor::migrate_tests`
//!   （`TaskExecutorRegistry` 为 test-only 接口，随之收私有）
//!
//! 本目录仅保留纯门面项用例：[`task_manager`]（`AsyncTaskManager` /
//! `ControllerConfig` / `Task` / `TaskFilter` / `TaskStatus` 均为门面项）。

pub mod task_manager;

// ---------------------------------------------------------------------------
// 迁移说明
// ---------------------------------------------------------------------------
//
// ## 已迁移（Java 类 → 去向）
// - `TaskManagerTest.java`             → 本目录 `task_manager.rs`
//   （Rust 侧对应 `openjiuwen_core::controller::AsyncTaskManager` 摊平门面，
//   含顺序 + 并发两类用例）
// - `TaskExecutorRegistryTest.java`    → crate 内 `task_executor::migrate_tests`
//   （Rust 侧对应 `TaskExecutorRegistry`，test-only 接口收私有后测试随之挪入）
//
// ## 跳过及原因
// - `EventHandlerWithIntentRecognitionTest.java`：该测试重度依赖 Mockito 对
//   `TaskManager` / `TaskScheduler` / `ContextEngine` / `AgentSessionApi` /
//   `IntentRecognizer` 打桩，并通过反射注入 mock recognizer。Rust 侧
//   `EventHandlerWithIntentRecognition` 的构造方式完全不同（一次性传入
//   `Arc<AsyncTaskManager>` / `Arc<TaskScheduler>` / `Arc<Mutex<ContextEngine>>` /
//   `Arc<dyn ModelProvider>`，并在构造时急建真实的 `IntentRecognizer`），
//   无法在 Rust 侧做等价的 mock 直译，属于"集成级、不强制直译"，按任务要求跳过。
//   该类型自身的 `#[cfg(test)]` 测试已覆盖其不依赖外部依赖的辅助逻辑
//   （`stream_schema_from_kv` / `error_value` / 意图分派）。
//
// ## 行为差异（Rust 侧按自身语义断言）
// - Java `getTask(null)` / `TaskFilter` 为 null 时返回"全部任务"；Rust 无 null
//   过滤器概念，改用 `get_all_tasks()`。
// - Java `popTask(null)` / `removeTask(null)` 抛异常；Rust 的空 `TaskFilter`
//   不会出错（`candidate_ids` 为空 → 返回空结果），迁移测试按 Rust 语义断言
//   空过滤器返回空集合。
// - Java 用 `assertInstanceOf` 区分两类测试 executor；Rust 的
//   `TaskExecutorRegistry::get_task_executor` 返回 `Box<dyn TaskExecutor>`，
//   无法在不改生产代码的前提下做 `Any` 下转型，故通过两个 executor 的
//   `can_pause` 返回不同 reason 来验证注册/覆盖/多注册语义。
// - Java 用 `assertNotSame` 验证每次 get 都是新实例；Rust 通过比较
//   `Box<dyn TaskExecutor>` 数据指针地址是否不同来验证。