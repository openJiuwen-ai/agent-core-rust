//! SQLite schema DDL 与 `PRAGMA user_version` 顺序迁移（design D5）。
//!
//! Java 版的版本载体是 `trigger_schema_version` 表（`MAX(version)`），
//! `migrate()` 靠 `IF NOT EXISTS` + 试错 ALTER + `addColumnIfNotExists`
//! （`PRAGMA table_info` 预检）做幂等。Rust 版按 D5 改为
//! `PRAGMA user_version` + 顺序迁移链：
//!
//! - 步 1 = Java v1 形状（`trigger_definitions` 无 metadata 三列、
//!   `trigger_runs` 无 `route_path`）+ 7 个基础索引；
//! - 步 2 = Java 的 v2 演进（`route_path` + metadata 三列 + 3 个
//!   partial 索引）。
//! - 新库从 `user_version = 0` 走完整条链（ALTER 路径因此恒被构造性
//!   覆盖），v1 库只走步 2，v2 库不动。
//! - 每步包一个事务：SQLite 的 DDL 是事务性的，失败整步回滚，
//!   `user_version` 写入与表结构同进退，不留半迁移状态（优于 Java 的
//!   逐条 autocommit：半途崩溃不会留下「列已加、版本未记」的库）。
//!
//! **不读 Java 旧库（D5 锁定）**：Java 写的库没有 `user_version` 记录、
//! 且表已带 v2 列——本链下会在步 2 的 ALTER 处报 duplicate column 而
//! 拒绝迁移，属预期（不支持面，宁拒勿错）。

use rusqlite::Connection;

use crate::awareness::errors::TriggerStoreError;

/// 当前 schema 版本（Java `SCHEMA_VERSION = 2`；迁移链目标，测试断言
/// 消费）。
#[cfg_attr(not(test), expect(dead_code, reason = "schema 测试断言消费"))]
pub(super) const SCHEMA_VERSION: i64 = 2;

/// Java `CREATE_DEFINITIONS`（v1 形状：无 `automation_key` /
/// `candidate_id` / `idempotency_key`——v2 补）。
const CREATE_DEFINITIONS_V1: &str = "CREATE TABLE IF NOT EXISTS trigger_definitions (\
     trigger_id TEXT PRIMARY KEY, \
     owner_id TEXT NOT NULL, \
     device_id TEXT NOT NULL, \
     session_id TEXT, \
     interaction_id TEXT, \
     created_by TEXT, \
     delivery_key TEXT, \
     name TEXT, \
     condition_data TEXT NOT NULL, \
     action_data TEXT NOT NULL, \
     revision INTEGER NOT NULL, \
     next_fire_at_ms INTEGER, \
     enabled INTEGER NOT NULL, \
     created_at_ms INTEGER NOT NULL, \
     updated_at_ms INTEGER NOT NULL)";

/// Java `CREATE_EVENTS`。
const CREATE_EVENTS: &str = "CREATE TABLE IF NOT EXISTS trigger_events (\
     event_id TEXT PRIMARY KEY, \
     source_instance_id TEXT NOT NULL, \
     owner_id TEXT NOT NULL, \
     deduplication_key TEXT NOT NULL, \
     occurred_at_ms INTEGER NOT NULL, \
     payload TEXT NOT NULL)";

/// Java `CREATE_EVENT_DEDUP`。
const CREATE_EVENT_DEDUP: &str = "CREATE TABLE IF NOT EXISTS trigger_event_dedup (\
     source_instance_id TEXT NOT NULL, \
     owner_id TEXT NOT NULL, \
     deduplication_key TEXT NOT NULL, \
     first_event_id TEXT NOT NULL, \
     first_seen_at_ms INTEGER NOT NULL, \
     expires_at_ms INTEGER NOT NULL, \
     PRIMARY KEY (source_instance_id, owner_id, deduplication_key))";

