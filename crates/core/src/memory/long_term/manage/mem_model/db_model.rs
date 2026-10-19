//! The SQL table model — the port of
//! `openjiuwen/core/memory/manage/mem_model/db_model.py`.
//!
//! Three tables, declared once and created together: `user_message` (the
//! conversation log [`super::message_manager::MessageManager`] writes),
//! `scope_user_mapping` (which users exist in a scope) and `memory_meta` (the
//! per-table schema version). [`create_tables`] is the engine's first act
//! against the database.
//!
//! # Divergences (documented)
//!
//! 1. **The tables are declared statically.** Upstream derives them from
//!    SQLAlchemy `declarative_base` classes (`:10-45`) and reflects a `Table`
//!    from the live database at every use. The port declares [`TableDef`]s as
//!    constants and renders its DDL from them — the same choice face 5
//!    (`storage/db_store.rs` divergence 2) records: the injected
//!    [`BaseDbStore`] has no reflection API because this module does not need
//!    one.
//! 2. **`create_all(checkfirst=True)` becomes `CREATE TABLE IF NOT EXISTS`**
//!    (`:83-91`) — the same guard, expressed in the statement rather than by
//!    inspecting the schema first.
//! 3. **The three tables are created in one transaction.** Upstream wraps the
//!    whole body in `async with db_store.get_async_engine().begin()` (`:64`),
//!    so a failure creates none of them; [`create_tables`] passes all three
//!    statements to [`BaseDbStore::transaction`].
//! 4. **The legacy-table cleanup is not mirrored.** Upstream inspects
//!    `user_message` and drops it when it still has the pre-release `group_id`
//!    column (`:71-77`). It cannot: without reflection (divergence 1) the port
//!    cannot see a column, and a database built by this port never has that
//!    column in the first place. A deployment migrating from that pre-release
//!    schema needs a one-off migration outside the port.
//! 5. **The schema-version insert is not ported (§7.8).** Upstream ends by
//!    inserting a `memory_meta` row per table, but only when
//!    `sql_registry.get_current_version(entity_key) > 0` (`:95-110`) — and
//!    `get_current_version` returns `0` for an entity registered by the deleted
//!    migration framework, so the branch can never run. `MEMORY_TABLES_CONFIG`'s
//!    `entity_key`s existed only to feed it, so this module carries the table
//!    list ([`MEMORY_TABLES`]) without them.
//! 6. **`memory_meta` is still created.** Nothing writes a row into it
//!    (divergence 5), but the table itself is kept — §7.8 keeps it, and
//!    `MemoryMetaManager` (D11, Y10) is its reader.
//! 7. **`String(n)` renders as `VARCHAR(n)`** — SQLAlchemy's spelling for
//!    SQLite. Lengths and nullability are upstream's, column for column.

use crate::common::exception::BaseError;
use crate::store::db::{BaseDbStore, DbStatement};

// ---- one column, one table ----

/// One column of a ported table (`Column(String(64), nullable=False, …)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColumnDef {
    /// The column name.
    pub name: &'static str,
    /// The SQL type, as SQLAlchemy renders it.
    pub sql_type: &'static str,
    /// `nullable=False`.
    pub not_null: bool,
    /// Part of the primary key.
    pub primary_key: bool,
}

/// One table (`__tablename__` + its mixin's columns).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableDef {
    /// The table name.
    pub name: &'static str,
    /// The columns, in declaration order.
    pub columns: &'static [ColumnDef],
}

impl TableDef {
    /// Whether this table declares a column called `name` — the port's stand-in
    /// for upstream's `t.c[col]` / `if col in t.c` (`sql_db_store.py:49`,
    /// `:72`, `:80`), which read the reflected `Table`.
    pub fn has_column(&self, name: &str) -> bool {
        self.columns.iter().any(|column| column.name == name)
    }

