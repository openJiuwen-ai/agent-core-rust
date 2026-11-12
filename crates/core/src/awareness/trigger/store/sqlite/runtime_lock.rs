//! 单实例运行时锁（Java `SqliteRuntimeLock`）——SQLite sentinel 行 +
//! lease / heartbeat。
//!
//! 锁是 `trigger_runtime_lock` 表里一行已提交的主键行：acquire 以当前
//! 时刻同时写 `acquired_at_ms` 与 `last_heartbeat_ms` 插入该行；心跳
//! 周期性刷新 `last_heartbeat_ms`（心跳循环由宿主驱动——本类型只提供
//! [`heartbeat`](SqliteRuntimeLock::heartbeat) 原语，Java 亦然）。持锁
//! 进程崩溃后心跳停止，后续启动以 `last_heartbeat_ms` 对比 lease TTL
//! 判定 stale 并自动接管。
//!
//! **stale 自动恢复**：acquire 撞唯一约束时读既有行的
//! `last_heartbeat_ms`——超龄（≥ lease TTL）则在一个事务里「删旧 + 插
//! 新」原子接管；仍在租约内则 acquire 失败（另一 TriggerRuntime 实例
//! 持有）。
//!
//! **v1→v2 版本化迁移（design 事实 10）**：`last_heartbeat_ms` 列是
//! Java schema v2 后加的，故建表不是一句 `CREATE TABLE IF NOT EXISTS`
//! 了事——那会把 v1 旧表留在无心跳列的形状上。`ensure_table` 保留
//! Java 的幂等对：CREATE IF NOT EXISTS（新库直接 v2 形状）+ 试错
//! ALTER 补列（v1 旧表升级；v2 表撞 duplicate column 被吞掉）。锁表
//! 与 store 的 `PRAGMA user_version` 链无关：锁可独立建在未跑 store
//! 迁移的连接上（Java 同构，锁表自管）。
//!
//! **`AutoCloseable` → `Drop` + [`release`](SqliteRuntimeLock::release)**：
//! Java `close()` 做两件事——删 sentinel 行（若持有）+ 关连接。Rust 拆
//! 两半：`release` 是可显式调用、幂等的释放半边（Java 测试在 close
//! 之后还调 `heartbeat`，对象必须继续可用——消费所有权的话调不了）；
//! 连接关闭由 `Drop` 承担（drop 时仍持有则尽力删行，错误只能
//! `log::warn`——Drop 不能返回 Result，Java 的错误聚合/抛出在 Rust 不
//! 可表达）。
//!
//! Java 死代码不移植：`TAKEOVER` 语句（带 `last_heartbeat_ms = ?` 条件
//! 的 DELETE）从未被引用——真实接管路径是「无条件 DELETE + INSERT」
//! 事务对。
//!
//! Java `Instant.now()` 直连系统钟 → 注入 [`Clock`]（design D9；stale
//! / heartbeat 语义以 `MutableClock` 确定性测试，不靠真实 sleep）；
//! `volatile boolean held` → 与连接同锁的 `LockInner::held`（方法级
//! 原子性，`SqliteTriggerStore` 的 `Mutex<StoreInner>` 同构）。
//!
//! [`Clock`]: crate::awareness::trigger::source::Clock

use std::sync::{Arc, Mutex, MutexGuard};

use rusqlite::{params, Connection, OptionalExtension};

use crate::awareness::errors::{AwarenessError, TriggerStoreError};
use crate::awareness::trigger::source::{Clock, SystemClock};

use super::store::{is_unique_violation, require_non_blank};

/// Java 一级构造器的默认租约 `Duration.ofSeconds(30)`。
const DEFAULT_LEASE_TTL_SECS: i64 = 30;

/// Java `CREATE_LOCK_TABLE`（v2 形状：含 `last_heartbeat_ms`）。
const CREATE_LOCK_TABLE: &str = "CREATE TABLE IF NOT EXISTS trigger_runtime_lock (\
     lock_name TEXT PRIMARY KEY, \
     owner_id TEXT NOT NULL, \
     acquired_at_ms INTEGER NOT NULL, \
     last_heartbeat_ms INTEGER NOT NULL)";