/// Java `CREATE_RUNS`（v1 形状：无 `route_path`——v2 补）。
const CREATE_RUNS_V1: &str = "CREATE TABLE IF NOT EXISTS trigger_runs (\
     run_id TEXT PRIMARY KEY, \
     trigger_id TEXT NOT NULL, \
     occurrence_key TEXT NOT NULL, \
     owner_id TEXT NOT NULL, \
     device_id TEXT NOT NULL, \
     action_data TEXT NOT NULL, \
     status TEXT NOT NULL, \
     attempt INTEGER NOT NULL, \
     manual INTEGER NOT NULL, \
     scheduled_at_ms INTEGER, \
     claimed_at_ms INTEGER, \
     started_at_ms INTEGER, \
     finished_at_ms INTEGER, \
     worker_id TEXT, \
     fencing_token TEXT, \
     error_message TEXT, \
     lease_until_ms INTEGER, \
     output TEXT, \
     created_at_ms INTEGER NOT NULL)";

/// Java `CREATE_DELIVERY_EVENTS`。
const CREATE_DELIVERY_EVENTS: &str = "CREATE TABLE IF NOT EXISTS trigger_delivery_events (\
     event_id INTEGER PRIMARY KEY AUTOINCREMENT, \
     owner_id TEXT NOT NULL, \
     device_id TEXT NOT NULL, \
     trigger_id TEXT NOT NULL, \
     run_id TEXT NOT NULL, \
     type TEXT NOT NULL, \
     payload TEXT, \
     occurred_at_ms INTEGER NOT NULL)";

/// v1 步：五张基础表 + 7 个基础索引（Java `TABLE_DDLS` / `INDEX_DDLS`
/// 前七条，DDL 文本逐词对齐 Java 拼接结果）。v1 形状对测试可见
///（v1→v2 迁移用例构造旧库）。
pub(super) const V1_STATEMENTS: &[&str] = &[
    CREATE_DEFINITIONS_V1,
    CREATE_EVENTS,
    CREATE_EVENT_DEDUP,
    CREATE_RUNS_V1,
    CREATE_DELIVERY_EVENTS,
    "CREATE INDEX IF NOT EXISTS idx_trigger_definitions_owner_device ON trigger_definitions(owner_id, device_id)",
    "CREATE INDEX IF NOT EXISTS idx_trigger_definitions_enabled_next_fire ON trigger_definitions(enabled, next_fire_at_ms)",
    "CREATE INDEX IF NOT EXISTS idx_trigger_events_owner_occurred ON trigger_events(owner_id, occurred_at_ms)",
    "CREATE UNIQUE INDEX IF NOT EXISTS uniq_trigger_runs_occurrence_key ON trigger_runs(occurrence_key)",
    "CREATE INDEX IF NOT EXISTS idx_trigger_runs_trigger ON trigger_runs(trigger_id, created_at_ms)",
    "CREATE INDEX IF NOT EXISTS idx_trigger_runs_status_claimed ON trigger_runs(status, claimed_at_ms)",
    "CREATE INDEX IF NOT EXISTS idx_trigger_delivery_events_owner_device_event ON trigger_delivery_events(owner_id, device_id, event_id)",
];

/// v2 步：四个 `ALTER TABLE ADD COLUMN`（`route_path` 对应 Java 的试错
/// ALTER；metadata 三列对应 `addColumnIfNotExists`×3——版本门控后无需
/// 预检，重复列即整步失败回滚）+ 3 个依赖新列的 partial 索引。
const V2_STATEMENTS: &[&str] = &[
    "ALTER TABLE trigger_runs ADD COLUMN route_path TEXT",
    "ALTER TABLE trigger_definitions ADD COLUMN automation_key TEXT",
    "ALTER TABLE trigger_definitions ADD COLUMN candidate_id TEXT",
    "ALTER TABLE trigger_definitions ADD COLUMN idempotency_key TEXT",
    "CREATE UNIQUE INDEX IF NOT EXISTS uniq_trigger_definitions_automation_key_enabled ON trigger_definitions(owner_id, device_id, automation_key) WHERE automation_key IS NOT NULL AND enabled = 1",
    "CREATE UNIQUE INDEX IF NOT EXISTS idx_trigger_definitions_idempotency_key ON trigger_definitions(owner_id, device_id, idempotency_key) WHERE idempotency_key IS NOT NULL",
    "CREATE INDEX IF NOT EXISTS idx_trigger_definitions_candidate_id ON trigger_definitions(owner_id, device_id, candidate_id) WHERE candidate_id IS NOT NULL",
];

