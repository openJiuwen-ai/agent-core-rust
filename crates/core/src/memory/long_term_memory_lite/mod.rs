//! 长期记忆 lite 引擎——快链路 K-V 三元组的最小写入/召回面。
//!
//! 2026-12 从主线 `memory::long_term` 拆出的精简引擎（面向 memory AAR 的
//! 商用窄面）：**写入只走规则快链路**（指令门控 + 词典规则抽取，零模型），
//! 产出三元组记录经宿主存储 adapter 落库；**召回是 K-V 直查 + 句子向量
//! top-k 两路**。原始对话消息不落库（写入面的全部产出就是三元组）。
//!
//! 用户模型：**userId 是唯一的用户维度**（scope 维度已删除）——记录、
//! 向量检索、删除、写锁全部按 userId 隔离；同一 userId 的记忆在引擎与
//! 宿主表内唯一归属。
//!
//! # 数据流
//!
//! ```text
//! write : 宿主三元组或消息批经规则抽取所得的三元组 ──校验──▶ commit_records(宿主 adapter)
//!                                     │
//!                                     └──拼句──▶ embedding(宿主回调) ─▶ 按 user 分桶的向量索引
//! recall: query ─┬─ K-V 直查（subject=我 变量视图 + 该 user 全量记录，经 adapter）
//!                 └─ 句子向量 top-k（只在该 user 的桶内算相似度）
//! update: 新值 ──校验──▶ commit upsert ─▶ 向量索引同步覆盖该条
//! delete: 单条 / 按用户 ──▶ commit deletes ─▶ 向量索引同步删除
//! ```
//!
//! # 一致性边界（改/删必须走引擎）
//!
//! 持久化数据在宿主表（宿主随时可读可审计），但记录的**写/改/删必须经
//! 引擎**。向量索引位于 AAR 进程内（[`VectorIndex`]），向量召回前依据
//! 宿主当前记录刷新该用户的变化项。向量失败不影响主数据提交。

mod fastpath;
mod host_storage;
mod records;
mod sentence;
mod vector_index;

pub use fastpath::{fuse, FastPathConfig, KvDictionary};
pub use host_storage::{
    HostMemoryStorage, HostStorageInitRequest, HostStorageWriteBatch, HOST_STORAGE_CONTRACT_VERSION,
};
pub use records::{MemoryRecord, MemoryRecordDelete, RecordWriteContext, RejectedMemoryRecord};

use host_storage::HostRecordStore;
use records::{validate_records, MemoryRecordStore, RecordCommit};
use sentence::compose_sentence;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, Mutex, Weak};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::models::message::BaseMessage;
use crate::store::embedding::Embedding;

use fastpath::KvRuleFastPath;
use vector_index::VectorIndex;

/// user_id 的长度上限（Unicode 字符数，对齐主线 `validate_id`）。
const MAX_ID_CHARS: usize = 128;

// ---- 请求/响应形状 ----

/// `write` 的请求：一批消息 + 写入上下文。消息不落库，仅做规则抽取。
#[derive(Clone, Debug)]
pub struct LiteWriteRequest<'a> {
    /// 本批对话消息（规则抽取只读 user 行的文本）。
    pub messages: &'a [BaseMessage],
    pub user_id: &'a str,
}

/// `write` 的结果：本轮落库与被拒的三元组（拼句一并提供，宿主可见引擎
/// 对每条记录的理解）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LiteWriteResult {
    /// 校验通过并提交的三元组（与 `sentences` 一一对应）。
    #[serde(default)]
    pub records: Vec<MemoryRecord>,
    /// 校验被拒的三元组（信息段，含原因短码）。
    #[serde(default)]
    pub rejected: Vec<RejectedMemoryRecord>,
    /// 与 `records` 一一对应的拼装句（向量召回的库内形态）。
    #[serde(default)]
    pub sentences: Vec<String>,
}

/// `recall` 的请求。
#[derive(Clone, Debug)]
pub struct LiteRecallRequest<'a> {
    /// 非空白、不含斜杠且不超过 128 个 Unicode 码点的用户标识。
    pub user_id: &'a str,
    /// 召回 query；`None` 时只做 K-V 直查（跳过向量路）。
    pub query: Option<&'a str>,
    /// 向量召回的 top_k（缺省语义由调用方决定；非正数跳过向量路）。
    pub top_k: i64,
    /// 相似度阈值（vec0 约定 `[0,1]`：1.0=全等、0.5=正交），低于阈值的命中被过滤。
    pub threshold: f64,
}

/// 一次向量命中。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiteVectorHit {
    /// 命中的三元组记录。
    pub record: MemoryRecord,
    /// 该记录入库时的拼装句。
    pub sentence: String,
    /// 相似度得分（vec0 约定，越大越近）。
    pub score: f64,
}

/// `recall` 的结果：K-V 直查与向量召回两路的合并视图。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LiteRecallResult {
    /// 变量视图：`subject=我` 的记录平铺为 `{relation: object}`（口径对齐
    /// 主线 `get_variables` 的宿主模式语义；缺失变量不入表）。
    #[serde(default)]
    pub variables: BTreeMap<String, String>,
    /// 该 user 的全量记录（所有主体）。
    #[serde(default)]
    pub records: Vec<MemoryRecord>,
    /// query 向量相似命中（按得分降序，仅向量路开启且有 embedding 时非空；
    /// 只在该 user 的桶内检索）。
    #[serde(default)]
    pub vector_hits: Vec<LiteVectorHit>,
}

/// `update_record` 的请求：按 `(user, subject, relation)` 定位，替换
/// object 值（upsert 语义，不存在时创建）。
#[derive(Clone, Debug)]
pub struct LiteUpdateRequest<'a> {
    /// 使用与写入相同的用户标识规则。
    pub user_id: &'a str,
    /// 非空白记录主体。
    pub subject: &'a str,
    /// 非空白关系，配置词典时须对应词典键、条目 `key_aliases` 中的别名或
    /// 画像槽位（别名归一为规范 key）。
    pub relation: &'a str,
    /// 新值；写法与话术抽取同一套规则（`三档`、`24度`、`百分之三十`），
    /// 经统一校验/归一为规范值。
    pub new_object: &'a str,
}

