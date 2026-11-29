//! 宿主存储适配契约（host storage contract）——长期记忆引擎的"业务方接管数据库"模式。
//!
//! 背景（design：`docs/superpowers/specs/2026-11-13-memory-host-storage-adapter-design.md`）：
//! 默认模式（`with_sqlite_store`）由引擎在指定路径建库建表；宿主模式下
//! 调用方完全拥有表结构，引擎的所有持久化读写都经 [`HostMemoryStorage`]
//! 语义契约进入调用方数据库。本模块提供：
//!
//! - [`HostMemoryStorage`]：跨语言语义契约（initialize / read / commit）；
//! - [`HostKvStore`]：`BaseKVStore` → 语义契约的适配实现；
//! - [`HostMessageStore`]：`BaseMessageStore` → 语义契约的适配实现；
//! - [`with_host_storage`]：宿主模式引擎构造器（KV + 消息走适配器、
//!   向量索引复用 `SimpleMemoryIndex` + 进程内向量库、不建表、无 `db_store`）。
//!
//! 语义边界：契约只表达"键值 / 消息"业务语义，不含 SQL、表名或列名；
//! `commit` 是调用方事务边界（宿主应在自己的 SQLite 事务中执行整个批次）。
//! 写入为逐操作即时提交——与默认 SQLite 模式相同的分阶段行为
//! （消息先落库、LLM 抽取失败只影响记忆片段，2026-11-13 拍板）。

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::memory::long_term::LongTermMemory;
use crate::models::message::BaseMessage;
use crate::models::{Model, ModelClientConfig, ModelRequestConfig};
use crate::store::embedding::Embedding;
use crate::store::index::{BaseMemoryIndex, SimpleMemoryIndex};
use crate::store::kv::{BaseKVStore, KvStorePipeline, RedisValue, StoreError};
use crate::store::message::{BaseMessageStore, MessageAdd, MessageFilter, MessageMetadata};
use crate::store::vector::InMemoryVectorStore;

/// 契约版本。宿主适配器按此版本实现 `initialize`/`read`/`commit` 的 JSON 形状；
/// 不匹配时初始化必须明确报错（禁止静默错配）。
pub const HOST_STORAGE_CONTRACT_VERSION: u32 = 1;

// ---- 初始化 ----

/// `initialize` 的请求形状。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostStorageInitRequest {
    /// 契约版本，见 [`HOST_STORAGE_CONTRACT_VERSION`]。
    pub contract_version: u32,
    /// `false`：适配器只能校验已有结构，不得建表；`true`：适配器可按
    /// 宿主自己的规则建表或迁移。两种情况下引擎都不生成 DDL。
    pub allow_create_tables: bool,
}

// ---- 写批次（commit 的 JSON 形状）----

/// 一次 `commit` 批次里的一条 KV 写入。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostKvUpsert {
    pub key: String,
    /// UTF-8 文本载荷（记忆链路全部是字符串/字节形态的 JSON）。
    pub value: String,
}

/// 一条消息记录（与默认模式 `user_message` 行语义一致，但无表/列名含义）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostMessageRecord {
    pub message_id: String,
    pub user_id: String,
    pub scope_id: String,
    #[serde(default)]
    pub session_id: Option<String>,
    pub role: String,
    pub content: String,
    /// RFC 3339 时间戳（与默认模式的 `timestamp` 列一致）。
    pub timestamp: String,
}

/// 一条消息内容更新。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostMessageUpdate {
    pub message_id: String,
    pub content: String,
}

/// 一条消息删除过滤（各字段可空，空 = 不过滤，与 `MessageFilter` 同语义）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostMessageDeleteFilter {
    #[serde(default)]
    pub user_id: Option<String>,
    #[serde(default)]
    pub scope_id: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
}

/// `commit` 的批次形状。宿主应在一个事务中执行整个批次（全成或全败）。
/// 数组缺省为空；`schema_version` 仅 `set_schema_version` 使用。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HostStorageWriteBatch {
    #[serde(default)]
    pub kv_upserts: Vec<HostKvUpsert>,
    #[serde(default)]
    pub kv_deletes: Vec<String>,
    #[serde(default)]
    pub kv_delete_prefixes: Vec<String>,
    #[serde(default)]
    pub messages: Vec<HostMessageRecord>,
    #[serde(default)]
    pub message_updates: Vec<HostMessageUpdate>,
    #[serde(default)]
    pub message_deletes: Vec<String>,
    #[serde(default)]
    pub message_delete_filters: Vec<HostMessageDeleteFilter>,
    #[serde(default)]
    pub schema_version: Option<i64>,
}

// ---- 契约 ----

