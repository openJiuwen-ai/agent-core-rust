//! `context_engine` 模块测试（迁移自
//! `openjiuwen_src/src/test/java/com/openjiuwen/core/context/**`）。
//!
//! Rust 生产代码位于 `openjiuwen_core::context_engine`（`context_engine_config` /
//! `context` / `context_message_buffer` / `context_utils` / `engine` /
//! `processor` / `schema` / `session_memory` / `token`）。
//! 本目录按被测的 Rust 模块分子文件：
//! - [`engine`]：`ContextEngine`（对应 Java `ContextEngineTest` 可迁移部分）
//! - [`context`]：`ModelContext` + `ContextMessageBuffer` + `context_utils`
//!   （对应 Java `ContextMessageBufferTest`、`ContextUtilsTest`、`ModelContextTest`、
//!   `SessionModelContextTest` 可迁移部分）
//! - [`session_memory`]：`SessionMemoryManager`（对应 `SessionMemoryManagerTest`）
//! - [`schema`]：`ContextStats` / `ContextWindow` / `ContextCompressionState` 等
//!   （对应 `ContextStatsTest`、`ContextWindowTest`、`ContextCompressionStateTest`、
//!   `OffloadMessagesTest`）
//! - [`token`]：`SimpleTokenCounter`（对应 `SimpleTokenCounterTest`）
//!
//! ## 已迁移的 Java 测试类
//! | Java 测试类 | 迁移位置 | 说明 |
//! | --- | --- | --- |
//! | `ContextMessageBufferTest` | `context` | 全部用例 |
//! | `ContextUtilsTest` | `context` | 纯函数用例；`formatReloadedMessages` 无 Rust 对应，跳过 |
//! | `ModelContextTest` | `context` | 迁移 add/get/pop/set/clear messages、get_context_window、statistic、max_context_message_num、enable_reload；history/reloaderTool/saveState/KV cache 部分跳过 |
//! | `SessionModelContextTest` | `context` | 迁移基础上下文操作与 get_context_window；`compressContext` 事件上报、`reloaderTool` 跳过 |
//! | `SessionMemoryManagerTest` | `session_memory` | 迁移 runtime 往返、anchor 失效、分组、截断、shouldUpdate；`findMessageIndexByContextMessageId`/`maybeScheduleUpdate` 无 Rust 对应，跳过 |
//! | `ContextCompressionStateTest` | `schema` | 默认值 + JSON 属性名对齐 |
//! | `ContextStatsTest` | `schema` | 默认值 + 字段 |
//! | `ContextWindowTest` | `schema` | 默认值 + get_messages/get_tool_list |
//! | `OffloadMessagesTest` | `schema` | 经 `create_offload_message`/`is_offload_message` 对照 |
//! | `SimpleTokenCounterTest` | `token` | 全部用例（去掉 Java `null` 概念） |
//! | `ContextEngineTest` | `engine` | 迁移 create/get/clear context、处理器注册；null-session、history 注入、saveContexts、context_id 点替换跳过 |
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
//!   按宏观语义对照后跳过并记录。
//! - `processor/offloader/*`（`MessageOffloaderTest`、`MessageSummaryOffloaderTest`、
//!   `ToolResultBudgetProcessorTest`）：同上，集成级（依赖 LLM/配置校验/复杂端到端），
//!   且位于 `processor/` 子模块，跳过并记录。
//! - Java 集成/门面测试中依赖真实 `Session`/checkpointer 的用例（`ContextEngineTest.saveContexts`、
//!   `SessionModelContextTest.compressContext` 事件上报等）不做代码直译，跳过。

pub mod context;
pub mod engine;
pub mod schema;
pub mod session_memory;
pub mod token;