/// `update_record` 的结果。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiteUpdateResult {
    /// 归一后的三元组（relation 的 key 别名归一为规范 key；object 的各种
    /// 写法归一为规范值，数值为「数字+单位」，可能与入参不同）。
    pub record: MemoryRecord,
    /// 新拼装句。
    pub sentence: String,
}

/// `delete_records` 的删除粒度。
#[derive(Clone, Debug)]
pub enum LiteDeleteFilter<'a> {
    /// 删除单条 `(subject, relation)` 记录。
    Record {
        /// 记录所属用户。
        user_id: &'a str,
        /// 记录主体。
        subject: &'a str,
        /// 存储中使用的规范关系名。
        relation: &'a str,
    },
    /// 删除该用户的全部记录（含向量桶）。
    User {
        /// 要清空的用户标识。
        user_id: &'a str,
    },
}

// ---- 错误辅助 ----

/// lite 引擎的统一执行错误（`MEMORY_*` 带，`memory_type` 记操作面）。
fn lite_error(status: StatusCode, memory_type: &str, message: impl Into<String>) -> BaseError {
    StatusCodeTemplate::new(status)
        .with("memory_type", Value::from(memory_type))
        .with("error_msg", Value::from(message.into()))
        .build("long term memory lite execution failed")
}

fn config_error(message: impl Into<String>) -> BaseError {
    StatusCodeTemplate::new(StatusCode::MemorySetConfigExecutionError)
        .with("config_type", Value::from("long_term_memory_lite"))
        .with("error_msg", Value::from(message.into()))
        .build("long term memory lite config invalid")
}

fn add_error(message: impl Into<String>) -> BaseError {
    lite_error(StatusCode::MemoryAddMemoryExecutionError, "all", message)
}

// ---- id 校验（口径对齐主线 `LongTermMemory::validate_id`） ----

/// 校验 user_id：非空、不含 `/`（键空间分隔符）且不超过
/// [`MAX_ID_CHARS`] 个字符。
fn validate_user_id(user_id: &str) -> Result<(), BaseError> {
    if user_id.is_empty() {
        return Err(add_error("user_id must not be empty"));
    }
    if user_id.contains('/') {
        return Err(add_error("user_id must not contain '/'"));
    }
    if user_id.chars().count() > MAX_ID_CHARS {
        return Err(add_error(format!(
            "user_id must not exceed {MAX_ID_CHARS} characters"
        )));
    }
    Ok(())
}

/// 同进程的 Lite 句柄按用户共享写锁。弱引用允许空闲锁回收。
async fn lock_user(user_id: &str) -> OwnedMutexGuard<()> {
    type UserLocks = Mutex<HashMap<String, Weak<AsyncMutex<()>>>>;
    static LOCKS: LazyLock<UserLocks> = LazyLock::new(Mutex::default);
    let lock = {
        let mut locks = LOCKS.lock().expect("Lite user locks");
        locks.retain(|_, lock| lock.strong_count() > 0);
        let entry = locks.entry(user_id.to_owned()).or_default();
        entry.upgrade().unwrap_or_else(|| {
            let lock = Arc::new(AsyncMutex::new(()));
            *entry = Arc::downgrade(&lock);
            lock
        })
    };
    lock.lock_owned().await
}

// ===========================================================================
//  引擎
// ===========================================================================

/// 长期记忆 lite 引擎：快链路写入 + K-V/向量召回，宿主存储模式独占
/// （无内置存储后端，持久化全部经 [`HostMemoryStorage`] 进入宿主表）。
///
/// 引擎是普通结构体（无单例），调用方（JNI 句柄表 / rail）各自持有
/// `Arc<LongTermMemoryLite>`；跨 .so 桥的借用语义由 FFI 侧表托管。
///
/// 同一进程内，同一用户的写入与向量索引同步按顺序执行。
pub struct LongTermMemoryLite {
    /// 三元组记录通道。
    records_store: HostRecordStore,
    /// 写入侧快链路（门控 + 规则抽取）。
    fast_path: KvRuleFastPath,
    /// 引擎词典（值域校验/召回融合/句子化共用；`None` = 未配置）。
    dictionary: Option<KvDictionary>,
    /// 宿主注入的 embedding 回调；`None` = 向量路关闭（K-V 直查仍可用）。
    embedding: Option<Arc<dyn Embedding>>,
    /// 按 user 分桶的句子向量索引（重启清空，build 时从 adapter 全量重建）。
    vectors: VectorIndex,
}

impl LongTermMemoryLite {
    /// builder 入口。
    pub fn builder() -> LongTermMemoryLiteBuilder {
        LongTermMemoryLiteBuilder::default()
    }

    // ---- 写入 ----

    /// 对一批消息执行快链路写入（指令门控 + 词典规则抽取，零模型）。
    ///
    /// 命中并校验通过的三元组经记录通道 upsert 到宿主表（同 `(subject,
    /// relation)` 键覆盖旧值），并同步该用户的句子向量桶；被拒记录以信息段
    /// 回传（不落库）。门控短路（无指令）与抽取开关关闭（A/B 对照配置）
    /// 均为无写入的空结果。向量侧失败 fail-open（日志，不阻断落库）。
    ///
    /// # Errors
    /// user_id 非法、宿主 adapter 失败时返回错误；抽取永不调模型。
    #[cfg(test)]
    async fn write(&self, request: LiteWriteRequest<'_>) -> Result<LiteWriteResult, BaseError> {
        self.write_with_records(request, &[]).await
    }

