//! `SqlMessageStore` — the port of
//! `openjiuwen/core/memory/manage/mem_model/sql_message_store.py`.
//!
//! The SQL-backed [`BaseMessageStore`] (face 6): the conversation log the
//! engine writes before extracting memory from it. It sits on
//! [`SqlDbStore`](super::sql_db_store::SqlDbStore) for the CRUD and on
//! [`AesStorageCodec`] for the `content` column, and it is the only caller of
//! [`MemoryMetaManager`](super::memory_meta_manager::MemoryMetaManager) — the
//! `migration/` piece this batch keeps (D11, plan §7.8).
//!
//! # Divergences (documented)
//!
//! 1. **The crypto key is a `Vec<u8>`, and the codec is built here.** Upstream
//!    takes `crypto_key: Optional[bytes]` and constructs
//!    `AesStorageCodec(crypto_key)` in `__init__` (`:41`); the port does the
//!    same, and an empty key is the codec's passthrough (codec divergence 2).
//! 2. **`hashlib.sha256` becomes FNV-1a-64** — the same substitution
//!    [`DataIdManager`](super::data_id_manager::DataIdManager) records
//!    (`data_id_manager.rs` divergence 2). An id is minted and compared for
//!    equality, never verified against a Python-produced value, so the id keeps
//!    its shape (`msg_{16 hex}_{millis}`) and its determinism in
//!    (content, timestamp) without pulling in a digest dependency.
//! 3. **The hash input is the port's rendering of the two parts.** Upstream
//!    hashes `f"{json.dumps(message.content, ensure_ascii=False)}{timestamp}"`;
//!    here the content is `serde_json`'s compact rendering of the same value and
//!    the timestamp is rendered the way [`format_timestamp`] stores it —
//!    deterministic, but not byte-identical to upstream's (divergence 2 already
//!    makes the digest differ).
//! 4. **`timestamp` is stored as fixed-width RFC 3339 text** (`…T12:34:56.789012+00:00`,
//!    microsecond precision, always `+00:00`). Upstream puts a `datetime` into
//!    the `VARCHAR(32)` column and lets the driver pick the string. A fixed
//!    width is what makes `ORDER BY timestamp` chronological — Python's
//!    `str(datetime)` drops the fractional part when it is zero, so upstream's
//!    text ordering has a hole the port does not reproduce. Sub-microsecond
//!    precision is dropped.
//! 5. **The missing-row error carries `memory_type` / `error_msg`.** Upstream
//!    passes `reason=f"Message with id {id} not found"` (`:116-118`), but the
//!    `MEMORY_GET_MEMORY_EXECUTION_ERROR` template has no `reason` slot, so it
//!    renders `memory_type` and `error_msg` as `<missing:…>`. The port fills the
//!    two slots the template has, as
//!    [`sql_db_store::execution_error`](super::sql_db_store) does.
//! 6. **Rust has no default arguments.** `table_name` is set with
//!    [`SqlMessageStore::with_table_name`] (`DEFAULT_TABLE_NAME` otherwise), and
//!    `get_messages`'s two order arguments are `Option<&str>` per face 6
//!    divergence 4.
//! 7. **A column absent from a row reads as `""`.** Upstream indexes the dict
//!    directly and would raise `KeyError`; every column is written by this
//!    store, so the two cannot differ in practice.
//! 8. **An unparseable stored timestamp is an error**, where pydantic would
//!    raise a `ValidationError` building `MessageMetadata` — the same outcome
//!    through the port's error channel.
//! 9. **`write` returning `false` does not stop `add_message`.** Upstream
//!    ignores the result and returns the id anyway (`:78-80`); the port keeps
//!    that, so a duplicate id silently keeps the stored row.

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::Value;

use super::memory_meta_manager::MemoryMetaManager;
use super::sql_db_store::{DbCondition, SqlDbStore};
use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::memory::long_term::codec::aes_storage_codec::AesStorageCodec;
use crate::models::message::BaseMessage;
use crate::store::db::{DbRow, DbValue};
use crate::store::index::StorageCodec;
use crate::store::message::{BaseMessageStore, MessageAdd, MessageFilter, MessageMetadata};

