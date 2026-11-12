//! The `awareness` subsystem — the Rust port of the structured-condition
//! ECA (Event-Condition-Action) runtime from Jiuwen-BBP's Java package
//! `com.openjiuwen.core.awareness`: the `information` centre port plus the
//! complete `trigger` runtime (condition tree, composite evaluation, driving
//! cycles, execution gateway, permission policy, run worker, time/signal/
//! perception sources, store, validation, lifecycle assembly).
//!
//! # Layering
//!
//! Layer 2, alongside `session` / `context` / `memory`:
//!
//! ```text
//! {session, context, memory, awareness} -> common
//! ```
//!
//! `awareness` may name `common` and **nothing else in-crate** — narrower
//! than its layer-2 siblings, by design: the Java upstream's only non-JDK
//! dependencies are slf4j, one Jackson `ObjectMapper` and one log shim, all
//! mapped to external crates here (`log` / `serde_json`; plus `chrono` /
//! `tokio`, and `rusqlite` behind the `awareness-sqlite` feature). In
//! particular it does NOT use the `crate::store` base — its SQLite schema
//! is trigger-domain-specific and lives in `trigger/store/sqlite/`
//! (the `SqliteSessionStore` precedent: domain tables stay in the domain
//! module, behind the rusqlite feature gate).
//!
//! It never names sibling layer-2 modules, anything at layer 3 or above,
//! `crate::jiuwen_*` submodule paths, the `global_*` port singletons, or
//! the `openjiuwen-harness` crate; `tests/arch_awareness_layers.rs`
//! enforces this.
//!
//! # Sourcing
//!
//! Implementation source (read-only): Jiuwen-BBP
//! `openjiuwen_extension/src/{main,test}/java/com/openjiuwen/core/awareness/`,
//! packages `information` (8 files) + `trigger` (71 files). The `expression`
//! package is NOT ported by this change (separate route, zero coupling with
//! `trigger`). Java is the single source of truth — there is no Python
//! original. Known semantic quirk carried over verbatim (see the change's
//! design §4): DST handling is best-effort, misfire has no dedicated policy,
//! event fan-out limit defaults to 16.
//!
//! OpenSpec change: `openspec/changes/2026-10-29-awareness-eca-migration/`.
//!
//! # Status
//!
//! Facade only — submodules land per the change's task batches (T03+).

// —— 子模块（随 OpenSpec change 各任务批次落地）：
// | `awareness::errors`       | 根项 | awareness 域错误面（契约校验 + store 层错误收敛点） |
// | `awareness::information`  | 分组 | 信息中心端口与事件/查询/订阅契约（Java information 包） |
// | `awareness::trigger`      | 分组 | 触发器运行时（T04 起逐批落地） |
//
// 整门面随 `awareness-core` 基刀出图（`lib.rs` 同行门控；l0 不带任何
// awareness 刀，l1/full 恒带）；`awareness-sqlite` 只门控
// `trigger/store/sqlite/` 的 rusqlite 生产落点。 ——
pub mod errors;
pub mod information;
pub mod trigger;