    /// 批量写入候选三元组。非空 `records` 优先，直接走统一校验和归一；
    /// 空切片时按 `request.messages` 走快链路。返回已接收记录、拼句及逐条拒绝原因。
    ///
    /// # Errors
    /// 用户 ID 非法或宿主存储操作失败时返回错误。
    pub async fn write_with_records(
        &self,
        request: LiteWriteRequest<'_>,
        records: &[MemoryRecord],
    ) -> Result<LiteWriteResult, BaseError> {
        validate_user_id(request.user_id)?;
        let _guard = lock_user(request.user_id).await;
        let extracted;
        let candidates = if records.is_empty() {
            let Some(found) = self.fast_path.extract_records(request.messages) else {
                return Ok(LiteWriteResult::default());
            };
            extracted = found;
            extracted.as_slice()
        } else {
            records
        };
        let (accepted, rejected) = validate_records(candidates, self.dictionary.as_ref());
        if accepted.is_empty() && rejected.is_empty() {
            return Ok(LiteWriteResult::default());
        }
        self.records_store.commit_records(RecordCommit {
            user_id: request.user_id,
            records: &accepted,
            rejected: &rejected,
            deletes: &[],
        })?;
        let sentences: Vec<String> = accepted
            .iter()
            .map(|record| compose_sentence(record, self.dictionary.as_ref()))
            .collect();
        // 向量 fail-open：主数据已提交，索引缺项可由重建自愈
        if let Err(error) = self.refresh_persisted_vectors(request.user_id).await {
            log::error!(
                "[memory-lite] vector index upsert failed (fail-open), user_id={}: {error}",
                request.user_id
            );
        }
        Ok(LiteWriteResult {
            records: accepted,
            rejected,
            sentences,
        })
    }

    // ---- 召回 ----

    /// 召回：K-V 直查（变量视图 + 全量记录）+ query 句子向量 top-k。
    ///
    /// 两路都只读取该 user 的数据（向量路只在该用户的桶内检索，不存在
    /// 跨用户命中）。召回是 best-effort 读面：向量路失败以空结果降级
    /// （日志），不让单路故障打断调用方（对齐主线 rail 的 fail-open 语义）。
    ///
    /// # Errors
    /// user_id 非法时返回错误；adapter 读失败时返回错误（宿主表不可读是
    /// 硬故障）。
    pub async fn recall(
        &self,
        request: LiteRecallRequest<'_>,
    ) -> Result<LiteRecallResult, BaseError> {
        validate_user_id(request.user_id)?;
        let _guard = lock_user(request.user_id).await;
        let mut result = LiteRecallResult::default();
        let records = self.records_store.query_records(request.user_id, None)?;
        result.variables = records
            .iter()
            .filter(|record| record.subject == "我")
            .map(|record| (record.relation.clone(), record.object.clone()))
            .collect();
        result.records = records;
        if request.query.is_some_and(|query| !query.trim().is_empty()) {
            if let Err(error) = self
                .sync_user_vectors(request.user_id, &result.records)
                .await
            {
                log::warn!("[memory-lite] vector refresh failed: {error}");
            } else {
                result.vector_hits = self.recall_by_vector(request).await;
            }
        }
        Ok(result)
    }

    /// 向量召回路（fail-open：任何失败返回空集；只查该 user 的桶）。
    async fn recall_by_vector(&self, request: LiteRecallRequest<'_>) -> Vec<LiteVectorHit> {
        let (Some(query), Some(embedding)) = (request.query, self.embedding.as_ref()) else {
            return Vec::new();
        };
        if query.trim().is_empty() || request.top_k <= 0 {
            return Vec::new();
        }
        let vector = match embedding.embed_query(query).await {
            Ok(vector) => vector,
            Err(error) => {
                log::warn!(
                    "[memory-lite] query embedding failed, continuing without vector recall: {error}"
                );
                return Vec::new();
            }
        };
        self.vectors
            .search(request.user_id, &vector, request.top_k as usize)
            .into_iter()
            .filter(|hit| hit.score >= request.threshold)
            .collect()
    }

    // ---- 更新 ----

    /// 更新（或创建）一条三元组的 object 值。
    ///
    /// 新值经与写入侧同一份词典校验/归一（relation 别名归一、object 各种
    /// 写法归一、值域铁律）；合法则按 `(subject, relation)` upsert 到宿主表
    /// 并同步该用户的句子向量。字典/关系不认识时返回错误（不静默落库脏
    /// 记录）。
    ///
    /// # Errors
    /// user_id 非法、值校验被拒或宿主 adapter 失败时返回错误。
    pub async fn update_record(
        &self,
        request: LiteUpdateRequest<'_>,
    ) -> Result<LiteUpdateResult, BaseError> {
        validate_user_id(request.user_id)?;
        let candidate = MemoryRecord {
            subject: request.subject.trim().to_string(),
            relation: request.relation.trim().to_string(),
            object: request.new_object.trim().to_string(),
        };
        let (accepted, rejected) =
            validate_records(std::slice::from_ref(&candidate), self.dictionary.as_ref());
        if let Some(rejected) = rejected.first() {
            return Err(add_error(format!(
                "record rejected by dictionary validation: reason={}, relation={}, object={}",
                rejected.reason, rejected.relation, rejected.object
            )));
        }
        let Some(record) = accepted.into_iter().next() else {
            return Err(add_error("record validation produced no accepted record"));
        };
        let _guard = lock_user(request.user_id).await;
        self.records_store.commit_records(RecordCommit {
            user_id: request.user_id,
            records: std::slice::from_ref(&record),
            rejected: &[],
            deletes: &[],
        })?;
        let sentence = compose_sentence(&record, self.dictionary.as_ref());
        if let Err(error) = self.refresh_persisted_vectors(request.user_id).await {
            log::error!(
                "[memory-lite] vector index upsert failed (fail-open), user_id={}: {error}",
                request.user_id
            );
        }
        Ok(LiteUpdateResult { record, sentence })
    }

    // ---- 删除 ----

    /// 按粒度删除记录并同步向量索引。
    ///
    /// 返回受影响的记录条数（删除前经 adapter 查得；宿主 adapter 改写记录
    /// 的场景下以宿主库为准）。单条删除的 `relation` 可写词典规范 key 或
    /// 条目的 key 别名（与写入、更新同一套归一）。用户粒度清理整条向量桶。
    ///
    /// # Errors
    /// user_id 非法或宿主 adapter 失败时返回错误；向量侧失败 fail-open（日志）。
    pub async fn delete_records(&self, filter: LiteDeleteFilter<'_>) -> Result<usize, BaseError> {
        match filter {
            LiteDeleteFilter::Record {
                user_id,
                subject,
                relation,
            } => {
                validate_user_id(user_id)?;
                self.delete_one_record(user_id, subject, relation).await
            }
            LiteDeleteFilter::User { user_id } => {
                validate_user_id(user_id)?;
                self.delete_user_records(user_id).await
            }
        }
    }

