//! SQLite 持久化（Java `trigger.store.sqlite` 包）。
//!
//! 领域表内聚于此（design D2 / 事实 8，`SqliteSessionStore` 先例），随
//! `awareness-sqlite` 刀出图（D6）：
//!
//! - [`codec`]——条件/动作树的行内 JSON 编解码（Java `SqliteCodec`，T10）；
//! - [`schema`]——DDL + `PRAGMA user_version` 顺序迁移（design D5，T10）；
//! - [`store`]——`SqliteTriggerStore` 本体：CRUD + 乐观锁 revision + run
//!  状态机 + 投递流（T11）；
//! - `materialize`——`materializeEvent` / `materializeSignal` 四路径物化
//!   与复合事件运行态（T11）；
//! - [`runtime_lock`]——`SqliteRuntimeLock` 单实例哨兵行锁（T12）。
//!
//! codec / schema / materialize 是 store 的实现细节（Java 侧
//! package-private），保持模块私有 + `pub(super)` 项；对外是
//! [`SqliteTriggerStore`] 与 [`SqliteRuntimeLock`]（Java 侧同为 public：
//! 宿主须先持锁、再建 store——单实例约束由锁承担）。

mod codec;
mod materialize;
mod runtime_lock;
mod schema;
mod store;

pub use runtime_lock::SqliteRuntimeLock;
pub use store::SqliteTriggerStore;
