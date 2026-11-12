//! Runtime lock 测试族（Java `SqliteRuntimeLockTest`）。
//!
//! 锁表必须跨连接可见——in-memory 库各连接互相隔离，全部用例走文件库
//!（Java `@TempDir` → 手搓临时路径 `temp_db_path`，`store_tests.rs` 惯
//! 例）；Java `openConnection` 的 `PRAGMA busy_timeout = 2000` 同构平移。
//!
//! Java 的真实时间依赖（`Thread.sleep(100)` 等 TTL 过期 / 默认 30s 租
//! 约下的新鲜判定）→ 注入 `MutableClock` 确定性推进（design D9；判据
//! 同为「心跳龄 vs TTL」）。Java「模拟崩溃」= 不调 `close()` 直接弃
//! JDBC 连接 → Rust `std::mem::forget`（跳过 Drop，sentinel 行留在库
//! 里；连接不关即崩溃语义）。
//!
//! Java `close()` 在 Rust 拆两半（见 `runtime_lock.rs` 模块文档）：释放
//! 半边是显式 `release()`、资源半边是 `Drop`——close-后-仍可调的断言
//!（Java `heartbeatReturnsFalseAfterClose`）因此落在 `release()` 上。

use chrono::{DateTime, TimeZone, Utc};
use rusqlite::{params, Connection};
use std::sync::Arc;

use crate::awareness::trigger::source::MutableClock;
use crate::awareness::trigger::store::sqlite::SqliteRuntimeLock;

const LOCK_NAME: &str = "trigger-runtime";

fn temp_db_path(tag: &str) -> String {
    let name = format!(
        "jiuwen-awareness-runtime-lock-{tag}-{}.sqlite",
        uuid::Uuid::new_v4()
    );
    std::env::temp_dir()
        .join(name)
        .to_string_lossy()
        .into_owned()
}

/// Java `openConnection`（`jdbc:sqlite:` + `PRAGMA busy_timeout = 2000`）。
fn open_connection(db: &str) -> Connection {
    let conn = Connection::open(db).expect("open db file");
    conn.execute_batch("PRAGMA busy_timeout = 2000;")
        .expect("set busy timeout");
    conn
}

fn base_instant() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 8, 20, 10, 0, 0).unwrap()
}

// Java `runtimeLockRejectsSecondOwnerAndReleasesOnClose`。
#[test]
fn runtime_lock_rejects_second_owner_and_releases_on_close() {
    let db = temp_db_path("runtime-lock");

    let first =
        SqliteRuntimeLock::new(open_connection(&db), LOCK_NAME, "owner-1").expect("first lock");
    first.acquire().expect("first owner acquires");
    assert!(first.is_held());

    let second =
        SqliteRuntimeLock::new(open_connection(&db), LOCK_NAME, "owner-2").expect("second lock");
    let err = second.acquire().expect_err("second owner must be rejected");
    assert!(err.to_string().contains(LOCK_NAME), "got: {err}");
    assert!(!second.is_held());
    // Java try-with-resources：second 关闭（未持有 → 无 SQL）。
    drop(second);

    // Java try-with-resources：first 关闭（持有 → 删行释放）。
    drop(first);

    let third =
        SqliteRuntimeLock::new(open_connection(&db), LOCK_NAME, "owner-3").expect("third lock");
    third.acquire().expect("third owner acquires after release");
    assert!(third.is_held());
}

// Java `closeWithoutAcquireIsSafeAndIdempotent`——未持锁的 close 安全且
// 幂等；Rust 的 close 拆半后此断言落在 release() 上（Drop 承担资源半
// 边）。顺带钉死默认租约 30s 与访问器。
#[test]
fn close_without_acquire_is_safe_and_idempotent() {
    let db = temp_db_path("runtime-lock-idle");

    let lock =
        SqliteRuntimeLock::new(open_connection(&db), LOCK_NAME, "owner-1").expect("idle lock");
    assert!(!lock.is_held());
    assert_eq!(lock.lock_name(), LOCK_NAME);
    assert_eq!(lock.owner_id(), "owner-1");
    assert_eq!(lock.lease_ttl(), chrono::Duration::seconds(30));
    lock.release().expect("close without acquire is safe");
    lock.release().expect("close is idempotent");
}

