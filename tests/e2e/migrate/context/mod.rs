//! `context` 模块测试（迁移自
//! `openjiuwen_src/src/test/java/com/openjiuwen/core/context/**`）。
//!
//! `context` 的内部树为 `pub(crate)`（2026-09 起本模块收 crate 私有，见
//! docs/jiuwen-core-agents门面-方案与计划.md §13；2026-10-08 原 `context_engine/`
//! 目录更名为 `context/`，其 `engine.rs` → `context_engine.rs`、`context.rs` →
//! `model_context.rs`），外部统一经
//! `openjiuwen_core::context::` 门面访问；部分纯结构/工具类测试随之挪入
//! crate 内部（`#[cfg(test)] mod migrate_tests`）：
//! - `context_message_buffer` / `context_utils` / `token` / `session_memory` 的用例
//!   → crate 内对应源文件
//! - `ContextCompressionState` 用例 → crate 内 `schema::migrate_tests`
//! - `OffloadMessages` 用例 → crate 内 `processor::base::migrate_tests`
//!
//! 本目录保留依赖门面公开类型（`ModelContext` / `ContextEngineConfig` /
//! `ContextStats` / `ContextWindow` / `ContextEngine`）的集成式用例：
//! - [`model_context`]：`ModelContext`（对应 Java `ModelContextTest`、
//!   `SessionModelContextTest` 可迁移部分）
//! - [`context_engine`]：`ContextEngine`（对应 Java `ContextEngineTest` 可迁移部分）
//! - [`schema`]：`ContextStats` / `ContextWindow`（对应 `ContextStatsTest`、
//!   `ContextWindowTest`）
//!
//! ## 已迁移的 Java 测试类
//! | Java 测试类 | 迁移位置 | 说明 |
//! | --- | --- | --- |
//! | `ContextMessageBufferTest` | crate 内 `context_message_buffer::migrate_tests` | 全部用例 |
//! | `ContextUtilsTest` | crate 内 `context_utils::migrate_tests` | 纯函数用例；`formatReloadedMessages` 无 Rust 对应，跳过 |
//! | `ModelContextTest` | `model_context` | 迁移 add/get/pop/set/clear messages、get_context_window、statistic、max_context_message_num、enable_reload；history/reloaderTool/saveState/KV cache 部分跳过 |
//! | `SessionModelContextTest` | `model_context` | 迁移基础上下文操作与 get_context_window；`compressContext` 事件上报、`reloaderTool` 跳过 |
//! | `SessionMemoryManagerTest` | crate 内 `session_memory::migrate_tests` | 迁移 runtime 往返、anchor 失效、分组、截断、shouldUpdate；`findMessageIndexByContextMessageId`/`maybeScheduleUpdate` 无 Rust 对应，跳过 |
//! | `ContextCompressionStateTest` | crate 内 `schema::migrate_tests` | 默认值 + JSON 属性名对齐 |
//! | `ContextStatsTest` | `schema` | 默认值 + 字段 |
//! | `ContextWindowTest` | `schema` | 默认值 + get_messages/get_tool_list |
//! | `OffloadMessagesTest` | crate 内 `processor::base::migrate_tests` | 经 `create_offload_message`/`is_offload_message` 对照 |
//! | `SimpleTokenCounterTest` | crate 内 `token::migrate_tests` | 全部用例（去掉 Java `null` 概念） |
//! | `ContextEngineTest` | `context_engine` | 迁移 create/get/clear context、处理器注册；null-session、history 注入、saveContexts、context_id 点替换跳过 |
//!
//! ## 跳过的 Java 测试类及原因
//! - `KVCacheManagerTest`：Rust 无 `KVCacheManager`（`engine`/`ModelContext` 中
//!   KV cache release 是 stub），跳过。
//! - `OffloadMessageBufferTest`：Rust 无独立 `OffloadMessageBuffer` 类（offload
//!   缓冲内置于 `ModelContext.offload_buffer`），其语义由 `ModelContext` 的 offload
//!   相关测试覆盖，本类不单独迁移。
//! - `processor/compressor/*`（`CurrentRoundCompressorTest`、`DialogueCompressorTest`、
//!   `FullCompactProcessorTest`、`MicroCompactProcessorTest`、`RoundLevelCompressorTest`）：
//!   集成/系统级测试，依赖真实 `Model`/`ModelClient` LLM 回调（注册 `TestModelClient`、
//!   `ModelClientConfig`），且被测类位于 `processor/` 子模块（不在本目录迁移范围），
//!   按宏观语义对照后跳过并记录（FullCompact 的管线级行为由
//!   openjiuwen-harness 契约测试与 crate 内 `context_pipeline` 用例覆盖）。
//! - `processor/offloader/*`（`MessageOffloaderTest`、`MessageSummaryOffloaderTest`、
//!   `ToolResultBudgetProcessorTest`）：同上，集成级（依赖 LLM/配置校验/复杂端到端），
//!   且位于 `processor/` 子模块，跳过并记录。
//! - Java 集成/门面测试中依赖真实 `Session`/checkpointer 的用例（`ContextEngineTest.saveContexts`、
//!   `SessionModelContextTest.compressContext` 事件上报等）不做代码直译，跳过。

pub mod context_engine;
pub mod model_context;
pub mod schema;