    /// 单条删除在持久化提交后更新向量索引。
    async fn delete_one_record(
        &self,
        user_id: &str,
        subject: &str,
        relation: &str,
    ) -> Result<usize, BaseError> {
        // 库内记录的 relation 是规范 key：入参写成词典 key 别名时先归一
        let relation = self.canonical_relation(relation);
        let _guard = lock_user(user_id).await;
        let affected: Vec<MemoryRecord> = self
            .records_store
            .query_records(user_id, Some(subject))?
            .into_iter()
            .filter(|record| record.relation == relation)
            .collect();
        if affected.is_empty() {
            return Ok(0);
        }
        self.records_store.commit_records(RecordCommit {
            user_id,
            records: &[],
            rejected: &[],
            deletes: &[MemoryRecordDelete {
                subject: Some(subject.to_string()),
                relation: Some(relation.to_string()),
            }],
        })?;
        self.vectors.drop_records(user_id, &affected);
        Ok(affected.len())
    }

    /// 用户级删除提交后移除向量桶。
    async fn delete_user_records(&self, user_id: &str) -> Result<usize, BaseError> {
        let _guard = lock_user(user_id).await;
        let affected = self.records_store.query_records(user_id, None)?;
        if affected.is_empty() {
            return Ok(0);
        }
        // 全维度缺省 = 删除该用户全部记录
        self.records_store.commit_records(RecordCommit {
            user_id,
            records: &[],
            rejected: &[],
            deletes: &[MemoryRecordDelete::default()],
        })?;
        self.vectors.clear_user(user_id);
        Ok(affected.len())
    }

    // ---- 内部辅助 ----

    /// 把 relation 归一到词典规范 key：它是某个条目的 key 别名时返回规范
    /// key，否则原样返回。
    fn canonical_relation<'a>(&'a self, relation: &'a str) -> &'a str {
        self.dictionary
            .as_ref()
            .and_then(|dictionary| dictionary.resolve_entry(relation))
            .and_then(|(_, canonical)| canonical)
            .unwrap_or(relation)
    }

    /// 宿主可在 commit 中改写记录，索引以最终可查询的记录为准。
    async fn refresh_persisted_vectors(&self, user_id: &str) -> Result<(), BaseError> {
        if self.embedding.is_none() {
            return Ok(());
        }
        let records = self.records_store.query_records(user_id, None)?;
        self.sync_user_vectors(user_id, &records).await
    }

    async fn sync_user_vectors(
        &self,
        user_id: &str,
        records: &[MemoryRecord],
    ) -> Result<(), BaseError> {
        if self.embedding.is_none() {
            return Ok(());
        }
        let changed = self.vectors.retain_current(user_id, records);
        let sentences: Vec<_> = changed
            .iter()
            .map(|record| compose_sentence(record, self.dictionary.as_ref()))
            .collect();
        self.upsert_user_vectors(user_id, &changed, &sentences)
            .await
    }

    /// 该用户桶的向量 upsert：拼句批量向量化后按 `(subject, relation)`
    /// 覆盖旧文档。无 embedding 时 no-op。
    async fn upsert_user_vectors(
        &self,
        user_id: &str,
        records: &[MemoryRecord],
        sentences: &[String],
    ) -> Result<(), BaseError> {
        let Some(embedding) = self.embedding.as_ref() else {
            return Ok(());
        };
        if records.is_empty() {
            return Ok(());
        }
        let vectors = embedding.embed_documents(sentences, None).await?;
        let docs = records
            .iter()
            .zip(vectors)
            .zip(sentences)
            .map(|((record, vector), sentence)| (record.clone(), sentence.clone(), vector))
            .collect();
        self.vectors.upsert(user_id, docs);
        Ok(())
    }

    /// build 时的向量索引重建：按宿主用户列表全量拉回记录、拼句、批量
    /// 向量化入索引。无 embedding 时 no-op。
    ///
    /// # Errors
    /// KV/adapter 读失败或 embedding 调用失败时返回错误（构建期 fail-fast：
    /// 索引不完整比无索引更危险——召回面会给出假阴性）。
    async fn rebuild_vector_index(&self) -> Result<(), BaseError> {
        let Some(embedding) = self.embedding.as_ref() else {
            return Ok(());
        };
        let users = self.records_store.list_users()?;
        let mut batch: Vec<(String, MemoryRecord, String)> = Vec::new();
        for user in &users {
            for record in self.records_store.query_records(user, None)? {
                let sentence = compose_sentence(&record, self.dictionary.as_ref());
                batch.push((user.clone(), record, sentence));
            }
        }
        if batch.is_empty() {
            return Ok(());
        }
        // 清空重建（构建期引擎独占，无并发面）
        self.vectors.clear();
        let sentences: Vec<String> = batch
            .iter()
            .map(|(_, _, sentence)| sentence.clone())
            .collect();
        let vectors = embedding.embed_documents(&sentences, None).await?;
        let mut docs_by_user: BTreeMap<String, Vec<(MemoryRecord, String, Vec<f64>)>> =
            BTreeMap::new();
        for ((user, record, sentence), vector) in batch.into_iter().zip(vectors) {
            docs_by_user
                .entry(user)
                .or_default()
                .push((record, sentence, vector));
        }
        for (user, docs) in docs_by_user {
            self.vectors.upsert(&user, docs);
        }
        Ok(())
    }
}

// ===========================================================================
//  Builder
// ===========================================================================

/// [`LongTermMemoryLite`] 的构建器：宿主存储 adapter 必选，embedding 回调
/// 与快链路词典配置可选（无 embedding 时向量召回路关闭，无快链路配置时
/// 写入 no-op，K-V 直查召回仍可用）。
#[derive(Default)]
pub struct LongTermMemoryLiteBuilder {
    storage: Option<Arc<dyn HostMemoryStorage>>,
    allow_create_tables: bool,
    embedding: Option<Arc<dyn Embedding>>,
    fast_path: Option<FastPathConfig>,
}

impl LongTermMemoryLiteBuilder {
    /// 宿主存储 adapter（记录与 KV 的持久化归属）；`allow_create_tables`
    /// 语义见 [`HostStorageInitRequest`]。
    pub fn storage(
        mut self,
        storage: Arc<dyn HostMemoryStorage>,
        allow_create_tables: bool,
    ) -> Self {
        self.storage = Some(storage);
        self.allow_create_tables = allow_create_tables;
        self
    }