/// `DEFAULT_TABLE_NAME` (`sql_message_store.py:18`).
pub const DEFAULT_TABLE_NAME: &str = "user_message";
/// `COUNT_QUERY_LIMIT` (`:19`) — the page `count_messages` reads to size a
/// result, rather than a `COUNT(*)`.
pub const COUNT_QUERY_LIMIT: i64 = 1_000_000;

/// `MEMORY_GET_MEMORY_EXECUTION_ERROR` with `memory_type="message"`
/// (divergence 5).
fn execution_error(error_msg: impl Into<String>) -> BaseError {
    let error_msg = error_msg.into();
    StatusCodeTemplate::new(StatusCode::MemoryGetMemoryExecutionError)
        .with("memory_type", Value::from("message"))
        .with("error_msg", Value::from(error_msg.clone()))
        .build(format!("memory manager operation failed: {error_msg}"))
}

/// The `timestamp` column's text form (divergence 4).
fn format_timestamp(timestamp: DateTime<Utc>) -> String {
    timestamp.to_rfc3339_opts(SecondsFormat::Micros, false)
}

/// The inverse of [`format_timestamp`]; a value this store did not write is an
/// error (divergence 8).
fn parse_timestamp(text: &str) -> Result<DateTime<Utc>, BaseError> {
    DateTime::parse_from_rfc3339(text)
        .map(|parsed| parsed.with_timezone(&Utc))
        .map_err(|error| {
            execution_error(format!("stored timestamp '{text}' is not valid: {error}"))
        })
}

/// Python `SqlMessageStore` (`sql_message_store.py:22`).
pub struct SqlMessageStore {
    /// `self.sql_db_store` (`:39`) — the injected SQL handle.
    sql_db_store: Arc<SqlDbStore>,
    /// `self.table_name` (`:40`).
    table_name: String,
    /// `self._codec` (`:41`).
    codec: AesStorageCodec,
}

impl SqlMessageStore {
    /// `SqlMessageStore(crypto_key, sql_db_store, table_name)` (`:26-41`) —
    /// the handle is injected, the key is the codec's, and the table takes
    /// `DEFAULT_TABLE_NAME` (divergence 6).
    pub fn new(sql_db_store: Arc<SqlDbStore>, crypto_key: Vec<u8>) -> Self {
        Self {
            sql_db_store,
            table_name: DEFAULT_TABLE_NAME.to_string(),
            codec: AesStorageCodec::new(crypto_key),
        }
    }

    /// The `table_name` constructor argument (divergence 6).
    pub fn with_table_name(mut self, table_name: impl Into<String>) -> Self {
        self.table_name = table_name.into();
        self
    }

    /// The table this store writes (`self.table_name`).
    pub fn table_name(&self) -> &str {
        &self.table_name
    }

    /// `_generate_message_id` (`:43-46`) — `msg_{hash[:16]}_{millis}`
    /// (divergences 2, 3).
    fn generate_message_id(&self, message: &BaseMessage, timestamp: DateTime<Utc>) -> String {
        // `json.dumps(message.content, ensure_ascii=False)` (`:44`).
        let content =
            serde_json::to_string(&message.content).unwrap_or_else(|_| message.content_str());
        let digest = fnv1a_64(format!("{content}{}", format_timestamp(timestamp)).as_bytes());
        format!("msg_{:016x}_{}", digest, timestamp.timestamp_millis())
    }

    /// The `BaseMessage` + `MessageMetadata` pair both reads build (`:122-138`,
    /// `:177-193`).
    fn row_to_message(&self, row: &DbRow) -> Result<(BaseMessage, MessageMetadata), BaseError> {
        // `self._codec.decode(message_data['content'])` (`:122`).
        let content = self
            .codec
            .decode(row.get_text("content").unwrap_or_default())?;
        let message_id = text_or_empty(row, "message_id");
        let user_id = text_or_empty(row, "user_id");
        let scope_id = text_or_empty(row, "scope_id");
        let session_id = text_or_empty(row, "session_id");
        let timestamp = parse_timestamp(&text_or_required(row, "timestamp")?)?;
        let message_type = text_or_empty(row, "role");

        let message = BaseMessage {
            role: message_type.clone(),
            content: Value::String(content),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        };
        let metadata = MessageMetadata {
            message_id,
            user_id,
            scope_id,
            session_id,
            timestamp,
            message_type,
        };
        Ok((message, metadata))
    }
}