/// 宿主存储语义契约。实现方（JNI 桥 → Java 适配器，或测试替身）把
/// `read`/`commit` 映射到调用方自己的 SQLite 表。
///
/// 契约是**同步**的：`BaseKVStore` 是同步 trait，JNI 回调本身也是
/// 同步阻塞调用，实现方在当前线程完成一次数据库读写后返回。
///
/// `read` 的 `operation` 与载荷/响应形状（snake_case JSON）：
///
/// | operation | 载荷 | 响应 |
/// |---|---|---|
/// | `kv_get` | `{"key": "..."}` | `{"value": "..." \| null}` |
/// | `kv_mget` | `{"keys": ["..."]}` | `{"values": ["..." \| null, ...]}` |
/// | `kv_exists` | `{"key": "..."}` | `{"exists": true}` |
/// | `kv_get_by_prefix` | `{"prefix": "..."}` | `{"entries": [{"key": "...", "value": "..."}]}` |
/// | `kv_exclusive_set` | `{"key": "...", "value": "...", "expiry_secs": null}` | `{"set": true}` |
/// | `message_get_by_id` | `{"message_id": "..."}` | `{"message": HostMessageRecord \| null}` |
/// | `message_query` | `{"user_id": null, "scope_id": "...", "session_id": null, "limit": 10, "order_by": null, "order_direction": null}` | `{"messages": [HostMessageRecord]}` |
/// | `message_count` | `{"user_id": null, "scope_id": "...", "session_id": null}` | `{"count": 3}` |
/// | `message_schema_version` | `{}` | `{"schema_version": null}` |
pub trait HostMemoryStorage: Send + Sync {
    /// 校验宿主结构（`allow_create_tables=false` 时不得建表）。引擎构造时调用。
    fn initialize(&self, request: &HostStorageInitRequest) -> Result<(), BaseError>;

    /// 一次语义读取。
    fn read(&self, operation: &str, payload: &Value) -> Result<Value, BaseError>;

    /// 一次写入批次；宿主在自己的事务中全量提交或回滚。
    fn commit(&self, batch: &HostStorageWriteBatch) -> Result<(), BaseError>;
}

// ---- 错误辅助 ----

/// 适配器失败 → 记忆错误带（与 `errors.rs` 的执行错误同形态）。
fn host_error(op: &str, message: impl Into<String>) -> BaseError {
    StatusCodeTemplate::new(StatusCode::MemoryConnectStoreExecutionError)
        .with("store_type", Value::from("host storage"))
        .with(
            "error_msg",
            Value::from(format!("host storage {op}: {}", message.into())),
        )
        .build(format!("host storage {op} failed"))
}

/// `StoreError` → 适配器语义错误（KV trait 侧的桥）。`StoreError::operation`
/// 的 op 参数是 `&'static str`，调用侧全部传字面量。
fn store_error(op: &'static str, error: &StoreError) -> StoreError {
    StoreError::operation(op, error.to_string())
}

/// 响应 JSON 反序列化的统一错误。
fn bad_response(op: &str, reason: impl Into<String>) -> BaseError {
    host_error(op, format!("invalid adapter response: {}", reason.into()))
}

// ---- HostKvStore：BaseKVStore → 契约 ----

/// KV 语义适配：每个 `BaseKVStore` 操作映射为一次 `read` 或 `commit`。
///
/// 值的边界：记忆链路的 KV 载荷全部是字符串/字节形态（UTF-8 JSON），
/// `String`/`Bytes` 直接以 UTF-8 文本过桥；其余 `RedisValue` 标量形态
/// 在本模式没有生产调用方，写入按不支持拒绝（读出统一为 `String`）。
pub struct HostKvStore {
    storage: Arc<dyn HostMemoryStorage>,
}

impl HostKvStore {
    pub fn new(storage: Arc<dyn HostMemoryStorage>) -> Self {
        Self { storage }
    }

    /// `RedisValue` → 契约文本值。
    fn value_to_text(key: &str, value: &RedisValue) -> Result<String, StoreError> {
        match value {
            RedisValue::String(text) => Ok(text.clone()),
            RedisValue::Bytes(bytes) => Ok(String::from_utf8_lossy(bytes).into_owned()),
            RedisValue::Null => Ok(String::new()),
            other => Err(StoreError::operation(
                "set",
                format!("unsupported RedisValue kind for key '{key}': {other:?}"),
            )),
        }
    }
}

impl BaseKVStore for HostKvStore {
    fn set(&self, key: &str, value: &RedisValue) -> Result<(), StoreError> {
        let batch = HostStorageWriteBatch {
            kv_upserts: vec![HostKvUpsert {
                key: key.to_string(),
                value: Self::value_to_text(key, value)?,
            }],
            ..Default::default()
        };
        self.storage
            .commit(&batch)
            .map_err(|error| store_error("set", &StoreError::operation("commit", error.message())))
    }

    fn exclusive_set(
        &self,
        key: &str,
        value: &RedisValue,
        expiry_secs: Option<u64>,
    ) -> Result<bool, StoreError> {
        let payload = serde_json::json!({
            "key": key,
            "value": Self::value_to_text(key, value)?,
            "expiry_secs": expiry_secs,
        });
        let response = self
            .storage
            .read("kv_exclusive_set", &payload)
            .map_err(|error| {
                store_error(
                    "exclusive_set",
                    &StoreError::operation("read", error.message()),
                )
            })?;
        let set = response
            .get("set")
            .and_then(Value::as_bool)
            .ok_or_else(|| {
                store_error(
                    "exclusive_set",
                    &StoreError::operation("read", "missing 'set' boolean"),
                )
            })?;
        Ok(set)
    }