/// 顺序迁移链：步 N 把 `user_version == N-1` 的库推进到 N。
const MIGRATIONS: &[(i64, &[&str])] = &[(1, V1_STATEMENTS), (2, V2_STATEMENTS)];

/// Java `configurePragmas()`：busy_timeout / WAL / foreign_keys。
pub(super) fn configure_pragmas(conn: &Connection) -> Result<(), TriggerStoreError> {
    conn.execute_batch(
        "PRAGMA busy_timeout = 5000;
         PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;",
    )
    .map_err(|err| backend("failed to configure SQLite pragmas", err))
}

/// 当前库版本（`PRAGMA user_version`；Java `schemaVersion()` 的读取面）。
pub(super) fn user_version(conn: &Connection) -> Result<i64, TriggerStoreError> {
    conn.query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|err| backend("failed to read schema version", err))
}

/// Java `migrate()`：顺序应用未走的迁移步（见模块文档的链结构与事务
/// 语义）。迁移到当前版本之上（来自未来的库）不回滚、不报错，与 Java
/// `MAX(version)` 只增不减的口径一致。
pub(super) fn migrate(conn: &Connection) -> Result<(), TriggerStoreError> {
    let mut current = user_version(conn)?;
    for &(version, statements) in MIGRATIONS {
        if current >= version {
            continue;
        }
        let tx = conn
            .unchecked_transaction()
            .map_err(|err| backend("failed to begin schema migration", err))?;
        for statement in statements {
            tx.execute_batch(statement).map_err(|err| {
                backend(
                    &format!("failed to apply schema migration to version {version}"),
                    err,
                )
            })?;
        }
        // 版本号只接受常量表驱动值，format! 无注入面。
        tx.execute_batch(&format!("PRAGMA user_version = {version};"))
            .map_err(|err| backend(&format!("failed to record schema version {version}"), err))?;
        tx.commit().map_err(|err| {
            backend(
                &format!("failed to commit schema migration to version {version}"),
                err,
            )
        })?;
        current = version;
    }
    Ok(())
}

fn backend(context: &str, err: rusqlite::Error) -> TriggerStoreError {
    TriggerStoreError::Backend(format!("{context}: {err}"))
}