/// FNV-1a, 64-bit — the deterministic stand-in for `hashlib.sha256`
/// (divergence 2), matching `data_id_manager.rs`'s substitution.
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// A row's text column, `""` when it is absent or `NULL` (divergence 7).
fn text_or_empty(row: &DbRow, column: &str) -> String {
    row.get_text(column).unwrap_or_default().to_string()
}

/// A row's text column that must be there — the one `parse_timestamp` needs
/// (divergence 8).
fn text_or_required(row: &DbRow, column: &str) -> Result<String, BaseError> {
    row.get_text(column)
        .map(str::to_string)
        .ok_or_else(|| execution_error(format!("column '{column}' is missing from the row")))
}

#[async_trait]
impl BaseMessageStore for SqlMessageStore {
    /// `add_message` (`:48-80`) — stores one message, answering its id.
    async fn add_message(&self, message_add: &MessageAdd) -> Result<String, BaseError> {
        // `message_add.get('timestamp') or datetime.now(timezone.utc)` (`:62`).
        let timestamp = message_add.timestamp.unwrap_or_else(Utc::now);
        let message_id = self.generate_message_id(&message_add.message, timestamp);

        // `self._codec.encode(message.content)` (`:66`).
        let content = self.codec.encode(&message_add.message.content_str())?;

        let data = BTreeMap::from([
            ("message_id".to_string(), DbValue::from(message_id.clone())),
            (
                "user_id".to_string(),
                DbValue::from(message_add.user_id.clone()),
            ),
            (
                "session_id".to_string(),
                DbValue::from(message_add.session_id.clone().unwrap_or_default()),
            ),
            (
                "scope_id".to_string(),
                DbValue::from(message_add.scope_id.clone()),
            ),
            (
                "role".to_string(),
                DbValue::from(message_add.message.role.clone()),
            ),
            ("content".to_string(), DbValue::from(content)),
            (
                "timestamp".to_string(),
                DbValue::from(format_timestamp(timestamp)),
            ),
        ]);

        // The write's verdict is discarded upstream (`:78-80`, divergence 9).
        self.sql_db_store.write(&self.table_name, &data).await;

        Ok(message_id)
    }

    /// `add_messages` (`:82-97`) — one `add_message` per entry, in order.
    async fn add_messages(&self, message_adds: &[MessageAdd]) -> Result<Vec<String>, BaseError> {
        let mut message_ids = Vec::with_capacity(message_adds.len());
        for message_add in message_adds {
            message_ids.push(self.add_message(message_add).await?);
        }
        Ok(message_ids)
    }

    /// `get_message_by_id` (`:99-138`) — one message and its metadata; an
    /// unknown id is an error (divergence 5).
    async fn get_message_by_id(
        &self,
        message_id: &str,
    ) -> Result<(BaseMessage, MessageMetadata), BaseError> {
        // `filters = {'message_id': [message_id]}` (`:112`) — an `IN` over one
        // value, which is `condition_get`'s shape.
        let conditions =
            BTreeMap::from([("message_id".to_string(), vec![DbValue::from(message_id)])]);
        let messages = self
            .sql_db_store
            .condition_get(&self.table_name, &conditions, None)
            .await;

        // `if not messages: raise …` (`:115-118`).
        let row = messages
            .unwrap_or_default()
            .into_iter()
            .next()
            .ok_or_else(|| execution_error(format!("Message with id {message_id} not found")))?;

        self.row_to_message(&row)
    }