    fn get(&self, key: &str) -> Result<RedisValue, StoreError> {
        let payload = serde_json::json!({ "key": key });
        let response = self
            .storage
            .read("kv_get", &payload)
            .map_err(|error| store_error("get", &StoreError::operation("read", error.message())))?;
        match response.get("value") {
            None | Some(Value::Null) => Ok(RedisValue::Null),
            Some(Value::String(text)) => Ok(RedisValue::String(text.clone())),
            Some(other) => Err(store_error(
                "get",
                &StoreError::operation(
                    "read",
                    format!("non-string value for key '{key}': {other}"),
                ),
            )),
        }
    }

    fn is_exists(&self, key: &str) -> Result<bool, StoreError> {
        let payload = serde_json::json!({ "key": key });
        let response = self.storage.read("kv_exists", &payload).map_err(|error| {
            store_error("is_exists", &StoreError::operation("read", error.message()))
        })?;
        response
            .get("exists")
            .and_then(Value::as_bool)
            .ok_or_else(|| {
                store_error(
                    "is_exists",
                    &StoreError::operation("read", "missing 'exists' boolean"),
                )
            })
    }

    fn delete(&self, key: &str) -> Result<(), StoreError> {
        let batch = HostStorageWriteBatch {
            kv_deletes: vec![key.to_string()],
            ..Default::default()
        };
        self.storage.commit(&batch).map_err(|error| {
            store_error("delete", &StoreError::operation("commit", error.message()))
        })
    }

    fn get_by_prefix(&self, prefix: &str) -> Result<BTreeMap<String, RedisValue>, StoreError> {
        let payload = serde_json::json!({ "prefix": prefix });
        let response = self
            .storage
            .read("kv_get_by_prefix", &payload)
            .map_err(|error| {
                store_error(
                    "get_by_prefix",
                    &StoreError::operation("read", error.message()),
                )
            })?;
        let entries = response
            .get("entries")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                store_error(
                    "get_by_prefix",
                    &StoreError::operation("read", "missing 'entries' array"),
                )
            })?;
        let mut map = BTreeMap::new();
        for entry in entries {
            let key = entry.get("key").and_then(Value::as_str).ok_or_else(|| {
                store_error(
                    "get_by_prefix",
                    &StoreError::operation("read", "entry missing 'key'"),
                )
            })?;
            let value = entry.get("value").and_then(Value::as_str).ok_or_else(|| {
                store_error(
                    "get_by_prefix",
                    &StoreError::operation("read", "entry missing 'value'"),
                )
            })?;
            map.insert(key.to_string(), RedisValue::String(value.to_string()));
        }
        Ok(map)
    }

    fn delete_by_prefix(&self, prefix: &str, _batch_size: Option<u32>) -> Result<(), StoreError> {
        let batch = HostStorageWriteBatch {
            kv_delete_prefixes: vec![prefix.to_string()],
            ..Default::default()
        };
        self.storage.commit(&batch).map_err(|error| {
            store_error(
                "delete_by_prefix",
                &StoreError::operation("commit", error.message()),
            )
        })
    }

    fn mget(&self, keys: &[&str]) -> Result<Vec<RedisValue>, StoreError> {
        let payload = serde_json::json!({ "keys": keys });
        let response = self.storage.read("kv_mget", &payload).map_err(|error| {
            store_error("mget", &StoreError::operation("read", error.message()))
        })?;
        let values = response
            .get("values")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                store_error(
                    "mget",
                    &StoreError::operation("read", "missing 'values' array"),
                )
            })?;
        if values.len() != keys.len() {
            return Err(store_error(
                "mget",
                &StoreError::operation(
                    "read",
                    format!(
                        "values length {} != keys length {}",
                        values.len(),
                        keys.len()
                    ),
                ),
            ));
        }
        Ok(values
            .iter()
            .map(|value| match value {
                Value::Null => RedisValue::Null,
                Value::String(text) => RedisValue::String(text.clone()),
                other => RedisValue::String(other.to_string()),
            })
            .collect())
    }

    fn batch_delete(&self, keys: &[&str], _batch_size: Option<u32>) -> Result<i32, StoreError> {
        let batch = HostStorageWriteBatch {
            kv_deletes: keys.iter().map(|key| key.to_string()).collect(),
            ..Default::default()
        };
        self.storage.commit(&batch).map_err(|error| {
            store_error(
                "batch_delete",
                &StoreError::operation("commit", error.message()),
            )
        })?;
        // 契约不回传精确计数（引擎侧无消费方依赖它），按请求数回答。
        Ok(keys.len() as i32)
    }

    fn pipeline(&self) -> Result<KvStorePipeline, StoreError> {
        // 记忆链路从不使用 pipeline；明确拒绝而非伪装成功。
        Err(StoreError::unsupported("pipeline (host storage mode)"))
    }
}

// ---- HostMessageStore：BaseMessageStore → 契约 ----

/// 消息语义适配：`add_*` 本地生成 `msg_` 前缀 id（与默认模式的
/// `SqlMessageStore::generate_message_id` 同规则）后整批 commit；
/// 读取走 `message_get_by_id` / `message_query` / `message_count`。
/// content 以明文过桥——宿主模式下加密由调用方自己决定。
pub struct HostMessageStore {
    storage: Arc<dyn HostMemoryStorage>,
}

impl HostMessageStore {
    pub fn new(storage: Arc<dyn HostMemoryStorage>) -> Self {
        Self { storage }
    }