    /// 宿主 embedding 回调（端侧向量模型经 FFI 注入）；缺省时向量召回路关闭。
    pub fn embedding(mut self, embedding: Arc<dyn Embedding>) -> Self {
        self.embedding = Some(embedding);
        self
    }

    /// 快链路配置（`fast_path` 段：开关矩阵 + 指令词表 + 词典）。
    pub fn fast_path(mut self, config: FastPathConfig) -> Self {
        self.fast_path = Some(config);
        self
    }

    /// 校验配置并构建引擎；构建期做三件事：契约版本握手、快链路词典装配、
    /// （有 embedding 时）按宿主返回的用户列表从宿主表全量重建句子向量索引。
    ///
    /// # Errors
    /// 未配置 storage、宿主 `initialize` 拒绝、快链路配置非法或重建失败时
    /// 返回错误（fail-fast：索引不完整的引擎宁可拒绝启动）。
    pub async fn build(self) -> Result<LongTermMemoryLite, BaseError> {
        let storage = self.storage.ok_or_else(|| {
            config_error(
                "storage adapter is required (host storage mode is the only persistence backend)",
            )
        })?;
        storage.initialize(&HostStorageInitRequest {
            contract_version: HOST_STORAGE_CONTRACT_VERSION,
            allow_create_tables: self.allow_create_tables,
        })?;
        let fast_path_config = self.fast_path.unwrap_or_default();
        let fast_path = KvRuleFastPath::from_config(&fast_path_config)?;
        if !fast_path_config.kv_write_fast_path {
            log::warn!(
                "[memory-lite] built without kv_write_fast_path: write() is a no-op until a dictionary-enabled config is provided"
            );
        }
        let dictionary = fast_path.dictionary().cloned();
        let engine = LongTermMemoryLite {
            records_store: HostRecordStore::new(storage),
            fast_path,
            dictionary,
            embedding: self.embedding,
            vectors: VectorIndex::new(),
        };
        engine.rebuild_vector_index().await?;
        Ok(engine)
    }
}

