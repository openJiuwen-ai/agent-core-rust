//! `operator` 模块测试（迁移自
//! `openjiuwen_src/src/test/java/com/openjiuwen/core/operator`）。
//!
//! 子模块按被测的 Rust 模块组织，与 Java 命名空间对应：
//! - [`base`]：对应 `OperatorBaseTest` + `OperatorTestSupport`（辅助类）
//!   （Rust 侧 `crate::operator::{TunableSpec, Operator}`）。
//! - [`llm_call`]：对应 `llm_call/LLMCallOperatorTest`
//!   （Rust 侧 `crate::operator::llm_call::LLMCallOperator`）。
//! - [`memory_call`]：对应 `memory_call/MemoryCallOperatorTest`
//!   （Rust 侧 `crate::operator::memory_call::MemoryCallOperator`）。
//! - [`tool_call`]：对应 `tool_call/ToolCallOperatorTest`
//!   （Rust 侧 `crate::operator::tool_call::ToolCallOperator`）。
//! - [`legacy_llm_call`]：对应 `legacy/llm_call/LegacyLLMCallTest`
//!   （Rust 侧 `crate::operator::legacy::llm_call::LLMCall`）。
//!
//! ## 迁移概览
//!
//! | Java 测试类 | 被测对象（Rust 侧） | 迁移状态 |
//! | --- | --- | --- |
//! | `OperatorTestSupport` | `SessionApi` 桩 + fake Model client | 已迁移（辅助类）|
//! | `OperatorBaseTest` | `TunableSpec` / `Operator` | 已迁移（`base.rs`）|
//! | `LLMCallOperatorTest` | `LLMCallOperator` | 已迁移（`llm_call.rs`）|
//! | `MemoryCallOperatorTest` | `MemoryCallOperator` | 已迁移（`memory_call.rs`）|
//! | `ToolCallOperatorTest` | `ToolCallOperator` | 已迁移（`tool_call.rs`）|
//! | `LegacyLLMCallTest` | `legacy::llm_call::LLMCall` | 部分迁移（见 `legacy_llm_call.rs`）|
//! | `LegacyLLMCallReactiveTest` | `LLMCall::invoke_async/stream_async` | 跳过（见下）|
//!
//! ## 跳过项及原因
//!
//! - `LegacyLLMCallReactiveTest`：依赖 Reactor `StepVerifier` 与 Flux 取消语义（cancel
//!   后立即停止迭代），Rust 无对应 run-time 取消保证；Rust 的 `invoke_async`/`stream_async`
//!   是薄委托（直接 await 同步 `invoke`/`stream`），行为已由同步测试覆盖，宏观对照后跳过。
//! - `LegacyLLMCallTest.streamAggregatesChunksForOptimizerCallback`：Rust 流结束回调经
//!   `tokio::spawn` 异步 fire-and-forget 运行，无法确定性断言回调累积的 "Hello"。
//!
//! ## 通用差异说明
//! - Java `Operator` 是抽象类、`stream` 抛 `UnsupportedOperationException`；Rust `Operator`
//!   是 trait、默认 `stream` 返回 `Err(BaseError)`。
//! - 占位符 `{{query}}`（双花括号）在 Rust 中为 `{query}`（单花括号），运行时都替换 `query`。
//! - 同步 `invoke` 在 Rust 中会设置并清理 session 上的操作符上下文；`stream` 用
//!   `OperatorStream::without_close`，流结束的上下文清理被推迟到 runner seam，故流测试
//!   断言 history 仅含 `[Some(id)]`（与 Java 的 `[id, null]` 不同，按 Rust 实际行为断言）。
//!
//! ## 内迁备注（2026-10-11，C05 门面收窄）
//!
//! 本目录原为 `src/tests/rust/tests/migrate/operator/`，因 `operator` 整模块转
//! `pub(crate)` 而内迁至 `crate::operator::migrate_tests`（`#[cfg(test)] mod`）。
//! 导入路径 `openjiuwen_core::…` 改为 `crate::…`，用例逐字未动。
//! `allow(dead_code)`：`base.rs` 的两个辅助构造子（`with_tool_and_registry` /
//! `failing`）在原外部测试 crate 里因模块为 crate 根而免于 dead-code 判定，
//! 内迁后模块私有即被标记；为保持逐字搬运不加删改，在此整模块放行该 lint。

#![allow(dead_code)]

pub mod base;
pub mod legacy_llm_call;
pub mod llm_call;
pub mod memory_call;
pub mod tool_call;