    fn format_timestamp(timestamp: DateTime<Utc>) -> String {
        timestamp.to_rfc3339_opts(SecondsFormat::Micros, false)
    }

    /// 与默认模式同构的 id：`msg_{fnv1a_64(content+timestamp):016x}_{millis}`。
    fn generate_message_id(message: &BaseMessage, timestamp: DateTime<Utc>) -> String {
        let content =
            serde_json::to_string(&message.content).unwrap_or_else(|_| message.content_str());
        let digest = fnv1a_64(format!("{content}{}", Self::format_timestamp(timestamp)).as_bytes());
        format!("msg_{digest:016x}_{}", timestamp.timestamp_millis())
    }

    /// `MessageAdd` → 契约记录（id 在此生成）。
    fn record_from_add(add: &MessageAdd, timestamp: DateTime<Utc>) -> HostMessageRecord {
        HostMessageRecord {
            message_id: Self::generate_message_id(&add.message, timestamp),
            user_id: add.user_id.clone(),
            scope_id: add.scope_id.clone(),
            session_id: add.session_id.clone(),
            role: add.message.role.clone(),
            content: add.message.content_str(),
            timestamp: Self::format_timestamp(timestamp),
        }
    }

    /// 契约记录 → 引擎的 `(BaseMessage, MessageMetadata)`（与默认模式
    /// `row_to_message` 同语义：`message_type` 即 role，session 缺省为空串）。
    fn record_to_message(
        record: &HostMessageRecord,
    ) -> Result<(BaseMessage, MessageMetadata), BaseError> {
        let timestamp = DateTime::parse_from_rfc3339(&record.timestamp)
            .map(|parsed| parsed.with_timezone(&Utc))
            .map_err(|error| {
                bad_response(
                    "message timestamp",
                    format!("'{}' is not RFC 3339: {error}", record.timestamp),
                )
            })?;
        let message = BaseMessage {
            role: record.role.clone(),
            content: Value::String(record.content.clone()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        };
        let metadata = MessageMetadata {
            message_id: record.message_id.clone(),
            user_id: record.user_id.clone(),
            scope_id: record.scope_id.clone(),
            session_id: record.session_id.clone().unwrap_or_default(),
            timestamp,
            message_type: record.role.clone(),
        };
        Ok((message, metadata))
    }

    /// 过滤字段 → `message_query` / `message_count` 载荷。
    fn filter_payload(filter: &MessageFilter) -> Value {
        serde_json::json!({
            "user_id": filter.user_id,
            "scope_id": filter.scope_id,
            "session_id": filter.session_id,
        })
    }

    /// `message_query` 响应 → 消息列表。
    async fn query(
        &self,
        filter: &MessageFilter,
        limit: i64,
        order_by: Option<&str>,
        order_direction: Option<&str>,
    ) -> Result<Vec<(BaseMessage, MessageMetadata)>, BaseError> {
        let mut payload = Self::filter_payload(filter);
        let object = payload
            .as_object_mut()
            .expect("filter payload is an object");
        object.insert("limit".to_string(), Value::from(limit));
        object.insert(
            "order_by".to_string(),
            match order_by {
                Some(order_by) => Value::from(order_by),
                None => Value::Null,
            },
        );
        object.insert(
            "order_direction".to_string(),
            match order_direction {
                Some(direction) => Value::from(direction),
                None => Value::Null,
            },
        );
        let response = self.storage.read("message_query", &payload)?;
        let messages = response
            .get("messages")
            .and_then(Value::as_array)
            .ok_or_else(|| bad_response("message_query", "missing 'messages' array"))?;
        let records: Vec<HostMessageRecord> = messages
            .iter()
            .map(|entry| {
                serde_json::from_value(entry.clone())
                    .map_err(|error| bad_response("message_query", error.to_string()))
            })
            .collect::<Result<_, _>>()?;
        records.iter().map(Self::record_to_message).collect()
    }
}

/// FNV-1a 64 位——与 `sql_message_store.rs` / `data_id_manager.rs` 相同的
/// 确定性替身（仓内既有惯例：各模块各持一份私有副本）。
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[async_trait]
impl BaseMessageStore for HostMessageStore {
    async fn add_message(&self, message_add: &MessageAdd) -> Result<String, BaseError> {
        let ids = self.add_messages(std::slice::from_ref(message_add)).await?;
        ids.into_iter()
            .next()
            .ok_or_else(|| bad_response("add_message", "no id answered"))
    }

    async fn add_messages(&self, message_adds: &[MessageAdd]) -> Result<Vec<String>, BaseError> {
        let now = Utc::now();
        let records: Vec<HostMessageRecord> = message_adds
            .iter()
            .map(|add| {
                let timestamp = add.timestamp.unwrap_or(now);
                Self::record_from_add(add, timestamp)
            })
            .collect();
        let ids = records
            .iter()
            .map(|record| record.message_id.clone())
            .collect();
        let batch = HostStorageWriteBatch {
            messages: records,
            ..Default::default()
        };
        self.storage.commit(&batch)?;
        Ok(ids)
    }