/// Java `ALTER_ADD_HEARTBEAT_COLUMN`——v1 旧表（无心跳列）的补列升级；
/// v2 表上撞 duplicate column，按 Java `catch (SQLException ignored)`
/// 口径吞掉。
const ALTER_ADD_HEARTBEAT_COLUMN: &str =
    "ALTER TABLE trigger_runtime_lock ADD COLUMN last_heartbeat_ms INTEGER";

/// Java `INSERT_LOCK`。
const INSERT_LOCK: &str = "INSERT INTO trigger_runtime_lock(lock_name, owner_id, \
     acquired_at_ms, last_heartbeat_ms) VALUES (?,?,?,?)";

/// Java `DELETE_LOCK`。
const DELETE_LOCK: &str = "DELETE FROM trigger_runtime_lock WHERE lock_name = ?";

/// Java `SELECT_LOCK` 顺带查了 `acquired_at_ms` 但从未使用——只取两列。
const SELECT_LOCK: &str =
    "SELECT owner_id, last_heartbeat_ms FROM trigger_runtime_lock WHERE lock_name = ?";

/// Java `HEARTBEAT`。
const HEARTBEAT: &str = "UPDATE trigger_runtime_lock SET last_heartbeat_ms = ? \
     WHERE lock_name = ? AND owner_id = ?";

/// 连接 + 持有标志（同一把锁保护——Java `volatile held` 的方法级原子性
/// 对应物）。
struct LockInner {
    connection: Connection,
    held: bool,
}

/// 单实例运行时锁（Java `SqliteRuntimeLock`，`AutoCloseable`）。
///
/// 一个独立的运行时锁应在 [`SqliteTriggerStore`] 使用前持有，保证没有
/// 第二个 TriggerRuntime 触碰同一数据库。
///
/// [`SqliteTriggerStore`]: super::SqliteTriggerStore
pub struct SqliteRuntimeLock {
    inner: Mutex<LockInner>,
    lock_name: String,
    owner_id: String,
    lease_ttl: chrono::Duration,
    clock: Arc<dyn Clock>,
}

impl SqliteRuntimeLock {
    /// Java `SqliteRuntimeLock(Connection, String, String)`——默认租约
    /// 30s、系统时钟。
    pub fn new(
        connection: Connection,
        lock_name: &str,
        owner_id: &str,
    ) -> Result<Self, AwarenessError> {
        Self::with_lease_ttl(
            connection,
            lock_name,
            owner_id,
            chrono::Duration::seconds(DEFAULT_LEASE_TTL_SECS),
        )
    }

    /// Java `SqliteRuntimeLock(Connection, String, String, Duration)`——
    /// 系统时钟。心跳间隔应至多取 TTL 的 1/3，容错漏拍。
    pub fn with_lease_ttl(
        connection: Connection,
        lock_name: &str,
        owner_id: &str,
        lease_ttl: chrono::Duration,
    ) -> Result<Self, AwarenessError> {
        Self::with_clock(
            connection,
            Arc::new(SystemClock),
            lock_name,
            owner_id,
            lease_ttl,
        )
    }

    /// 时钟注入档（design D9——Java 直连 `Instant.now()`，Rust 侧所有
    /// now 决策走注入 `Clock` 以便确定性测试）。
    pub fn with_clock(
        connection: Connection,
        clock: Arc<dyn Clock>,
        lock_name: &str,
        owner_id: &str,
        lease_ttl: chrono::Duration,
    ) -> Result<Self, AwarenessError> {
        require_non_blank(lock_name, "lockName")?;
        require_non_blank(owner_id, "ownerId")?;
        Ok(Self {
            inner: Mutex::new(LockInner {
                connection,
                held: false,
            }),
            lock_name: lock_name.to_owned(),
            owner_id: owner_id.to_owned(),
            lease_ttl,
            clock,
        })
    }

    /// Java `lockName()`。
    pub fn lock_name(&self) -> &str {
        &self.lock_name
    }

    /// Java `ownerId()`。
    pub fn owner_id(&self) -> &str {
        &self.owner_id
    }

    /// Java `leaseTtl()`。
    pub fn lease_ttl(&self) -> chrono::Duration {
        self.lease_ttl
    }