// Java `forceReleaseAllowsRestartAfterStaleSentinel`。
#[test]
fn force_release_allows_restart_after_stale_sentinel() {
    let db = temp_db_path("runtime-lock-stale");

    // 模拟崩溃：acquire 后不调 close（Java 直接弃 JDBC 连接；Rust 以
    // mem::forget 跳过 Drop），sentinel 行留在库里。
    let crashed =
        SqliteRuntimeLock::new(open_connection(&db), LOCK_NAME, "owner-1").expect("crashed lock");
    crashed.acquire().expect("crashed runtime acquires");
    std::mem::forget(crashed);

    let survivor =
        SqliteRuntimeLock::new(open_connection(&db), LOCK_NAME, "owner-2").expect("survivor lock");
    // 崩溃运行时留下的 sentinel 阻断重启（心跳仍在 30s 租约内——系统
    // 钟下 acquire 与检查间隔仅数毫秒，与 Java 同判据）。
    let err = survivor
        .acquire()
        .expect_err("stale sentinel left by the crashed runtime blocks restart");
    assert!(err.to_string().contains(LOCK_NAME), "got: {err}");
    assert!(!survivor.is_held());

    // 文档化的手工恢复逃生舱。
    survivor.force_release().expect("force release");

    survivor.acquire().expect("acquire after force release");
    assert!(survivor.is_held());
}

// Java `staleLockIsAutoTakenOverWhenHeartbeatExpires`——Java 用 TTL 50ms
// + `Thread.sleep(100)`；MutableClock 推进 100ms 是同一判据的确定性表
// 达（心跳龄 100ms > TTL 50ms）。
#[test]
fn stale_lock_is_auto_taken_over_when_heartbeat_expires() {
    let db = temp_db_path("runtime-lock-auto-stale");
    let clock = Arc::new(MutableClock::new(base_instant()));

    let crashed = SqliteRuntimeLock::with_clock(
        open_connection(&db),
        clock.clone(),
        LOCK_NAME,
        "owner-1",
        chrono::Duration::milliseconds(50),
    )
    .expect("crashed lock");
    crashed.acquire().expect("crashed runtime acquires");
    std::mem::forget(crashed); // 模拟崩溃：不调 close
    clock.advance(chrono::Duration::milliseconds(100)); // Java Thread.sleep(100)

    let survivor = SqliteRuntimeLock::with_clock(
        open_connection(&db),
        clock,
        LOCK_NAME,
        "owner-2",
        chrono::Duration::milliseconds(50),
    )
    .expect("survivor lock");
    survivor.acquire().expect("stale lock is auto-taken-over");
    assert!(survivor.is_held());
}

// Java `heartbeatKeepsLockAlive`——Java 全程瞬时完成（心跳平凡新鲜）；
// Rust 以 MutableClock 显式推进强化同一语义：T+120 检查、心跳龄 60ms——
// 若无 T+60 的心跳刷新，龄 120ms > TTL 100ms 会被判 stale 接管（心跳
// 刷新确实续命）。
#[test]
fn heartbeat_keeps_lock_alive() {
    let db = temp_db_path("runtime-lock-heartbeat");
    let clock = Arc::new(MutableClock::new(base_instant()));

    let lock = SqliteRuntimeLock::with_clock(
        open_connection(&db),
        clock.clone(),
        LOCK_NAME,
        "owner-1",
        chrono::Duration::milliseconds(100),
    )
    .expect("lock");
    lock.acquire().expect("acquire");
    clock.advance(chrono::Duration::milliseconds(60));
    assert!(lock.heartbeat());

    clock.advance(chrono::Duration::milliseconds(60));

    // 第二持有者仍被拒：心跳在 T+60 刷新过，T+120 检查时龄仅 60ms
    // < TTL 100ms。
    let second = SqliteRuntimeLock::with_clock(
        open_connection(&db),
        clock,
        LOCK_NAME,
        "owner-2",
        chrono::Duration::milliseconds(100),
    )
    .expect("second lock");
    let err = second
        .acquire()
        .expect_err("second owner must be blocked while heartbeat is fresh");
    assert!(err.to_string().contains(LOCK_NAME), "got: {err}");
}