    async fn get_message_by_id(
        &self,
        message_id: &str,
    ) -> Result<(BaseMessage, MessageMetadata), BaseError> {
        let payload = serde_json::json!({ "message_id": message_id });
        let response = self.storage.read("message_get_by_id", &payload)?;
        match response.get("message") {
            None | Some(Value::Null) => Err(host_error(
                "message_get_by_id",
                format!("Message with id {message_id} not found"),
            )),
            Some(entry) => {
                let record: HostMessageRecord = serde_json::from_value(entry.clone())
                    .map_err(|error| bad_response("message_get_by_id", error.to_string()))?;
                Self::record_to_message(&record)
            }
        }
    }

    async fn get_messages(
        &self,
        filter: &MessageFilter,
        limit: i64,
        order_by: Option<&str>,
        order_direction: Option<&str>,
    ) -> Result<Vec<(BaseMessage, MessageMetadata)>, BaseError> {
        self.query(filter, limit, order_by, order_direction).await
    }

    async fn update_message(&self, message_id: &str, content: &str) -> Result<bool, BaseError> {
        let batch = HostStorageWriteBatch {
            message_updates: vec![HostMessageUpdate {
                message_id: message_id.to_string(),
                content: content.to_string(),
            }],
            ..Default::default()
        };
        self.storage.commit(&batch)?;
        // 契约不回传命中计数；commit 成功即视为更新完成。
        Ok(true)
    }

    async fn delete_message_by_id(&self, message_id: &str) -> Result<bool, BaseError> {
        let batch = HostStorageWriteBatch {
            message_deletes: vec![message_id.to_string()],
            ..Default::default()
        };
        self.storage.commit(&batch)?;
        Ok(true)
    }

    async fn delete_messages(&self, filter: &MessageFilter) -> Result<usize, BaseError> {
        let batch = HostStorageWriteBatch {
            message_delete_filters: vec![HostMessageDeleteFilter {
                user_id: filter.user_id.clone(),
                scope_id: filter.scope_id.clone(),
                session_id: filter.session_id.clone(),
            }],
            ..Default::default()
        };
        self.storage.commit(&batch)?;
        // 契约不回传精确计数（引擎侧无消费方依赖它）。
        Ok(0)
    }

    async fn count_messages(&self, filter: &MessageFilter) -> Result<usize, BaseError> {
        let payload = Self::filter_payload(filter);
        let response = self.storage.read("message_count", &payload)?;
        response
            .get("count")
            .and_then(Value::as_i64)
            .map(|count| count.max(0) as usize)
            .ok_or_else(|| bad_response("message_count", "missing 'count' number"))
    }

    async fn get_schema_version(&self) -> Result<Option<i64>, BaseError> {
        let response = self
            .storage
            .read("message_schema_version", &serde_json::json!({}))?;
        match response.get("schema_version") {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Number(number)) => number
                .as_i64()
                .map(Some)
                .ok_or_else(|| bad_response("message_schema_version", "not an i64")),
            Some(other) => Err(bad_response(
                "message_schema_version",
                format!("unexpected value: {other}"),
            )),
        }
    }

    async fn set_schema_version(&self, version: i64) -> Result<(), BaseError> {
        let batch = HostStorageWriteBatch {
            schema_version: Some(version),
            ..Default::default()
        };
        self.storage.commit(&batch)
    }
}

// ---- 宿主模式构造器 ----

/// 宿主存储模式的引擎构造器：KV 与消息全部经 [`HostMemoryStorage`]，
/// 记忆索引复用 `SimpleMemoryIndex`（KV 持久层 + 进程内向量缓存），
/// 不构造 `db_store`、不执行任何建表 DDL。
///
/// 与 `with_sqlite_store` 的分阶段行为一致：每次存储操作即时提交；
/// `add_messages(gen_mem=true)` 中消息先落库、LLM 抽取失败只影响记忆片段。
pub async fn with_host_storage(
    storage: Arc<dyn HostMemoryStorage>,
    allow_create_tables: bool,
    llm: Model,
    embedding: Option<Arc<dyn Embedding>>,
) -> Result<LongTermMemory, BaseError> {
    with_host_storage_with_config(
        storage,
        allow_create_tables,
        llm,
        embedding,
        super::MemoryEngineConfig::default(),
    )
    .await
}

/// 带 `MemoryEngineConfig` 的宿主存储模式构造（快链路等引擎级配置的
/// 入口）；行为与 [`with_host_storage`] 一致。
///
/// # Errors
/// 宿主初始化失败、建表失败或配置（含快链路词典）非法时返回错误。
pub async fn with_host_storage_with_config(
    storage: Arc<dyn HostMemoryStorage>,
    allow_create_tables: bool,
    llm: Model,
    embedding: Option<Arc<dyn Embedding>>,
    config: super::MemoryEngineConfig,
) -> Result<LongTermMemory, BaseError> {
    storage.initialize(&HostStorageInitRequest {
        contract_version: HOST_STORAGE_CONTRACT_VERSION,
        allow_create_tables,
    })?;

    let kv: Arc<dyn BaseKVStore> = Arc::new(HostKvStore::new(storage.clone()));
    let index = Arc::new(SimpleMemoryIndex::new(
        kv.clone(),
        Arc::new(InMemoryVectorStore::new()),
    ));
    let message_store: Arc<dyn BaseMessageStore> = Arc::new(HostMessageStore::new(storage));

    let mut memory = LongTermMemory::new();
    memory.set_memory_index(index.clone());
    memory
        .register_store_with_config(kv, None, embedding.clone(), Some(message_store), config)
        .await?;
    if let Some(embedding) = embedding {
        index.set_embedding_model(embedding);
        index.rehydrate_from_kv().await?;
    }
    memory.set_base_llm(llm);
    Ok(memory)
}