    /// Java `isHeld()`。
    pub fn is_held(&self) -> bool {
        self.lock_state().held
    }

    /// Java `acquire()`——插入 sentinel 行；撞唯一约束时检查既有锁的
    /// 心跳是否过租约，过则自动接管（见模块文档的 stale 恢复说明）。
    pub fn acquire(&self) -> Result<(), AwarenessError> {
        let mut inner = self.lock_state();
        self.ensure_table(&inner)?;
        let now = self.clock.now().timestamp_millis();
        let result = inner.connection.execute(
            INSERT_LOCK,
            params![self.lock_name, self.owner_id, now, now],
        );
        match result {
            Ok(_) => {}
            Err(err) if is_unique_violation(&err) => {
                // 行已存在——检查心跳是否过租约。
                if self.try_takeover_stale_lock(&inner, now) {
                    inner.held = true;
                    return Ok(());
                }
                return Err(TriggerStoreError::Backend(format!(
                    "runtime lock '{}' is held by another TriggerRuntime instance: {err}",
                    self.lock_name
                ))
                .into());
            }
            Err(err) => {
                return Err(TriggerStoreError::Backend(format!(
                    "failed to acquire runtime lock '{}': {err}",
                    self.lock_name
                ))
                .into());
            }
        }
        inner.held = true;
        Ok(())
    }

    /// Java `heartbeat()`——后台周期调用；返回 false 表示锁已丢失（行
    /// 被他人删除/覆写）或 SQL 失败（后者不复位 `held`，与 Java 一
    /// 致——false ≠ lost）。
    pub fn heartbeat(&self) -> bool {
        let mut inner = self.lock_state();
        if !inner.held {
            return false;
        }
        let now = self.clock.now().timestamp_millis();
        match inner
            .connection
            .execute(HEARTBEAT, params![now, self.lock_name, self.owner_id])
        {
            Ok(updated) if updated > 0 => true,
            Ok(_) => {
                log::warn!(
                    "[runtime-lock] '{}' lost: heartbeat update affected 0 rows",
                    self.lock_name
                );
                inner.held = false;
                false
            }
            Err(err) => {
                log::warn!(
                    "[runtime-lock] '{}' heartbeat failed: {err}",
                    self.lock_name
                );
                false
            }
        }
    }

    /// Java `forceRelease()`——无条件删行（手工恢复的逃生舱）。SQL 失败
    /// 时 `held` 不复位（Java 异常抛出后不落 `held = false`）。
    pub fn force_release(&self) -> Result<(), AwarenessError> {
        let mut inner = self.lock_state();
        inner
            .connection
            .execute(DELETE_LOCK, params![self.lock_name])
            .map_err(|err| {
                TriggerStoreError::Backend(format!(
                    "failed to force-release runtime lock '{}': {err}",
                    self.lock_name
                ))
            })?;
        inner.held = false;
        Ok(())
    }

    /// Java `close()` 的释放半边：删 sentinel 行（若持有）并复位
    /// `held`；幂等（未持有 → 无操作）。连接的关闭由 `Drop` 承担
    /// （所有权移走时自动发生）。删行失败时 `held` 照样复位（Java
    /// close 的尽力语义：失败只记 warn，不阻断后续连接关闭），错误以
    /// Java `error closing runtime lock` 消息抛出。
    pub fn release(&self) -> Result<(), AwarenessError> {
        let mut inner = self.lock_state();
        if !inner.held {
            return Ok(());
        }
        inner.held = false;
        if let Err(err) = inner
            .connection
            .execute(DELETE_LOCK, params![self.lock_name])
        {
            log::warn!("failed to release runtime lock '{}': {err}", self.lock_name);
            return Err(TriggerStoreError::Backend(format!(
                "error closing runtime lock '{}': {err}",
                self.lock_name
            ))
            .into());
        }
        Ok(())
    }