// Java `heartbeatReturnsFalseAfterClose`——Java close 后对象仍可调
// heartbeat（靠 !held 早退，不触已关连接）；Rust 的 close 拆半后此
// 断言落在 release() 上（Drop 之前），语义同源：释放后 held=false，
// heartbeat 不触 SQL 直接 false。
#[test]
fn heartbeat_returns_false_after_close() {
    let db = temp_db_path("runtime-lock-hb-close");

    let lock = SqliteRuntimeLock::new(open_connection(&db), LOCK_NAME, "owner-1").expect("lock");
    lock.acquire().expect("acquire");
    lock.release().expect("close");
    assert!(!lock.heartbeat());
}

// Java `v1TableIsUpgradedWithHeartbeatColumn`——v1 形状（无
// last_heartbeat_ms）的旧表在 acquire 时被幂等 ALTER 补列；旧行的 NULL
// 心跳按 JDBC `getLong` 语义读作 0 → 恒判 stale → 接管。
#[test]
fn v1_table_is_upgraded_with_heartbeat_column() {
    let db = temp_db_path("runtime-lock-v1-upgrade");

    {
        let conn = open_connection(&db);
        conn.execute_batch(
            "CREATE TABLE trigger_runtime_lock (\
                 lock_name TEXT PRIMARY KEY, \
                 owner_id TEXT NOT NULL, \
                 acquired_at_ms INTEGER NOT NULL);",
        )
        .expect("create v1 table");
        conn.execute(
            "INSERT INTO trigger_runtime_lock(lock_name, owner_id, acquired_at_ms) VALUES (?,?,?)",
            params![LOCK_NAME, "old-owner", 1_785_000_000_000_i64],
        )
        .expect("seed v1 row");
    }

    let lock = SqliteRuntimeLock::new(open_connection(&db), LOCK_NAME, "new-owner")
        .expect("lock on v1 table");
    lock.acquire()
        .expect("v1 row has NULL heartbeat -> treated as stale -> takeover");
    assert!(lock.is_held());

    // Rust 独有防线（超出 Java 断言面）：接管后的行已是 v2 形状、属新
    // 持有者，且心跳列非空。
    let conn = open_connection(&db);
    let (owner, heartbeat): (String, i64) = conn
        .query_row(
            "SELECT owner_id, last_heartbeat_ms FROM trigger_runtime_lock WHERE lock_name = ?",
            params![LOCK_NAME],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("read lock row");
    assert_eq!(owner, "new-owner");
    assert!(heartbeat > 0, "heartbeat must be populated after takeover");
}

// Rust 独有防线（Java 未覆盖的失败分支）：心跳 SQL 失败（表被外部拆
// 除）→ heartbeat 返回 false 且 held 不复位（false ≠ lost——0-rows 的
// 丢失分支才复位 held）。
#[test]
fn heartbeat_returns_false_on_sql_failure_without_resetting_held() {
    let db = temp_db_path("runtime-lock-hb-sql-failure");

    let lock = SqliteRuntimeLock::new(open_connection(&db), LOCK_NAME, "owner-1").expect("lock");
    lock.acquire().expect("acquire");

    // 背后拆表（另一连接），模拟 SQL 失败路径。
    let saboteur = open_connection(&db);
    saboteur
        .execute_batch("DROP TABLE trigger_runtime_lock;")
        .expect("drop lock table");
    drop(saboteur);

    assert!(!lock.heartbeat());
    // Java 的 SQLException 分支不改 held——锁仍标记持有，后台只能重试
    // 心跳，直到 stale 接管兜底。
    assert!(lock.is_held());
}