    /// `get_messages` (`:140-195`).
    async fn get_messages(
        &self,
        filter: &MessageFilter,
        limit: i64,
        order_by: Option<&str>,
        order_direction: Option<&str>,
    ) -> Result<Vec<(BaseMessage, MessageMetadata)>, BaseError> {
        let filters = self.get_filters(filter);

        let order_by = order_by.unwrap_or("timestamp");
        let direction = order_direction.unwrap_or("desc").to_uppercase();
        let messages = self
            .sql_db_store
            .get_with_sort(&self.table_name, &filters, order_by, &direction, limit)
            .await;

        messages
            .iter()
            .map(|row| self.row_to_message(row))
            .collect::<Result<Vec<_>, _>>()
    }

    /// `update_message` (`:197-213`) — rewrites `content` for one id.
    async fn update_message(&self, message_id: &str, content: &str) -> Result<bool, BaseError> {
        // `self._codec.encode(content)` (`:208`).
        let encrypted = self.codec.encode(content)?;

        let conditions = BTreeMap::from([(
            "message_id".to_string(),
            DbCondition::Scalar(DbValue::from(message_id)),
        )]);
        let data = BTreeMap::from([("content".to_string(), DbValue::from(encrypted))]);

        Ok(self
            .sql_db_store
            .update(&self.table_name, &conditions, &data)
            .await)
    }

    /// `delete_message_by_id` (`:215-226`) — `false` when the id is unknown.
    async fn delete_message_by_id(&self, message_id: &str) -> Result<bool, BaseError> {
        let conditions = BTreeMap::from([(
            "message_id".to_string(),
            DbCondition::Scalar(DbValue::from(message_id)),
        )]);
        Ok(self
            .sql_db_store
            .delete(&self.table_name, &conditions)
            .await)
    }

    /// `delete_messages` (`:228-250`) — the rows removed, counted before the
    /// delete.
    async fn delete_messages(&self, filter: &MessageFilter) -> Result<usize, BaseError> {
        let conditions: BTreeMap<String, DbCondition> = self
            .filter_conditions(filter)
            .into_iter()
            .map(|(column, value)| (column, DbCondition::Scalar(value)))
            .collect();

        let count = self.count_messages(filter).await?;
        self.sql_db_store
            .delete(&self.table_name, &conditions)
            .await;

        Ok(count)
    }

    /// `count_messages` (`:252-278`) — the size of a `COUNT_QUERY_LIMIT` page,
    /// not a `COUNT(*)`.
    async fn count_messages(&self, filter: &MessageFilter) -> Result<usize, BaseError> {
        let filters = self.filter_conditions(filter);
        let messages = self
            .sql_db_store
            .get_with_sort(
                &self.table_name,
                &filters,
                "timestamp",
                "ASC",
                COUNT_QUERY_LIMIT,
            )
            .await;
        Ok(messages.len())
    }

    /// `get_schema_version` (`:280-293`).
    async fn get_schema_version(&self) -> Result<Option<i64>, BaseError> {
        let meta_manager = MemoryMetaManager::new(Arc::clone(&self.sql_db_store));
        let result = meta_manager.get_by_table_name(&self.table_name).await?;

        let Some(rows) = result else {
            return Ok(None);
        };
        let Some(version_str) = rows.first().and_then(|row| row.get_text("schema_version")) else {
            return Ok(None);
        };
        if version_str.is_empty() {
            return Ok(None);
        }

        // `int(version_str)` (`:292`) — a non-numeric version raises.
        version_str.parse::<i64>().map(Some).map_err(|error| {
            execution_error(format!(
                "stored schema version '{version_str}' is not an int: {error}"
            ))
        })
    }

    /// `set_schema_version` (`:295-303`) — `str(version)`.
    async fn set_schema_version(&self, version: i64) -> Result<(), BaseError> {
        let meta_manager = MemoryMetaManager::new(Arc::clone(&self.sql_db_store));
        meta_manager
            .add(&self.table_name, &version.to_string())
            .await
    }
}