// ===========================================================================
//  测试
// ===========================================================================

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;

    use super::*;
    use async_trait::async_trait;
    use serde_json::json;

    // ---- 测试替身 ----

    /// 内存宿主存储：KV + 三元组记录（含删除过滤语义）。
    struct RecordingStorage {
        fail_delete: AtomicBool,
        rewrite_color: AtomicBool,
        records: Mutex<Vec<(RecordWriteContext, MemoryRecord)>>,
    }

    impl RecordingStorage {
        fn new() -> Self {
            Self {
                fail_delete: AtomicBool::new(false),
                rewrite_color: AtomicBool::new(false),
                records: Mutex::new(Vec::new()),
            }
        }

        fn stored(&self, user: &str) -> Vec<MemoryRecord> {
            self.records
                .lock()
                .expect("records")
                .iter()
                .filter(|(context, record)| context.user_id.as_deref() == Some(user))
                .map(|(_, record)| record.clone())
                .collect()
        }
    }

    impl HostMemoryStorage for RecordingStorage {
        fn initialize(&self, _request: &HostStorageInitRequest) -> Result<(), BaseError> {
            Ok(())
        }

        fn read(&self, operation: &str, payload: &Value) -> Result<Value, BaseError> {
            match operation {
                "memory_users_list" => Ok(json!({
                    "user_ids": self.records.lock().expect("records").iter()
                        .filter_map(|(context, _)| context.user_id.clone())
                        .collect::<std::collections::BTreeSet<_>>()
                })),
                "memory_records_query" => {
                    let user = payload["user_id"].as_str().expect("user");
                    let subject = payload["subject"].as_str();
                    Ok(json!({ "records": self.records.lock().expect("records")
                        .iter()
                        .filter(|(context, record)| {
                            context.user_id.as_deref() == Some(user)
                                && subject.is_none_or(|s| record.subject == s)
                        })
                        .map(|(_, record)| serde_json::to_value(record).expect("record"))
                        .collect::<Vec<_>>()
                    }))
                }
                other => Err(config_error(format!("unknown operation: {other}"))),
            }
        }

        fn commit(&self, batch: &HostStorageWriteBatch) -> Result<(), BaseError> {
            if !batch.memory_record_deletes.is_empty() && self.fail_delete.load(Ordering::Relaxed) {
                return Err(config_error("injected delete failure"));
            }
            let context = batch.write_context.clone().unwrap_or_default();
            let mut records = self.records.lock().expect("records");
            for record in &batch.memory_records {
                records.retain(|(existing_context, existing)| {
                    !(existing_context.user_id == context.user_id
                        && existing.subject == record.subject
                        && existing.relation == record.relation)
                });
                let mut record = record.clone();
                if self.rewrite_color.load(Ordering::Relaxed) && record.relation == "氛围灯颜色"
                {
                    record.object = "蓝".into();
                }
                records.push((context.clone(), record));
            }
            for filter in &batch.memory_record_deletes {
                records.retain(|(existing_context, existing)| {
                    let context_matches = existing_context.user_id == context.user_id;
                    let subject = filter
                        .subject
                        .as_deref()
                        .is_none_or(|s| existing.subject == s);
                    let relation = filter
                        .relation
                        .as_deref()
                        .is_none_or(|r| existing.relation == r);
                    !(context_matches && subject && relation)
                });
            }
            Ok(())
        }
    }

    /// 确定性假 embedding：把句子里「红/蓝/灯」映射到 4 维基向量，红色系
    /// query 与记录互高相似。
    struct FakeEmbedding;

    #[async_trait]
    impl Embedding for FakeEmbedding {
        async fn embed_query(&self, text: &str) -> Result<Vec<f64>, BaseError> {
            Ok(self
                .embed_documents(&[text.to_string()], None)
                .await?
                .remove(0))
        }

        async fn embed_documents(
            &self,
            texts: &[String],
            _batch_size: Option<i64>,
        ) -> Result<Vec<Vec<f64>>, BaseError> {
            Ok(texts
                .iter()
                .map(|text| {
                    vec![
                        f64::from(text.contains('红')),
                        f64::from(text.contains('蓝')),
                        f64::from(text.contains('灯')),
                        f64::from(text.contains("空调")),
                    ]
                })
                .collect())
        }

        fn dimension(&self) -> i64 {
            4
        }
    }

    fn dictionary_config() -> FastPathConfig {
        FastPathConfig {
            directive_gated: true,
            kv_write_fast_path: true,
            memory_directives: None,
            dictionary: Some(
                KvDictionary::parse(
                    r#"{"profile_variables":[{"key":"姓名","type":"string"}],
                        "dictionary":[
                            {"key":"氛围灯颜色","type":"enum","values":["红","蓝"],
                             "triggers":["氛围灯颜色","红色","蓝色"]},
                            {"key":"空调主驾温度","type":"number","unit":"℃",
                             "range":{"min":16,"max":30},"triggers":["空调温度"]}
                        ]}"#,
                )
                .expect("parse dictionary"),
            ),
        }
    }

    fn user_message(content: &str) -> BaseMessage {
        BaseMessage {
            role: "user".to_string(),
            content: json!(content),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    async fn engine(storage: &Arc<RecordingStorage>) -> LongTermMemoryLite {
        LongTermMemoryLite::builder()
            .storage(storage.clone(), false)
            .embedding(Arc::new(FakeEmbedding))
            .fast_path(dictionary_config())
            .build()
            .await
            .expect("build engine")
    }

    fn write_request<'a>(messages: &'a [BaseMessage], user: &'a str) -> LiteWriteRequest<'a> {
        LiteWriteRequest {
            messages,
            user_id: user,
        }
    }

    fn recall_request<'a>(query: Option<&'a str>, user: &'a str) -> LiteRecallRequest<'a> {
        LiteRecallRequest {
            user_id: user,
            query,
            top_k: 5,
            threshold: 0.5,
        }
    }

    #[tokio::test]
    async fn write_extracts_and_recalls_round_trip() {
        let storage = Arc::new(RecordingStorage::new());
        let engine = engine(&storage).await;
        let messages = [user_message("请记住：氛围灯我喜欢红色")];
        let written = engine
            .write(write_request(&messages, "u1"))
            .await
            .expect("write");
        assert_eq!(written.records.len(), 1);
        assert_eq!(written.records[0].relation, "氛围灯颜色");
        assert_eq!(written.records[0].object, "红");
        assert_eq!(written.sentences[0], "我喜欢氛围灯颜色为红色");

        // K-V 直查：变量视图 + 全量记录
        let recalled = engine
            .recall(recall_request(None, "u1"))
            .await
            .expect("recall");
        assert_eq!(
            recalled.variables.get("氛围灯颜色").map(String::as_str),
            Some("红")
        );
        assert_eq!(recalled.records.len(), 1);

        // 向量召回：query 与记录句共享「红/灯」信号（记录 [1,0,1,0]，
        // query [0,0,1,0]——cos=1/√2，vec0=(1+cos)/2≈0.85）→ 高相似命中
        let recalled = engine
            .recall(recall_request(Some("我平时氛围灯喜欢什么颜色"), "u1"))
            .await
            .expect("recall");
        assert_eq!(recalled.vector_hits.len(), 1);
        assert_eq!(recalled.vector_hits[0].record.relation, "氛围灯颜色");
        assert!(recalled.vector_hits[0].score > 0.8);
    }

    #[tokio::test]
    async fn supplied_records_take_priority_and_share_validation() {
        let storage = Arc::new(RecordingStorage::new());
        let engine = engine(&storage).await;
        let messages = [user_message("请记住：氛围灯我喜欢红色")];
        let records = [
            MemoryRecord {
                subject: "我".into(),
                relation: "氛围灯颜色".into(),
                object: "蓝".into(),
            },
            MemoryRecord {
                subject: "我".into(),
                relation: "空调主驾温度".into(),
                object: "99".into(),
            },
        ];
        let result = engine
            .write_with_records(write_request(&messages, "u1"), &records)
            .await
            .expect("write supplied records");
        assert_eq!(result.records, vec![records[0].clone()]);
        assert_eq!(result.rejected.len(), 1);
        assert_eq!(result.rejected[0].reason, "numeric_value_rejected");
        let recalled = engine
            .recall(recall_request(None, "u1"))
            .await
            .expect("recall supplied records");
        assert_eq!(recalled.records, result.records);
    }

    #[tokio::test]
    async fn supplied_records_are_normalized_with_the_entry_unit() {
        let storage = Arc::new(RecordingStorage::new());
        let config = FastPathConfig {
            dictionary: Some(
                KvDictionary::parse(
                    r#"{"dictionary":[{"key":"主驾座椅加热","type":"level",
                        "range":{"min":0,"max":3},"unit":"档","triggers":["座椅加热"],
                        "key_aliases":["座椅加热档位"]}]}"#,
                )
                .expect("parse dictionary"),
            ),
            ..dictionary_config()
        };
        let engine = LongTermMemoryLite::builder()
            .storage(storage.clone(), false)
            .fast_path(config)
            .build()
            .await
            .expect("build engine");
        // relation 写别名、object 写中文档位：都归一为规范 key 与「数字+单位」
        let supplied = [MemoryRecord {
            subject: "我".into(),
            relation: "座椅加热档位".into(),
            object: "两档".into(),
        }];
        let written = engine
            .write_with_records(write_request(&[], "u1"), &supplied)
            .await
            .expect("write supplied records");
        assert_eq!(written.records.len(), 1);
        assert_eq!(written.records[0].relation, "主驾座椅加热");
        assert_eq!(written.records[0].object, "2档");
        assert!(written.rejected.is_empty());
        // 更新：别名定位到同一条记录，新值同样归一
        let updated = engine
            .update_record(LiteUpdateRequest {
                user_id: "u1",
                subject: "我",
                relation: "座椅加热档位",
                new_object: "三档",
            })
            .await
            .expect("update");
        assert_eq!(updated.record.relation, "主驾座椅加热");
        assert_eq!(updated.record.object, "3档");
        let stored = storage.stored("u1");
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].object, "3档");
        // 按别名删除：命中同一条记录
        let removed = engine
            .delete_records(LiteDeleteFilter::Record {
                user_id: "u1",
                subject: "我",
                relation: "座椅加热档位",
            })
            .await
            .expect("delete by alias");
        assert_eq!(removed, 1);
        assert!(storage.stored("u1").is_empty());
    }

    #[tokio::test]
    async fn utterance_writes_store_numbers_with_the_entry_unit() {
        let storage = Arc::new(RecordingStorage::new());
        let engine = engine(&storage).await;
        let messages = [user_message("请记住：空调温度24度")];
        let written = engine
            .write(write_request(&messages, "u1"))
            .await
            .expect("write");
        assert_eq!(written.records.len(), 1);
        assert_eq!(written.records[0].object, "24℃");
        // 拼句不重复单位
        assert_eq!(written.sentences[0], "我喜欢空调主驾温度为24度");
        // 变量视图同样是带单位的规范值
        let recalled = engine
            .recall(recall_request(None, "u1"))
            .await
            .expect("recall");
        assert_eq!(
            recalled.variables.get("空调主驾温度").map(String::as_str),
            Some("24℃")
        );
    }

    #[tokio::test]
    async fn vector_recall_never_crosses_users() {
        let storage = Arc::new(RecordingStorage::new());
        let engine = engine(&storage).await;
        let messages = [user_message("请记住：氛围灯我喜欢红色")];
        engine
            .write(write_request(&messages, "u1"))
            .await
            .expect("write u1");
        let messages = [user_message("请记住：氛围灯我喜欢蓝色")];
        engine
            .write(write_request(&messages, "u2"))
            .await
            .expect("write u2");

        // u1 的红色系 query：只命中 u1 的桶（u2 的蓝句含「灯」信号也不可及）
        let recalled = engine
            .recall(recall_request(Some("红色氛围灯"), "u1"))
            .await
            .expect("recall");
        assert!(recalled
            .vector_hits
            .iter()
            .all(|hit| hit.record.object == "红"));
        assert_eq!(recalled.records.len(), 1);
        // 未知用户无任何命中（记录与向量两路都空）
        let recalled = engine
            .recall(recall_request(Some("红色氛围灯"), "u3"))
            .await
            .expect("recall");
        assert!(recalled.vector_hits.is_empty());
        assert!(recalled.records.is_empty());
    }

    #[tokio::test]
    async fn directive_gate_skips_undirected_chitchat() {
        let storage = Arc::new(RecordingStorage::new());
        let engine = engine(&storage).await;
        let messages = [user_message("今天天气怎么样")];
        let written = engine
            .write(write_request(&messages, "u1"))
            .await
            .expect("write");
        assert!(written.records.is_empty());
        assert!(storage.stored("u1").is_empty());
    }

    #[tokio::test]
    async fn out_of_range_values_are_dropped_at_extraction() {
        let storage = Arc::new(RecordingStorage::new());
        let engine = engine(&storage).await;
        let messages = [user_message("请记住：空调温度50度")];
        let written = engine
            .write(write_request(&messages, "u1"))
            .await
            .expect("write");
        // 50 越界（16..30）：规则抽取器自带值域铁律，候选在 extract 层被拦，
        // validate_records 只拒得到达它的候选（lite 下规则路径几乎恒为格式
        // 校验），信息段与库内均无残留
        assert!(written.records.is_empty());
        assert!(written.rejected.is_empty());
        assert!(storage.stored("u1").is_empty());
    }

    #[tokio::test]
    async fn named_subjects_stay_out_of_variable_view() {
        let storage = Arc::new(RecordingStorage::new());
        let engine = engine(&storage).await;
        let messages = [user_message("请记住，我老婆喜好氛围灯红色")];
        let written = engine
            .write(write_request(&messages, "u1"))
            .await
            .expect("write");
        assert_eq!(written.records[0].subject, "我老婆");
        let recalled = engine
            .recall(recall_request(None, "u1"))
            .await
            .expect("recall");
        // 变量视图只含 subject=我
        assert!(recalled.variables.is_empty());
        assert_eq!(recalled.records.len(), 1);
    }

    #[tokio::test]
    async fn update_overrides_value_and_vector() {
        let storage = Arc::new(RecordingStorage::new());
        let engine = engine(&storage).await;
        let messages = [user_message("请记住：氛围灯我喜欢红色")];
        engine
            .write(write_request(&messages, "u1"))
            .await
            .expect("write");

        // 改值为蓝（别名归一：蓝→蓝）
        let updated = engine
            .update_record(LiteUpdateRequest {
                user_id: "u1",
                subject: "我",
                relation: "氛围灯颜色",
                new_object: "蓝",
            })
            .await
            .expect("update");
        assert_eq!(updated.record.object, "蓝");
        assert_eq!(updated.sentence, "我喜欢氛围灯颜色为蓝色");

        // 向量路召回改后的记录（红 query 不再高相似——doc 已换）
        let recalled = engine
            .recall(recall_request(Some("打开蓝色的氛围灯"), "u1"))
            .await
            .expect("recall");
        assert_eq!(recalled.records[0].object, "蓝");
        assert_eq!(recalled.vector_hits.len(), 1);
        assert_eq!(recalled.vector_hits[0].record.object, "蓝");

        // 脏值更新被拒（枚举外值在校验层拒绝；错误主消息为引擎统一形态，
        // 拒绝短码在 error_msg 详情段）
        let error = engine
            .update_record(LiteUpdateRequest {
                user_id: "u1",
                subject: "我",
                relation: "氛围灯颜色",
                new_object: "粉紫",
            })
            .await
            .expect_err("dirty value");
        assert!(format!("{error:?}").contains("enum_value_rejected"));
    }

    #[tokio::test]
    async fn failed_deletes_preserve_records_users_and_vectors() {
        let storage = Arc::new(RecordingStorage::new());
        let engine = engine(&storage).await;
        let messages = [user_message("请记住：氛围灯我喜欢红色")];
        engine.write(write_request(&messages, "u1")).await.unwrap();

        storage.fail_delete.store(true, Ordering::Relaxed);
        for filter in [
            LiteDeleteFilter::Record {
                user_id: "u1",
                subject: "我",
                relation: "氛围灯颜色",
            },
            LiteDeleteFilter::User { user_id: "u1" },
        ] {
            assert!(engine.delete_records(filter).await.is_err());
            let recalled = engine
                .recall(recall_request(Some("红色氛围灯"), "u1"))
                .await
                .unwrap();
            assert_eq!(recalled.records.len(), 1);
            assert_eq!(recalled.vector_hits.len(), 1);
            assert!(engine
                .records_store
                .list_users()
                .unwrap()
                .iter()
                .any(|user| user == "u1"));
        }

        storage.fail_delete.store(false, Ordering::Relaxed);
        assert_eq!(
            engine
                .delete_records(LiteDeleteFilter::User { user_id: "u1" })
                .await
                .unwrap(),
            1
        );
        let recalled = engine
            .recall(recall_request(Some("红色氛围灯"), "u1"))
            .await
            .unwrap();
        assert!(recalled.records.is_empty() && recalled.vector_hits.is_empty());
        assert!(!engine
            .records_store
            .list_users()
            .unwrap()
            .iter()
            .any(|user| user == "u1"));
    }

    #[tokio::test]
    async fn delete_granularities_stay_consistent() {
        let storage = Arc::new(RecordingStorage::new());
        let engine = engine(&storage).await;
        let messages = [user_message("请记住：氛围灯我喜欢红色，空调温度24度")];
        engine
            .write(write_request(&messages, "u1"))
            .await
            .expect("write");
        let messages = [user_message("请记住：我老婆喜好氛围灯蓝色")];
        engine
            .write(write_request(&messages, "u1"))
            .await
            .expect("write");
        let messages = [user_message("请记住：氛围灯我喜欢红色")];
        engine
            .write(write_request(&messages, "u2"))
            .await
            .expect("write");

        // 单条：u1 我/氛围灯颜色
        let removed = engine
            .delete_records(LiteDeleteFilter::Record {
                user_id: "u1",
                subject: "我",
                relation: "氛围灯颜色",
            })
            .await
            .expect("delete record");
        assert_eq!(removed, 1);
        let stored = storage.stored("u1");
        assert_eq!(stored.len(), 2); // 剩 我/空调 + 我老婆/氛围灯
        assert!(stored
            .iter()
            .all(|r| r.relation != "氛围灯颜色" || r.subject != "我"));

        // 用户级：u1 剩余全部（含向量桶）
        let removed = engine
            .delete_records(LiteDeleteFilter::User { user_id: "u1" })
            .await
            .expect("delete user");
        assert_eq!(removed, 2);
        assert!(storage.stored("u1").is_empty());
        assert_eq!(storage.stored("u2").len(), 1);
        let recalled = engine
            .recall(recall_request(Some("红色氛围灯"), "u1"))
            .await
            .expect("recall");
        assert!(
            recalled.vector_hits.is_empty(),
            "向量桶必须随用户级删除清空"
        );
        let registry = engine.records_store.list_users().expect("list users");
        assert!(
            !registry.iter().any(|user| user == "u1"),
            "用户列表不应包含已清空的用户"
        );
        assert!(registry.iter().any(|user| user == "u2"));

        // 用户级：u2 也清空
        let removed = engine
            .delete_records(LiteDeleteFilter::User { user_id: "u2" })
            .await
            .expect("delete user");
        assert_eq!(removed, 1);
        assert!(storage.stored("u2").is_empty());
        let registry = engine.records_store.list_users().expect("list users");
        assert!(registry.is_empty());
    }

    #[tokio::test]
    async fn adapter_rewrites_are_visible_to_both_handles_without_reopening() {
        let storage = Arc::new(RecordingStorage::new());
        let writer = engine(&storage).await;
        let messages = [user_message("请记住：氛围灯我喜欢红色")];
        writer.write(write_request(&messages, "u1")).await.unwrap();
        let reader = engine(&storage).await;
        storage.rewrite_color.store(true, Ordering::Relaxed);
        writer.write(write_request(&messages, "u1")).await.unwrap();
        for handle in [&writer, &reader] {
            let recalled = handle
                .recall(recall_request(Some("蓝色氛围灯"), "u1"))
                .await
                .unwrap();
            assert_eq!(recalled.variables["氛围灯颜色"], "蓝");
            assert_eq!(recalled.vector_hits[0].record.object, "蓝");
        }
    }

    #[tokio::test]
    async fn vector_index_rebuilds_from_host_storage_on_build() {
        let storage = Arc::new(RecordingStorage::new());
        {
            let engine = engine(&storage).await;
            let messages = [user_message("请记住：氛围灯我喜欢红色")];
            engine
                .write(write_request(&messages, "u1"))
                .await
                .expect("write");
        }
        // 第二个引擎实例（模拟进程重启）：宿主表有记录，进程内索引为空
        let engine = engine(&storage).await;
        let recalled = engine
            .recall(recall_request(Some("氛围灯什么颜色"), "u1"))
            .await
            .expect("recall");
        assert_eq!(recalled.records.len(), 1);
        assert_eq!(
            recalled.vector_hits.len(),
            1,
            "rebuild must repopulate the vector index"
        );
    }

    #[tokio::test]
    async fn invalid_ids_are_rejected_everywhere() {
        let storage = Arc::new(RecordingStorage::new());
        let engine = engine(&storage).await;
        let messages = [user_message("请记住：氛围灯我喜欢红色")];
        assert!(engine
            .write(write_request(&messages, "bad/user"))
            .await
            .is_err());
        assert!(engine.write(write_request(&messages, "")).await.is_err());
        assert!(engine
            .recall(recall_request(None, "bad/user"))
            .await
            .is_err());
    }

    #[tokio::test]
    async fn engine_without_embedding_recalls_kv_only() {
        let storage = Arc::new(RecordingStorage::new());
        let engine = LongTermMemoryLite::builder()
            .storage(storage.clone(), false)
            .fast_path(dictionary_config())
            .build()
            .await
            .expect("build");
        let messages = [user_message("请记住：氛围灯我喜欢红色")];
        engine
            .write(write_request(&messages, "u1"))
            .await
            .expect("write");
        let recalled = engine
            .recall(recall_request(Some("氛围灯什么颜色"), "u1"))
            .await
            .expect("recall");
        assert!(!recalled.records.is_empty());
        assert!(recalled.vector_hits.is_empty());
        assert!(engine.embedding.is_none());
    }
}
