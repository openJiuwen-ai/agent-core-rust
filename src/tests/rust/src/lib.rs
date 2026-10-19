//! openjiuwen-tests — openjiuwen-core 迁移测试工程（根目录 `src/tests/rust`）。
//!
//! 本 crate 为 workspace 独立测试工程（包名 `openjiuwen-tests`），与根目录
//! `src/tests/` 下的 Python QA-SDD 测试框架（pytest）共存。
//! 测试代码位于 `src/tests/rust/tests/`（标准 Cargo 集成测试目录），
//! `tests/migrate.rs` 为迁移测试入口，全部用例通过公开 API `openjiuwen_core::...`
//! 调用被测模块，核心 crate 本身不携带这些测试。
//!
//! 说明：
//! - lib 目标为空（仅承载工程文档），实际用例全部位于 `tests/` 集成测试目录；
//! - 执行方式见 `src/tests/rust/run-migrate-tests.ps1`。