    fn lock_state(&self) -> MutexGuard<'_, LockInner> {
        self.inner.lock().expect("runtime lock state")
    }

    /// Java `ensureTable()`——建表（新库 v2 形状）+ 幂等 ALTER（v1 旧表
    /// 补 `last_heartbeat_ms` 列；版本化迁移见模块文档）。
    fn ensure_table(&self, inner: &LockInner) -> Result<(), AwarenessError> {
        inner
            .connection
            .execute_batch(CREATE_LOCK_TABLE)
            .map_err(|err| {
                TriggerStoreError::Backend(format!(
                    "failed to ensure runtime lock table for '{}': {err}",
                    self.lock_name
                ))
            })?;
        // v2 表撞 duplicate column 属预期；其余错误同样吞掉（Java
        // `catch (SQLException ignored)` 的全量口径）——若表真缺列，
        // 随后的 INSERT 会以 Backend 错误报出。
        let _ = inner.connection.execute_batch(ALTER_ADD_HEARTBEAT_COLUMN);
        Ok(())
    }

    /// Java `tryTakeoverStaleLock(now)`——SQL 错误一律吞掉返回 false
    /// （acquire 随之落「held by another」分支报出）。
    fn try_takeover_stale_lock(&self, inner: &LockInner, now: i64) -> bool {
        // 检查既有锁的心跳是否过租约。
        let existing = match inner
            .connection
            .query_row(SELECT_LOCK, params![self.lock_name], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<i64>>(1)?))
            })
            .optional()
        {
            Ok(existing) => existing,
            Err(err) => {
                log::warn!(
                    "[runtime-lock] failed to check stale lock '{}': {err}",
                    self.lock_name
                );
                return false;
            }
        };
        let Some((existing_owner, last_heartbeat)) = existing else {
            return false;
        };
        // JDBC `getLong` 对 NULL 返回 0——v1 升级行的 NULL 心跳恒判
        // stale（`v1_table_is_upgraded_with_heartbeat_column` 的支点）。
        let last_heartbeat = last_heartbeat.unwrap_or(0);
        let age_ms = now - last_heartbeat;
        let ttl_ms = self.lease_ttl.num_milliseconds();
        if age_ms < ttl_ms {
            log::info!(
                "[runtime-lock] '{}' held by '{}' (heartbeat {age_ms}ms ago, TTL {ttl_ms}ms, still fresh)",
                self.lock_name,
                existing_owner
            );
            return false;
        }
        log::info!(
            "[runtime-lock] '{}' stale: heartbeat {age_ms}ms ago exceeds TTL {ttl_ms}ms, taking over",
            self.lock_name
        );
        // 删旧 + 插新同事务（Java `setAutoCommit(false)` / `commit` /
        // `rollback`；rusqlite `Transaction` drop 即回滚）。
        let tx = match inner.connection.unchecked_transaction() {
            Ok(tx) => tx,
            Err(err) => {
                log::warn!(
                    "[runtime-lock] failed to take over stale lock '{}': {err}",
                    self.lock_name
                );
                return false;
            }
        };
        let takeover = tx
            .execute(DELETE_LOCK, params![self.lock_name])
            .and_then(|_| {
                tx.execute(
                    INSERT_LOCK,
                    params![self.lock_name, self.owner_id, now, now],
                )
            })
            .and_then(|_| tx.commit());
        match takeover {
            Ok(()) => true,
            Err(err) => {
                log::warn!(
                    "[runtime-lock] failed to take over stale lock '{}': {err}",
                    self.lock_name
                );
                false
            }
        }
    }
}

impl Drop for SqliteRuntimeLock {
    /// Java `close()` 的资源半边：若仍持有则尽力删行（错误只能
    /// `log::warn`，见模块文档）；连接随 `LockInner` drop 自动关闭。
    /// 删不掉的行由后续启动的 stale 接管兜底——这正是 lease 机制存在
    /// 的理由。中毒锁恢复 guard（panic 后仍尽力删行）。
    fn drop(&mut self) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !inner.held {
            return;
        }
        inner.held = false;
        if let Err(err) = inner
            .connection
            .execute(DELETE_LOCK, params![self.lock_name])
        {
            log::warn!("failed to release runtime lock '{}': {err}", self.lock_name);
        }
    }
}

#[cfg(all(test, feature = "awareness-sqlite"))]
#[path = "runtime_lock_tests.rs"]
mod runtime_lock_tests;