impl SqlMessageStore {
    /// The truthiness filter `delete_messages` and `count_messages` share
    /// (`:239-244`, `:263-268`) — all three keys are dropped when empty.
    fn filter_conditions(&self, filter: &MessageFilter) -> BTreeMap<String, DbValue> {
        let mut filters = BTreeMap::new();
        for (column, value) in [
            ("user_id", filter.user_id.as_ref()),
            ("scope_id", filter.scope_id.as_ref()),
            ("session_id", filter.session_id.as_ref()),
        ] {
            if let Some(value) = value.filter(|value| !value.is_empty()) {
                filters.insert(column.to_string(), DbValue::from(value.clone()));
            }
        }
        filters
    }

    /// `get_messages`'s filter (`:159-165`) — `user_id` and `scope_id` by
    /// truthiness, `session_id` by `is not None`, which is why an empty
    /// `session_id` still filters here.
    fn get_filters(&self, filter: &MessageFilter) -> BTreeMap<String, DbValue> {
        let mut filters = BTreeMap::new();
        for (column, value) in [
            ("user_id", filter.user_id.as_ref()),
            ("scope_id", filter.scope_id.as_ref()),
        ] {
            if let Some(value) = value.filter(|value| !value.is_empty()) {
                filters.insert(column.to_string(), DbValue::from(value.clone()));
            }
        }
        if let Some(session_id) = filter.session_id.as_ref() {
            filters.insert("session_id".to_string(), DbValue::from(session_id.clone()));
        }
        filters
    }
}

// 本模块用例直接构造 sqlite 后端（`SqliteKVStore` / `SqliteDbStore`）⇒ 随
// `store-sqlite` 刀出图（§4.4）：关刀时该后端类型不存在，本模块无编译单元。
#[cfg(all(test, feature = "store-sqlite"))]
mod tests {
    use super::*;
    use crate::memory::long_term::manage::mem_model::db_model::create_tables;
    use crate::store::testing::SqliteDbStore;
    use chrono::TimeZone;

    /// The key `AesStorageCodec` accepts (`AES_KEY_LENGTH` bytes).
    fn key() -> Vec<u8> {
        vec![0x42u8; crate::common::security::AES_KEY_LENGTH]
    }

    /// A store plus the SQL handle under it, so a test can look at the stored
    /// row directly.
    async fn store_with(key: Vec<u8>) -> (SqlMessageStore, Arc<SqlDbStore>) {
        let db_store = SqliteDbStore::new();
        create_tables(&db_store).await.expect("create tables");
        let sql_db = Arc::new(SqlDbStore::new(Arc::new(db_store)));
        (SqlMessageStore::new(Arc::clone(&sql_db), key), sql_db)
    }

    async fn store() -> SqlMessageStore {
        store_with(Vec::new()).await.0
    }

