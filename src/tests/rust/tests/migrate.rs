//! 核心模块测试（迁移自 `openjiuwen_src/src/test/java/com/openjiuwen/core/*`）。
//!
//! 本文件是 Cargo 集成测试入口（target 名：`migrate`），通过 `#[path]` 指向
//! 模块目录 `tests/migrate/`（其中 `mod.rs` 声明逐模块子模块）。子模块按被测的
//! Rust 核心模块组织，与 Java 命名空间近似（已简化）。
//! 每个子模块的 `mod.rs` 提供该模块迁移说明；未迁移清单统一记录在
//! `tests/migrate/README.md` 中。
//!
//! 执行方式（见 `src/tests/rust/run-migrate-tests.ps1`）：
//! - 全部迁移用例：`cargo test -p openjiuwen-tests --test migrate`
//! - 单个模块：`cargo test -p openjiuwen-tests --test migrate migrate::<module>`

#[path = "migrate/mod.rs"]
mod migrate;