    /// The `CREATE TABLE IF NOT EXISTS` statement for this table
    /// (divergences 1, 2 and 7).
    pub fn create_table_sql(&self) -> String {
        let mut definitions: Vec<String> = self
            .columns
            .iter()
            .map(|column| {
                if column.not_null {
                    format!("{} {} NOT NULL", column.name, column.sql_type)
                } else {
                    format!("{} {}", column.name, column.sql_type)
                }
            })
            .collect();

        let primary_key: Vec<&str> = self
            .columns
            .iter()
            .filter(|column| column.primary_key)
            .map(|column| column.name)
            .collect();
        if !primary_key.is_empty() {
            definitions.push(format!("PRIMARY KEY ({})", primary_key.join(", ")));
        }

        format!(
            "CREATE TABLE IF NOT EXISTS {} ({})",
            self.name,
            definitions.join(", ")
        )
    }
}

/// One column definition (`Column(String(n), nullable=…, primary_key=…)`).
const fn column(
    name: &'static str,
    sql_type: &'static str,
    not_null: bool,
    primary_key: bool,
) -> ColumnDef {
    ColumnDef {
        name,
        sql_type,
        not_null,
        primary_key,
    }
}

// ---- the tables ----

/// `UserMessage` (`:36-37`) over `MessageMixin` (`:13-21`).
pub const USER_MESSAGE: TableDef = TableDef {
    name: "user_message",
    columns: &[
        column("message_id", "VARCHAR(64)", true, true),
        column("user_id", "VARCHAR(64)", true, false),
        column("scope_id", "VARCHAR(64)", true, false),
        column("content", "VARCHAR(4096)", true, false),
        column("session_id", "VARCHAR(64)", false, false),
        column("role", "VARCHAR(32)", false, false),
        column("timestamp", "VARCHAR(32)", false, false),
    ],
};

/// `ScopeUserMapping` (`:40-41`) over `ScopeUserMixin` (`:24-27`).
pub const SCOPE_USER_MAPPING: TableDef = TableDef {
    name: "scope_user_mapping",
    columns: &[
        column("user_id", "VARCHAR(64)", true, true),
        column("scope_id", "VARCHAR(64)", true, true),
    ],
};

/// `MemoryMeta` (`:44-45`) over `MemoryMetaMixin` (`:30-33`).
pub const MEMORY_META: TableDef = TableDef {
    name: "memory_meta",
    columns: &[
        column("table_name", "VARCHAR(64)", true, true),
        column("schema_version", "VARCHAR(64)", true, false),
    ],
};

/// Every table [`create_tables`] creates, in upstream's order
/// (`Base.metadata.create_all(tables=[MemoryMeta, UserMessage,
/// ScopeUserMapping])`, `:83-90`).
pub const MEMORY_TABLES: [&TableDef; 3] = [&MEMORY_META, &USER_MESSAGE, &SCOPE_USER_MAPPING];

// ---- create_tables (db_model.py:61-93) ----

/// The declared table called `name`, or `None` for a name this module does not
/// declare.
///
/// Where upstream reflects any table from the live database
/// (`sql_db_store.py:216-226`), the port knows only the three it declares; this
/// is the lookup the SQL layer uses to answer "does this column exist".
pub fn table_def(name: &str) -> Option<&'static TableDef> {
    MEMORY_TABLES
        .iter()
        .copied()
        .find(|table| table.name == name)
}

/// Python `create_tables` (`db_model.py:61`) — creates the three tables if
/// they are not there yet.
pub async fn create_tables(db_store: &dyn BaseDbStore) -> Result<(), BaseError> {
    let statements: Vec<DbStatement> = MEMORY_TABLES
        .iter()
        .map(|table| DbStatement::new(table.create_table_sql(), Vec::new()))
        .collect();

    db_store.transaction(&statements).await.map(|_| ())
}