// ===========================================================================
//  测试——内存记录型 `HostMemoryStorage` 替身 + 两个 store 的往返/边界
// ===========================================================================

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::memory::long_term::manage::mem_model::message_manager::MessageManager;
    use crate::memory::long_term::RecentMessagesRequest;
    use crate::memory::long_term_memory_contract::{AddMessagesRequest, AgentMemoryConfig};

    /// 内存记录替身：HashMap KV + 消息行 + 调用日志，供断言适配行为。
    struct RecordingStorage {
        kv: Mutex<BTreeMap<String, String>>,
        messages: Mutex<Vec<HostMessageRecord>>,
        fail_commit: std::sync::atomic::AtomicBool,
        calls: Mutex<Vec<&'static str>>,
    }

    impl RecordingStorage {
        fn new() -> Self {
            Self {
                kv: Mutex::new(BTreeMap::new()),
                messages: Mutex::new(Vec::new()),
                fail_commit: std::sync::atomic::AtomicBool::new(false),
                calls: Mutex::new(Vec::new()),
            }
        }

        fn record_call(&self, name: &'static str) {
            self.calls.lock().expect("calls").push(name);
        }

        fn calls_contain(&self, name: &str) -> bool {
            self.calls.lock().expect("calls").contains(&name)
        }
    }

    impl HostMemoryStorage for RecordingStorage {
        fn initialize(&self, request: &HostStorageInitRequest) -> Result<(), BaseError> {
            assert_eq!(request.contract_version, HOST_STORAGE_CONTRACT_VERSION);
            self.record_call("initialize");
            Ok(())
        }

        fn read(&self, operation: &str, payload: &Value) -> Result<Value, BaseError> {
            self.record_call("read");
            match operation {
                "kv_get" => {
                    let key = payload["key"].as_str().expect("key");
                    let value = self
                        .kv
                        .lock()
                        .expect("kv")
                        .get(key)
                        .cloned()
                        .map(Value::from)
                        .unwrap_or(Value::Null);
                    Ok(serde_json::json!({ "value": value }))
                }
                "kv_mget" => {
                    let keys = payload["keys"].as_array().expect("keys");
                    let values: Vec<Value> = keys
                        .iter()
                        .map(|key| {
                            self.kv
                                .lock()
                                .expect("kv")
                                .get(key.as_str().expect("key str"))
                                .cloned()
                                .map(Value::from)
                                .unwrap_or(Value::Null)
                        })
                        .collect();
                    Ok(serde_json::json!({ "values": values }))
                }
                "kv_exists" => {
                    let key = payload["key"].as_str().expect("key");
                    let exists = self.kv.lock().expect("kv").contains_key(key);
                    Ok(serde_json::json!({ "exists": exists }))
                }
                "kv_get_by_prefix" => {
                    let prefix = payload["prefix"].as_str().expect("prefix");
                    let entries: Vec<Value> = self
                        .kv
                        .lock()
                        .expect("kv")
                        .range(prefix.to_string()..)
                        .take_while(|(key, _)| key.starts_with(prefix))
                        .map(|(key, value)| serde_json::json!({ "key": key, "value": value }))
                        .collect();
                    Ok(serde_json::json!({ "entries": entries }))
                }
                "kv_exclusive_set" => {
                    let key = payload["key"].as_str().expect("key");
                    let value = payload["value"].as_str().expect("value");
                    let mut kv = self.kv.lock().expect("kv");
                    if kv.contains_key(key) {
                        Ok(serde_json::json!({ "set": false }))
                    } else {
                        kv.insert(key.to_string(), value.to_string());
                        Ok(serde_json::json!({ "set": true }))
                    }
                }
                "message_get_by_id" => {
                    let id = payload["message_id"].as_str().expect("message_id");
                    let found = self
                        .messages
                        .lock()
                        .expect("messages")
                        .iter()
                        .find(|record| record.message_id == id)
                        .cloned();
                    Ok(serde_json::json!({
                        "message": found.map(|record| serde_json::to_value(&record).expect("serialize"))
                    }))
                }
                "message_query" => {
                    let mut messages: Vec<HostMessageRecord> = self
                        .messages
                        .lock()
                        .expect("messages")
                        .iter()
                        .filter(|record| {
                            payload["user_id"]
                                .as_str()
                                .map_or(true, |value| record.user_id == value)
                                && payload["scope_id"]
                                    .as_str()
                                    .map_or(true, |value| record.scope_id == value)
                                && payload["session_id"].as_str().map_or(true, |value| {
                                    record.session_id.as_deref() == Some(value)
                                })
                        })
                        .cloned()
                        .collect();
                    messages.reverse(); // 最新在前（默认 desc 语义）
                    let limit = payload["limit"].as_i64().unwrap_or(i64::MAX) as usize;
                    messages.truncate(limit);
                    let messages: Vec<Value> = messages
                        .iter()
                        .map(|record| serde_json::to_value(record).expect("serialize"))
                        .collect();
                    Ok(serde_json::json!({ "messages": messages }))
                }
                "message_count" => {
                    let count = self
                        .messages
                        .lock()
                        .expect("messages")
                        .iter()
                        .filter(|record| {
                            payload["user_id"]
                                .as_str()
                                .map_or(true, |value| record.user_id == value)
                                && payload["scope_id"]
                                    .as_str()
                                    .map_or(true, |value| record.scope_id == value)
                        })
                        .count();
                    Ok(serde_json::json!({ "count": count }))
                }
                "message_schema_version" => {
                    Ok(serde_json::json!({ "schema_version": Value::Null }))
                }
                other => Err(host_error("read", format!("unknown operation: {other}"))),
            }
        }

        fn commit(&self, batch: &HostStorageWriteBatch) -> Result<(), BaseError> {
            self.record_call("commit");
            if self.fail_commit.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(host_error("commit", "injected failure"));
            }
            let mut kv = self.kv.lock().expect("kv");
            for upsert in &batch.kv_upserts {
                kv.insert(upsert.key.clone(), upsert.value.clone());
            }
            for key in &batch.kv_deletes {
                kv.remove(key);
            }
            for prefix in &batch.kv_delete_prefixes {
                let targets: Vec<String> = kv
                    .range(prefix.to_string()..)
                    .take_while(|(key, _)| key.starts_with(prefix))
                    .map(|(key, _)| key.clone())
                    .collect();
                for key in targets {
                    kv.remove(&key);
                }
            }
            drop(kv);
            let mut messages = self.messages.lock().expect("messages");
            for record in &batch.messages {
                messages.push(record.clone());
            }
            for update in &batch.message_updates {
                if let Some(record) = messages
                    .iter_mut()
                    .find(|record| record.message_id == update.message_id)
                {
                    record.content = update.content.clone();
                }
            }
            messages.retain(|record| !batch.message_deletes.contains(&record.message_id));
            for filter in &batch.message_delete_filters {
                messages.retain(|record| {
                    filter
                        .user_id
                        .as_deref()
                        .map_or(true, |value| record.user_id != value)
                        || filter
                            .scope_id
                            .as_deref()
                            .map_or(true, |value| record.scope_id != value)
                });
            }
            Ok(())
        }
    }

    fn message_add(role: &str, content: &str, timestamp: DateTime<Utc>) -> MessageAdd {
        MessageAdd {
            message: BaseMessage {
                role: role.to_string(),
                content: Value::String(content.to_string()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            user_id: "u1".to_string(),
            scope_id: "s1".to_string(),
            session_id: Some("sess1".to_string()),
            timestamp: Some(timestamp),
        }
    }

    #[test]
    fn write_batch_json_round_trips_every_section() {
        let batch = HostStorageWriteBatch {
            kv_upserts: vec![HostKvUpsert {
                key: "k".into(),
                value: "v".into(),
            }],
            kv_deletes: vec!["d".into()],
            kv_delete_prefixes: vec!["p".into()],
            messages: vec![HostMessageRecord {
                message_id: "m".into(),
                user_id: "u".into(),
                scope_id: "s".into(),
                session_id: None,
                role: "user".into(),
                content: "c".into(),
                timestamp: "2026-11-13T00:00:00Z".into(),
            }],
            message_updates: vec![HostMessageUpdate {
                message_id: "m".into(),
                content: "c2".into(),
            }],
            message_deletes: vec!["m".into()],
            message_delete_filters: vec![HostMessageDeleteFilter::default()],
            schema_version: Some(7),
        };
        let json = serde_json::to_string(&batch).expect("serialize");
        let back: HostStorageWriteBatch = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(batch, back);
        // 空批次序列化也必须可往返（JNI 侧的常见形态）。
        let empty_json = serde_json::to_string(&HostStorageWriteBatch::default()).expect("empty");
        let empty_back: HostStorageWriteBatch =
            serde_json::from_str(&empty_json).expect("empty back");
        assert!(empty_back.kv_upserts.is_empty() && empty_back.messages.is_empty());
    }

    #[tokio::test]
    async fn kv_store_round_trips_through_the_adapter() {
        let storage = Arc::new(RecordingStorage::new());
        let kv = HostKvStore::new(storage.clone());

        kv.set("a", &RedisValue::from_string("hello")).expect("set");
        assert_eq!(
            kv.get("a").expect("get"),
            RedisValue::String("hello".into())
        );
        assert!(kv.is_exists("a").expect("exists"));
        assert!(!kv.is_exists("missing").expect("missing"));

        kv.set("p/1", &RedisValue::from_string("one")).expect("set");
        kv.set("p/2", &RedisValue::from_string("two")).expect("set");
        let prefixed = kv.get_by_prefix("p/").expect("prefix");
        assert_eq!(prefixed.len(), 2);

        let values = kv.mget(&["a", "missing"]).expect("mget");
        assert_eq!(values[0], RedisValue::String("hello".into()));
        assert_eq!(values[1], RedisValue::Null);

        assert!(kv
            .exclusive_set("nx", &RedisValue::from_string("first"), None)
            .expect("exclusive"));
        assert!(!kv
            .exclusive_set("nx", &RedisValue::from_string("second"), None)
            .expect("exclusive again"));

        kv.delete("a").expect("delete");
        assert_eq!(kv.get("a").expect("get null"), RedisValue::Null);

        kv.delete_by_prefix("p/", None).expect("delete prefix");
        assert!(kv.get_by_prefix("p/").expect("prefix empty").is_empty());

        assert!(kv.pipeline().is_err(), "pipeline must be rejected");
        assert!(!storage.calls_contain("initialize"));
    }

    #[tokio::test]
    async fn non_text_kv_values_are_rejected_with_a_clear_error() {
        let storage = Arc::new(RecordingStorage::new());
        let kv = HostKvStore::new(storage);
        let error = kv
            .set("int-key", &RedisValue::Int(42))
            .expect_err("int must be rejected");
        assert!(matches!(error, StoreError::Operation { .. }));
    }

    #[tokio::test]
    async fn message_store_round_trips_through_the_adapter() {
        let storage = Arc::new(RecordingStorage::new());
        let store = HostMessageStore::new(storage.clone());

        let timestamp = Utc::now();
        let id = store
            .add_message(&message_add("user", "我叫Alice", timestamp))
            .await
            .expect("add");
        assert!(id.starts_with("msg_"), "id keeps the msg_ prefix: {id}");

        let (message, metadata) = store.get_message_by_id(&id).await.expect("get by id");
        assert_eq!(message.role, "user");
        assert_eq!(message.content_str(), "我叫Alice");
        assert_eq!(metadata.message_id, id);
        assert_eq!(metadata.session_id, "sess1");

        let unknown = store
            .get_message_by_id("msg_missing")
            .await
            .expect_err("unknown id is an error");
        assert!(unknown.message().contains("message_get_by_id"));

        store
            .add_messages(&[
                message_add("assistant", "你好", timestamp),
                message_add("user", "再见", timestamp),
            ])
            .await
            .expect("add batch");
        assert_eq!(storage.messages.lock().expect("messages").len(), 3);

        let filter = MessageFilter {
            user_id: Some("u1".into()),
            scope_id: Some("s1".into()),
            session_id: Some("sess1".into()),
        };
        let page = store
            .get_messages(&filter, 10, None, None)
            .await
            .expect("query");
        assert_eq!(page.len(), 3);
        assert_eq!(store.count_messages(&filter).await.expect("count"), 3);

        assert!(store.update_message(&id, "改写内容").await.expect("update"));
        let (updated, _) = store.get_message_by_id(&id).await.expect("reread");
        assert_eq!(updated.content_str(), "改写内容");

        assert!(store.delete_message_by_id(&id).await.expect("delete one"));
        assert_eq!(storage.messages.lock().expect("messages").len(), 2);

        let _ = store.delete_messages(&filter).await.expect("delete all");
        assert!(storage.messages.lock().expect("messages").is_empty());

        assert_eq!(store.get_schema_version().await.expect("version"), None);
        store.set_schema_version(3).await.expect("set version");
    }

    #[tokio::test]
    async fn adapter_commit_failure_propagates_to_callers() {
        let storage = Arc::new(RecordingStorage::new());
        let kv = HostKvStore::new(storage.clone());
        kv.set("boom", &RedisValue::from_string("x"))
            .expect("set ok");
        storage
            .fail_commit
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let error = kv
            .set("boom", &RedisValue::from_string("y"))
            .expect_err("commit must fail");
        assert!(matches!(error, StoreError::Operation { .. }));
    }

    #[tokio::test]
    async fn with_host_storage_builds_a_working_engine_end_to_end() {
        let storage = Arc::new(RecordingStorage::new());
        let client: ModelClientConfig = serde_json::from_value(serde_json::json!({
            "client_id": "t", "client_provider": "OpenAI",
            "api_key": "k", "api_base": "https://invalid.local/v1"
        }))
        .expect("client");
        let request: ModelRequestConfig =
            serde_json::from_value(serde_json::json!({ "model_name": "test-model" }))
                .expect("request");
        let model = Model::new(client, Some(request)).expect("model");

        let memory = with_host_storage(storage.clone(), false, model, None)
            .await
            .expect("engine");
        assert!(storage.calls_contain("initialize"));

        // gen_mem=false：纯消息写入 → 读回（不触发 LLM，不碰网络）。
        let messages = vec![
            BaseMessage {
                role: "user".into(),
                content: Value::String("我叫HostAlice".into()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            BaseMessage {
                role: "assistant".into(),
                content: Value::String("已记住HostAlice".into()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
        ];
        memory
            .add_messages_full(AddMessagesRequest {
                messages: &messages,
                agent_config: &AgentMemoryConfig::default(),
                user_id: "u1",
                scope_id: "s1",
                session_id: "sess1",
                timestamp: Some(Utc::now()),
                gen_mem: false,
                gen_mem_with_history_msg_num: 0,
            })
            .await
            .expect("add_messages");

        // 消息经适配器落到替身（调用方存储），再由引擎读回。
        assert_eq!(storage.messages.lock().expect("messages").len(), 2);
        let recent = memory
            .get_recent_messages(RecentMessagesRequest {
                user_id: "u1",
                scope_id: "s1",
                session_id: "sess1",
                num: 10,
            })
            .await
            .expect("recent");
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].content_str(), "我叫HostAlice");
    }
}