#[cfg(all(test, feature = "awareness-sqlite"))]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn migrated_connection() -> Connection {
        let conn = Connection::open_in_memory().expect("open in-memory db");
        configure_pragmas(&conn).expect("configure pragmas");
        migrate(&conn).expect("migrate fresh db");
        conn
    }

    fn table_names(conn: &Connection) -> HashSet<String> {
        let mut names = HashSet::new();
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table'")
            .expect("prepare");
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .expect("query");
        for name in rows {
            names.insert(name.expect("row"));
        }
        names
    }

    fn index_names(conn: &Connection) -> HashSet<String> {
        let mut names = HashSet::new();
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='index'")
            .expect("prepare");
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .expect("query");
        for name in rows {
            names.insert(name.expect("row"));
        }
        names
    }

    fn column_names(conn: &Connection, table: &str) -> HashSet<String> {
        let mut names = HashSet::new();
        let mut stmt = conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .expect("prepare");
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .expect("query");
        for name in rows {
            names.insert(name.expect("row"));
        }
        names
    }

    // Java `migrationCreatesVersionedTablesAndIndexes`（SqliteTriggerStoreTest）
    // 与 `schemaVersionIs2AfterMigration`（MetadataTest）的 schema 面。
    #[test]
    fn fresh_database_migrates_to_version_2() {
        let conn = migrated_connection();
        assert_eq!(user_version(&conn).expect("read version"), SCHEMA_VERSION);

        let tables = table_names(&conn);
        for table in [
            "trigger_definitions",
            "trigger_events",
            "trigger_event_dedup",
            "trigger_runs",
            "trigger_delivery_events",
        ] {
            assert!(tables.contains(table), "missing table {table}");
        }

        let indexes = index_names(&conn);
        for index in [
            "idx_trigger_definitions_owner_device",
            "idx_trigger_definitions_enabled_next_fire",
            "idx_trigger_events_owner_occurred",
            "uniq_trigger_runs_occurrence_key",
            "idx_trigger_runs_trigger",
            "idx_trigger_runs_status_claimed",
            "idx_trigger_delivery_events_owner_device_event",
            "uniq_trigger_definitions_automation_key_enabled",
            "idx_trigger_definitions_idempotency_key",
            "idx_trigger_definitions_candidate_id",
        ] {
            assert!(indexes.contains(index), "missing index {index}");
        }

        let definitions = column_names(&conn, "trigger_definitions");
        for column in ["automation_key", "candidate_id", "idempotency_key"] {
            assert!(definitions.contains(column), "missing column {column}");
        }
        let runs = column_names(&conn, "trigger_runs");
        assert!(runs.contains("route_path"), "missing column route_path");
    }

    #[test]
    fn migration_is_idempotent() {
        let conn = migrated_connection();
        // 二次迁移：v2 库走空链，无 ALTER 可撞（Java 靠 IF NOT EXISTS +
        // 试错吞异常达到同一效果）。
        migrate(&conn).expect("re-migrate is a no-op at head version");
        assert_eq!(user_version(&conn).expect("read version"), SCHEMA_VERSION);
    }

    // Java `v1DatabaseAutoMigratesToV2`（MetadataTest）的 schema 面：v1 库
    // 走步 2 补列。store 层的数据 roundtrip 断言属 T11。
    #[test]
    fn v1_database_upgrades_to_v2() {
        let conn = Connection::open_in_memory().expect("open in-memory db");
        for statement in MIGRATIONS[0].1 {
            conn.execute_batch(statement).expect("build v1 schema");
        }
        conn.execute_batch("PRAGMA user_version = 1;")
            .expect("stamp v1");
        assert_eq!(user_version(&conn).expect("read version"), 1);
        assert!(!column_names(&conn, "trigger_definitions").contains("automation_key"));

        migrate(&conn).expect("upgrade v1 to v2");

        assert_eq!(user_version(&conn).expect("read version"), SCHEMA_VERSION);
        let definitions = column_names(&conn, "trigger_definitions");
        for column in ["automation_key", "candidate_id", "idempotency_key"] {
            assert!(definitions.contains(column), "missing column {column}");
        }
        assert!(column_names(&conn, "trigger_runs").contains("route_path"));
        let indexes = index_names(&conn);
        for index in [
            "uniq_trigger_definitions_automation_key_enabled",
            "idx_trigger_definitions_idempotency_key",
            "idx_trigger_definitions_candidate_id",
        ] {
            assert!(indexes.contains(index), "missing index {index}");
        }
    }

    // Rust 独有防线：步 2 半途失败（模拟列已被手动加过的库）→ 整步回滚，
    // user_version 停在 1，不留半迁移状态（模块文档的事务语义）。
    #[test]
    fn failed_migration_step_rolls_back_atomically() {
        let conn = Connection::open_in_memory().expect("open in-memory db");
        for statement in MIGRATIONS[0].1 {
            conn.execute_batch(statement).expect("build v1 schema");
        }
        conn.execute_batch("ALTER TABLE trigger_runs ADD COLUMN route_path TEXT;")
            .expect("tamper: pre-add route_path");
        conn.execute_batch("PRAGMA user_version = 1;")
            .expect("stamp v1");

        let err = migrate(&conn).expect_err("duplicate column must fail the step");
        assert!(err.to_string().contains("duplicate column"), "got: {err}");
        assert_eq!(user_version(&conn).expect("read version"), 1);
        // v2 其余列未落（整步回滚，而非只撞停在第一个 ALTER）。
        assert!(!column_names(&conn, "trigger_definitions").contains("automation_key"));
        let indexes = index_names(&conn);
        assert!(!indexes.contains("idx_trigger_definitions_candidate_id"));
    }
}