// 本模块用例直接构造 sqlite 后端（`SqliteKVStore` / `SqliteDbStore`）⇒ 随
// `store-sqlite` 刀出图（§4.4）：关刀时该后端类型不存在，本模块无编译单元。
#[cfg(all(test, feature = "store-sqlite"))]
mod tests {
    use super::*;
    use crate::store::db::DbValue;
    use crate::store::testing::SqliteDbStore;

    #[test]
    fn the_message_table_matches_upstreams_mixin() {
        // `db_model.py:13-21` + `:36-37`.
        assert_eq!(
            USER_MESSAGE.create_table_sql(),
            "CREATE TABLE IF NOT EXISTS user_message (\
             message_id VARCHAR(64) NOT NULL, \
             user_id VARCHAR(64) NOT NULL, \
             scope_id VARCHAR(64) NOT NULL, \
             content VARCHAR(4096) NOT NULL, \
             session_id VARCHAR(64), \
             role VARCHAR(32), \
             timestamp VARCHAR(32), \
             PRIMARY KEY (message_id))"
        );
    }

    #[test]
    fn the_mapping_table_has_a_composite_primary_key() {
        // `db_model.py:24-27` + `:40-41` — both columns are `primary_key=True`.
        assert_eq!(
            SCOPE_USER_MAPPING.create_table_sql(),
            "CREATE TABLE IF NOT EXISTS scope_user_mapping (\
             user_id VARCHAR(64) NOT NULL, \
             scope_id VARCHAR(64) NOT NULL, \
             PRIMARY KEY (user_id, scope_id))"
        );
    }

    #[test]
    fn the_meta_table_matches_upstreams_mixin() {
        // `db_model.py:30-33` + `:44-45`.
        assert_eq!(
            MEMORY_META.create_table_sql(),
            "CREATE TABLE IF NOT EXISTS memory_meta (\
             table_name VARCHAR(64) NOT NULL, \
             schema_version VARCHAR(64) NOT NULL, \
             PRIMARY KEY (table_name))"
        );
    }

    #[test]
    fn every_table_is_in_the_create_list_once() {
        // `:83-90` — the three `create_all` targets, in upstream's order.
        let names: Vec<&str> = MEMORY_TABLES.iter().map(|table| table.name).collect();
        assert_eq!(
            names,
            vec!["memory_meta", "user_message", "scope_user_mapping"]
        );
    }

    #[tokio::test]
    async fn create_tables_builds_all_three_tables() {
        // Divergence 2 — the DDL runs against a real SQL engine, so the
        // statements are valid SQL and not just the expected strings.
        let store = SqliteDbStore::new();
        create_tables(&store).await.expect("create");

        let rows = store
            .query(
                "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name",
                &[],
            )
            .await
            .expect("sqlite_master")
            .iter()
            .map(|row| row.get_text("name").unwrap_or_default().to_string())
            .collect::<Vec<String>>();
        assert!(rows.contains(&"user_message".to_string()));
        assert!(rows.contains(&"scope_user_mapping".to_string()));
        assert!(rows.contains(&"memory_meta".to_string()));
    }

    #[tokio::test]
    async fn create_tables_is_idempotent() {
        // Divergence 2 — `checkfirst=True` on the second call.
        let store = SqliteDbStore::new();
        create_tables(&store).await.expect("first");
        create_tables(&store).await.expect("second");

        // A second `CREATE TABLE IF NOT EXISTS` for the same name is a no-op:
        // the table still has no rows and still takes an insert.
        store
            .execute(
                "INSERT INTO memory_meta (table_name, schema_version) VALUES (?, ?)",
                &[
                    DbValue::Text("user_message".to_string()),
                    DbValue::Text("1".to_string()),
                ],
            )
            .await
            .expect("insert");
        let rows = store
            .query("SELECT COUNT(*) AS n FROM memory_meta", &[])
            .await
            .expect("count");
        assert_eq!(rows[0].get("n").and_then(DbValue::as_integer), Some(1));
    }
}
