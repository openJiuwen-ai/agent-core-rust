//! 迁移子模块声明（模块目录 `tests/migrate/` 的 mod.rs）。

pub mod common;
pub mod context;
pub mod controller;
pub mod foundation;
// —— 2026-10-11（C08 门面收窄）：`graph` 子模块全部转 `pub(crate)`（`pregel` 的
//    `Interrupt` / `GraphInterrupt` 与常量不再对外可达）⇒ 同 C05 处置，内迁至
//    `crates/openjiuwen-core/src/graph/migrate_tests/`（`#[cfg(test)] mod`）。
// —— 2026-10-11（C05 门面收窄）：`operator` 整模块转 `pub(crate)`，本 crate 作为
//    外部消费者不再可达 ⇒ 按既定口径内迁至
//    `crates/openjiuwen-core/src/operator/migrate_tests/`（`#[cfg(test)] mod`）。
pub mod session;
pub mod single_agent;
pub mod sys_operation;