//! Lite v4 宿主存储协议，持久化读写仅面向三元组。
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};

use super::records::{
    MemoryRecord, MemoryRecordDelete, MemoryRecordStore, RecordCommit, RecordWriteContext,
    RejectedMemoryRecord,
};

/// Lite 宿主存储协议版本。v4 使用三元组枚举用户。
pub const HOST_STORAGE_CONTRACT_VERSION: u32 = 4;

/// `initialize` 的请求形状。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostStorageInitRequest {
    /// 契约版本，见 [`HOST_STORAGE_CONTRACT_VERSION`]。
    pub contract_version: u32,
    /// `false`：适配器只能校验已有结构，不得建表；`true`：适配器可按
    /// 宿主自己的规则建表或迁移。两种情况下引擎都不生成 DDL。
    pub allow_create_tables: bool,
}

/// 一次宿主事务的记录批次。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostStorageWriteBatch {
    /// 待覆盖或插入的记录。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub memory_records: Vec<MemoryRecord>,
    /// 被拒记录，仅供审计。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub memory_records_rejected: Vec<RejectedMemoryRecord>,
    /// 当前用户下的删除条件。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub memory_record_deletes: Vec<MemoryRecordDelete>,
    /// 批次对应的用户。
    pub write_context: Option<RecordWriteContext>,
}

/// 宿主存储回调。写请求在宿主事务中全成或全败。
pub trait HostMemoryStorage: Send + Sync {
    /// 校验协议与存储结构，失败时返回错误。
    fn initialize(&self, request: &HostStorageInitRequest) -> Result<(), BaseError>;
    /// 执行 memory_records_query 或 memory_users_list，失败时返回错误。
    fn read(&self, operation: &str, payload: &Value) -> Result<Value, BaseError>;
    /// 原子提交记录批次，失败时返回错误。
    fn commit(&self, batch: &HostStorageWriteBatch) -> Result<(), BaseError>;
}

fn host_error(op: &str, message: impl Into<String>) -> BaseError {
    StatusCodeTemplate::new(StatusCode::MemoryConnectStoreExecutionError)
        .with("store_type", Value::from("host storage"))
        .with(
            "error_msg",
            Value::from(format!("host storage {op}: {}", message.into())),
        )
        .build(format!("host storage {op} failed"))
}

fn bad_response(op: &str, reason: impl Into<String>) -> BaseError {
    host_error(op, format!("invalid adapter response: {}", reason.into()))
}

pub(super) struct HostRecordStore {
    storage: Arc<dyn HostMemoryStorage>,
}

impl HostRecordStore {
    /// 从三元组存储枚举有记录的用户。
    pub(super) fn list_users(&self) -> Result<Vec<String>, BaseError> {
        const OP: &str = "memory_users_list";
        let response = self
            .storage
            .read(OP, &serde_json::json!({}))
            .map_err(|error| host_error(OP, error.message()))?;
        serde_json::from_value(response.get("user_ids").cloned().unwrap_or_default())
            .map_err(|error| host_error(OP, format!("invalid adapter response: {error}")))
    }

    pub(super) fn new(storage: Arc<dyn HostMemoryStorage>) -> Self {
        Self { storage }
    }
}

impl MemoryRecordStore for HostRecordStore {
    fn commit_records(&self, commit: RecordCommit<'_>) -> Result<(), BaseError> {
        let batch = HostStorageWriteBatch {
            memory_records: commit.records.to_vec(),
            memory_records_rejected: commit.rejected.to_vec(),
            memory_record_deletes: commit.deletes.to_vec(),
            write_context: Some(RecordWriteContext {
                user_id: Some(commit.user_id.to_string()),
            }),
        };
        self.storage
            .commit(&batch)
            .map_err(|error| host_error("commit memory_records", error.message()))
    }

    fn query_records(
        &self,
        user_id: &str,
        subject: Option<&str>,
    ) -> Result<Vec<MemoryRecord>, BaseError> {
        let payload = serde_json::json!({
            "user_id": user_id,
            "subject": subject,
        });
        let response = self
            .storage
            .read("memory_records_query", &payload)
            .map_err(|error| host_error("memory_records_query", error.message()))?;
        let records = response
            .get("records")
            .and_then(Value::as_array)
            .ok_or_else(|| bad_response("memory_records_query", "missing 'records' array"))?;
        records
            .iter()
            .map(|entry| {
                serde_json::from_value(entry.clone())
                    .map_err(|error| bad_response("memory_records_query", error.to_string()))
            })
            .collect()
    }
}