    fn at(second: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, second).unwrap()
    }

    fn message(role: &str, content: &str) -> BaseMessage {
        BaseMessage {
            role: role.to_string(),
            content: Value::String(content.to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    fn add(role: &str, content: &str, second: u32) -> MessageAdd {
        MessageAdd {
            message: message(role, content),
            user_id: "user1".to_string(),
            scope_id: "scope1".to_string(),
            session_id: Some("session1".to_string()),
            timestamp: Some(at(second)),
        }
    }

    fn session1() -> MessageFilter {
        MessageFilter {
            user_id: Some("user1".to_string()),
            scope_id: Some("scope1".to_string()),
            session_id: Some("session1".to_string()),
        }
    }

    #[tokio::test]
    async fn add_message_mints_a_msg_prefixed_id() {
        // `test_message_store.py:71-81`.
        let store = store().await;
        let id = store
            .add_message(&add("user", "Hello, world!", 1))
            .await
            .expect("add");
        assert!(id.starts_with("msg_"), "id was {id}");
        assert_eq!(
            id.len(),
            4 + 16 + 1 + 13,
            "msg_, 16 hex, _, 13-digit millis"
        );
    }

    #[tokio::test]
    async fn add_messages_answers_one_id_per_message() {
        // `test_message_store.py:84-104` — the three roles.
        let store = store().await;
        let ids = store
            .add_messages(&[
                add("user", "Hello", 1),
                add("assistant", "Hi there!", 2),
                add("system", "System prompt", 3),
            ])
            .await
            .expect("add_messages");

        assert_eq!(ids.len(), 3);
        for id in ids {
            assert!(id.starts_with("msg_"));
        }
    }

    #[tokio::test]
    async fn the_same_content_and_timestamp_mint_the_same_id() {
        // `:43-46` — the id is a pure function of the two (divergence 2 keeps
        // the substitution but not the determinism).
        let store = store().await;
        assert_eq!(
            store.generate_message_id(&message("user", "same"), at(1)),
            store.generate_message_id(&message("user", "same"), at(1))
        );
        assert_ne!(
            store.generate_message_id(&message("user", "same"), at(1)),
            store.generate_message_id(&message("user", "same"), at(2))
        );
    }

    #[tokio::test]
    async fn get_message_by_id_round_trips_the_row() {
        // `test_message_store.py:107-124`.
        let store = store().await;
        let id = store
            .add_message(&add("user", "Test message", 1))
            .await
            .expect("add");

        let (message, metadata) = store.get_message_by_id(&id).await.expect("get");
        assert_eq!(message.content, Value::String("Test message".to_string()));
        assert_eq!(message.role, "user");
        assert_eq!(metadata.message_id, id);
        assert_eq!(metadata.user_id, "user1");
        assert_eq!(metadata.scope_id, "scope1");
        assert_eq!(metadata.session_id, "session1");
        assert_eq!(metadata.message_type, "user");
        assert_eq!(
            metadata.timestamp,
            at(1),
            "the timestamp round-trips (divergence 4)"
        );
    }

    #[tokio::test]
    async fn get_messages_reads_a_page_oldest_first() {
        // `test_message_store.py:127-152`.
        let store = store().await;
        store
            .add_messages(&[
                add("user", "Message 1", 1),
                add("assistant", "Response 1", 2),
                add("user", "Message 2", 3),
                add("assistant", "Response 2", 4),
            ])
            .await
            .expect("add");

        let messages = store
            .get_messages(&session1(), 10, None, Some("asc"))
            .await
            .expect("get_messages");
        let contents: Vec<Value> = messages
            .iter()
            .map(|(message, _)| message.content.clone())
            .collect();
        assert_eq!(
            contents,
            vec![
                Value::String("Message 1".to_string()),
                Value::String("Response 1".to_string()),
                Value::String("Message 2".to_string()),
                Value::String("Response 2".to_string()),
            ]
        );

        // ... and the default direction is descending (`:145`).
        let newest = store
            .get_messages(&session1(), 1, None, None)
            .await
            .expect("get_messages");
        assert_eq!(newest[0].0.content, Value::String("Response 2".to_string()));
    }

    #[tokio::test]
    async fn update_message_rewrites_the_content() {
        // `test_message_store.py:155-170`.
        let store = store().await;
        let id = store
            .add_message(&add("user", "Original content", 1))
            .await
            .expect("add");

        assert!(
            store
                .update_message(&id, "Updated content")
                .await
                .expect("update")
        );

        let (message, _) = store.get_message_by_id(&id).await.expect("get");
        assert_eq!(
            message.content,
            Value::String("Updated content".to_string())
        );
    }

    #[tokio::test]
    async fn delete_message_by_id_removes_the_row() {
        // `test_message_store.py:173-191`.
        let store = store().await;
        let id = store
            .add_message(&add("user", "Message to delete", 1))
            .await
            .expect("add");

        assert!(store.delete_message_by_id(&id).await.expect("delete"));
        let error = store.get_message_by_id(&id).await.expect_err("gone");
        assert_eq!(error.code(), 158005);
    }

    #[tokio::test]
    async fn an_unknown_id_is_the_execution_error() {
        // `:115-118` — the `reason=` message becomes `memory_type`/`error_msg`
        // (divergence 5).
        let store = store().await;
        let error = store
            .get_message_by_id("msg_nope")
            .await
            .expect_err("missing");
        assert_eq!(error.code(), 158005);
        assert!(
            error
                .message()
                .contains("Message with id msg_nope not found"),
            "message was {}",
            error.message()
        );
    }

    #[tokio::test]
    async fn count_and_delete_messages_agree_on_the_filter() {
        // `:228-278` — the delete answers the pre-counted size.
        let store = store().await;
        store
            .add_messages(&[add("user", "one", 1), add("user", "two", 2), {
                let mut other = add("user", "other scope", 3);
                other.scope_id = "scope2".to_string();
                other
            }])
            .await
            .expect("add");

        assert_eq!(store.count_messages(&session1()).await.expect("count"), 2);
        assert_eq!(store.delete_messages(&session1()).await.expect("delete"), 2);
        assert_eq!(store.count_messages(&session1()).await.expect("count"), 0);

        // The other scope still holds its row.
        let other = MessageFilter {
            scope_id: Some("scope2".to_string()),
            ..MessageFilter::default()
        };
        assert_eq!(store.count_messages(&other).await.expect("count"), 1);
    }

    #[tokio::test]
    async fn an_empty_session_id_filters_a_read_but_not_a_delete() {
        // `:164` reads `session_id is not None`, while `:243` and `:267` read
        // its truthiness — the asymmetry the port keeps.
        let store = store().await;
        store
            .add_message(&add("user", "sess1", 1))
            .await
            .expect("add");
        let mut bare = add("user", "no session", 2);
        bare.session_id = Some(String::new());
        store.add_message(&bare).await.expect("add");

        let empty_session = MessageFilter {
            session_id: Some(String::new()),
            ..MessageFilter::default()
        };

        // The read filters on the empty string, so only the bare row matches.
        let read = store
            .get_messages(&empty_session, 10, None, None)
            .await
            .expect("get_messages");
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].0.content, Value::String("no session".to_string()));

        // The count and the delete drop it, so both see every row.
        assert_eq!(
            store.count_messages(&empty_session).await.expect("count"),
            2
        );
        assert_eq!(
            store.delete_messages(&empty_session).await.expect("delete"),
            2
        );
    }

    #[tokio::test]
    async fn the_schema_version_round_trips_through_memory_meta() {
        // `:280-303` — the one caller of `MemoryMetaManager` (D11).
        let store = store().await;
        assert_eq!(store.get_schema_version().await.expect("get"), None);

        store.set_schema_version(3).await.expect("set");
        assert_eq!(store.get_schema_version().await.expect("get"), Some(3));

        // `add` is guarded by `exist`, so re-setting the same value is a no-op
        // and a new value is a second row — `get` reads the first.
        store.set_schema_version(3).await.expect("set again");
        assert_eq!(store.get_schema_version().await.expect("get"), Some(3));
    }

    #[tokio::test]
    async fn the_codec_hides_the_content_at_rest() {
        // `:66` — `self._codec.encode(message.content)`; the column holds the
        // ciphertext, the read hands back the plaintext.
        let (store, sql_db) = store_with(key()).await;
        let id = store
            .add_message(&add("user", "secret text", 1))
            .await
            .expect("add");

        let row = sql_db
            .condition_get(
                DEFAULT_TABLE_NAME,
                &BTreeMap::from([("message_id".to_string(), vec![DbValue::from(id.as_str())])]),
                None,
            )
            .await
            .expect("condition_get")
            .into_iter()
            .next()
            .expect("row");
        let stored = row.get_text("content").expect("content");
        assert_ne!(
            stored, "secret text",
            "the column must not hold the plaintext"
        );
        assert!(
            stored.chars().all(|c| c.is_ascii_hexdigit()),
            "the codec's wire format is hex"
        );

        let (message, _) = store.get_message_by_id(&id).await.expect("get");
        assert_eq!(message.content, Value::String("secret text".to_string()));
    }

    #[tokio::test]
    async fn a_custom_table_name_moves_the_store() {
        // Divergence 6 — `table_name` is a constructor argument upstream.
        let (store, _) = store_with(Vec::new()).await;
        let store = store.with_table_name(DEFAULT_TABLE_NAME);
        assert_eq!(store.table_name(), "user_message");
    }
}
