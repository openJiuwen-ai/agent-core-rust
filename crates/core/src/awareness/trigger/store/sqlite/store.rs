//! SQLite 触发器存储（Java `SqliteTriggerStore`）——`TriggerStore` 的
//! rusqlite 实现。
//!
//! 单连接、单实例设计：一个独立的 `SqliteRuntimeLock`（T12）应在 store
//! 使用前持有，保证没有第二个 TriggerRuntime 触碰同一数据库。全部状态
//! 迁移都是窄条件 `UPDATE`（校验预期状态与 fencing token），而非整对象
//! 盲写。
//!
//! Java 的 `synchronized` 方法 → [`Mutex<StoreInner>`]（连接 + 瞬态运行态
//! 同锁，方法级原子性同构）；`AutoCloseable.close()` → `Drop`（连接随
//! store 释放，显式 close 之后的调用在 Rust 不可表达——所有权已移走）。
//! 事务语义照搬 Java 的 `setAutoCommit(false)/commit/rollbackQuiet` 形态
//! （rusqlite `Transaction` drop 即回滚）。
//!
//! 事件/信号物化（`materialize_event` / `materialize_signal` /
//! `required_signal_uris`）的逻辑在 [`super::materialize`]，trait 方法
//! 在此锁定后委托。

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::awareness::errors::{AwarenessError, TriggerStoreError};
use crate::awareness::information::{InformationCapability, InformationCenterPort};
use crate::awareness::trigger::cycle::{
    AggregateEdgeState, DrivingCycleService, InMemoryAggregateEdgeState, SignalEdgeState,
};
use crate::awareness::trigger::model::{
    TriggerCondition, TriggerDefinition, TriggerDefinitionMetadata, TriggerDeliveryEvent,
    TriggerRun, TriggerRunStatus,
};
use crate::awareness::trigger::source::{Clock, SystemClock};
use crate::awareness::trigger::store::TriggerStore;

use super::codec::SqliteCodec;
use super::materialize::CompositeEventRuntime;
use super::schema;

/// Java `OCCURRENCE_SEPARATOR = "#"`。
pub(super) const OCCURRENCE_SEPARATOR: &str = "#";
/// Java `MANUAL_OCCURRENCE_TAG = "manual"`。
const MANUAL_OCCURRENCE_TAG: &str = "manual";

const INSERT_DEFINITION: &str = "INSERT INTO trigger_definitions(trigger_id, owner_id, device_id, \
     session_id, interaction_id, created_by, delivery_key, name, condition_data, action_data, \
     revision, next_fire_at_ms, enabled, created_at_ms, updated_at_ms, automation_key, \
     candidate_id, idempotency_key) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)";
const UPDATE_DEFINITION: &str = "UPDATE trigger_definitions SET owner_id=?, device_id=?, \
     session_id=?, interaction_id=?, created_by=?, delivery_key=?, name=?, condition_data=?, \
     action_data=?, next_fire_at_ms=?, enabled=?, automation_key=?, candidate_id=?, \
     idempotency_key=?, updated_at_ms=?, revision=? WHERE trigger_id=? AND revision=?";
const UPDATE_DEFINITION_NEXT_FIRE: &str =
    "UPDATE trigger_definitions SET next_fire_at_ms=?, enabled=?, updated_at_ms=? WHERE trigger_id=?";
const UPDATE_CALENDAR_DEFINITION_NEXT_FIRE: &str =
    "UPDATE trigger_definitions SET next_fire_at_ms=?, enabled=?, updated_at_ms=? \
     WHERE trigger_id=? AND revision=? AND enabled=1 AND next_fire_at_ms=?";
const SELECT_DEFINITION: &str = "SELECT * FROM trigger_definitions WHERE trigger_id=?";
const SELECT_DEFINITIONS_BY_OWNER: &str = "SELECT * FROM trigger_definitions WHERE owner_id=? \
     AND device_id=? ORDER BY created_at_ms DESC, trigger_id DESC";
const SELECT_DUE_DEFINITIONS: &str = "SELECT * FROM trigger_definitions WHERE enabled=1 \
     AND next_fire_at_ms IS NOT NULL AND next_fire_at_ms<=? ORDER BY next_fire_at_ms ASC LIMIT ?";
const SELECT_ALL_ENABLED_DEFINITIONS: &str =
    "SELECT * FROM trigger_definitions WHERE enabled=1 ORDER BY created_at_ms ASC";
pub(super) const SELECT_ALL_TRIGGER_IDS: &str = "SELECT trigger_id FROM trigger_definitions";
const SELECT_DEFINITION_REVISION: &str =
    "SELECT revision FROM trigger_definitions WHERE trigger_id=?";
const DELETE_DELIVERY_EVENTS_BY_TRIGGER: &str =
    "DELETE FROM trigger_delivery_events WHERE trigger_id=?";
const DELETE_RUNS_BY_TRIGGER: &str = "DELETE FROM trigger_runs WHERE trigger_id=?";
const DELETE_DEFINITION: &str = "DELETE FROM trigger_definitions WHERE trigger_id=? AND revision=?";
const SELECT_EARLIEST_NEXT_FIRE: &str =
    "SELECT MIN(next_fire_at_ms) AS earliest FROM trigger_definitions WHERE enabled=1";

const INSERT_RUN: &str = "INSERT INTO trigger_runs(run_id, trigger_id, occurrence_key, owner_id, \
     device_id, action_data, status, attempt, manual, scheduled_at_ms, claimed_at_ms, started_at_ms, \
     finished_at_ms, worker_id, fencing_token, error_message, route_path, lease_until_ms, output, \
     created_at_ms) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)";
const SELECT_RUN: &str = "SELECT * FROM trigger_runs WHERE run_id=?";
const SELECT_RUN_BY_OCCURRENCE: &str = "SELECT * FROM trigger_runs WHERE occurrence_key=?";
const COUNT_RUNS_BY_PREFIX: &str =
    "SELECT COUNT(*) FROM trigger_runs WHERE occurrence_key LIKE ? || '%'";
const SELECT_ACCEPTED_RUN_IDS: &str =
    "SELECT run_id FROM trigger_runs WHERE status=? ORDER BY scheduled_at_ms ASC, created_at_ms ASC LIMIT ?";
const CLAIM_RUN: &str = "UPDATE trigger_runs SET status='CLAIMED', worker_id=?, fencing_token=?, \
     claimed_at_ms=?, lease_until_ms=? WHERE run_id=? AND status='ACCEPTED'";
const MARK_RUNNING: &str =
    "UPDATE trigger_runs SET status='RUNNING', started_at_ms=? WHERE run_id=? AND status='CLAIMED' AND fencing_token=?";
const FINISH_SUCCEEDED: &str = "UPDATE trigger_runs SET status='SUCCEEDED', finished_at_ms=?, \
     output=?, route_path=? WHERE run_id=? AND status='RUNNING' AND fencing_token=?";
const FINISH_FAILED: &str = "UPDATE trigger_runs SET status='FAILED', finished_at_ms=?, \
     error_message=?, route_path=? WHERE run_id=? AND status='RUNNING' AND fencing_token=?";
const FINISH_TIMED_OUT: &str = "UPDATE trigger_runs SET status='TIMED_OUT', finished_at_ms=?, \
     error_message=?, route_path=? WHERE run_id=? AND status='RUNNING' AND fencing_token=?";
const SCHEDULE_RETRY: &str = "UPDATE trigger_runs SET status='RETRY_WAITING', attempt=attempt+1, \
     scheduled_at_ms=?, error_message=?, worker_id=NULL, fencing_token=NULL, claimed_at_ms=NULL, \
     started_at_ms=NULL, lease_until_ms=NULL WHERE run_id=? AND status='RUNNING' AND fencing_token=?";
const CANCEL_RUN: &str =
    "UPDATE trigger_runs SET status='CANCELED', finished_at_ms=? WHERE run_id=? AND status IN ('ACCEPTED','RETRY_WAITING')";
const FINISH_CANCELED: &str =
    "UPDATE trigger_runs SET status='CANCELED', finished_at_ms=? WHERE run_id=? AND status='RUNNING' AND fencing_token=?";
const RECOVER_RUNS: &str = "UPDATE trigger_runs SET status='ACCEPTED', worker_id=NULL, \
     fencing_token=NULL, claimed_at_ms=NULL, started_at_ms=NULL, lease_until_ms=NULL \
     WHERE (status IN ('CLAIMED','RUNNING') AND lease_until_ms IS NOT NULL AND lease_until_ms<=?) \
     OR (status='RETRY_WAITING' AND scheduled_at_ms IS NOT NULL AND scheduled_at_ms<=?) \
     RETURNING run_id";
const SELECT_RUNS_BY_TRIGGER: &str =
    "SELECT * FROM trigger_runs WHERE trigger_id=? ORDER BY created_at_ms DESC LIMIT ?";
const SELECT_EVENT_OWNER: &str = "SELECT 1 FROM trigger_definitions d JOIN trigger_runs r \
     ON r.trigger_id=d.trigger_id WHERE d.trigger_id=? AND r.run_id=? AND d.owner_id=? AND d.device_id=?";

const INSERT_DELIVERY_EVENT: &str = "INSERT INTO trigger_delivery_events(owner_id, device_id, \
     trigger_id, run_id, type, payload, occurred_at_ms) VALUES (?,?,?,?,?,?,?)";
const SELECT_DELIVERY_EVENTS_AFTER: &str =
    "SELECT * FROM trigger_delivery_events WHERE owner_id=? \
     AND device_id=? AND event_id>? ORDER BY event_id ASC LIMIT ?";

/// 连接 + 瞬态运行态（同一把锁保护——Java `synchronized` 的方法级原子性
/// 对应物；字段对 sqlite 树内 `materialize` 模块可见）。
pub(super) struct StoreInner {
    pub(super) connection: Connection,
    /// 启动快照：库内已有定义的 triggerId（重启首触发抑制的判据）。
    pub(super) definitions_at_startup: HashSet<String>,
    /// 已观察到非 TRUE 求值的重启定义求值键（解除首触发抑制）。
    pub(super) composite_restart_primed: HashSet<String>,
    /// N 事件 / 混合复合的内存运行态跟踪器（重启即失）。
    pub(super) composite_event_runtimes: HashMap<String, CompositeEventRuntime>,
    /// 能力目录缓存（首次成功读取后驻留；查询失败不缓存）。
    pub(super) cached_capability: Option<InformationCapability>,
}

impl StoreInner {
    fn new(connection: Connection) -> Self {
        Self {
            connection,
            definitions_at_startup: HashSet::new(),
            composite_restart_primed: HashSet::new(),
            composite_event_runtimes: HashMap::new(),
            cached_capability: None,
        }
    }
}

/// SQLite 触发器存储（Java `SqliteTriggerStore`）。
pub struct SqliteTriggerStore {
    /// 连接 + 瞬态运行态同一把锁（Java `synchronized` 的方法级原子性）。
    pub(super) inner: Mutex<StoreInner>,
    pub(super) clock: Arc<dyn Clock>,
    pub(super) driving_cycle_service: Option<Arc<dyn DrivingCycleService>>,
    pub(super) signal_edge_state: Option<Arc<dyn SignalEdgeState>>,
    /// Java 端口无 `Send + Sync` 上界；store 自身须线程安全，故在此补上。
    pub(super) information_center_port: Option<Arc<dyn InformationCenterPort + Send + Sync>>,
    pub(super) aggregate_edge_state: Option<Arc<dyn AggregateEdgeState>>,
    pub(super) composite_evaluator:
        crate::awareness::trigger::composite::CompositeConditionEvaluator,
}

impl SqliteTriggerStore {
    /// Java `SqliteTriggerStore(Connection)`——系统时钟、无协作者、
    /// 默认内存聚合边沿。
    pub fn new(connection: Connection) -> Result<Self, TriggerStoreError> {
        Self::with_clock(connection, Arc::new(SystemClock))
    }

    /// Java `SqliteTriggerStore(Connection, Clock)`。
    pub fn with_clock(
        connection: Connection,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, TriggerStoreError> {
        Self::with_driving_cycle_service(connection, clock, None)
    }

    /// Java `SqliteTriggerStore(Connection, Clock, DrivingCycleService)`。
    pub fn with_driving_cycle_service(
        connection: Connection,
        clock: Arc<dyn Clock>,
        driving_cycle_service: Option<Arc<dyn DrivingCycleService>>,
    ) -> Result<Self, TriggerStoreError> {
        Self::with_signal_edge_state(connection, clock, driving_cycle_service, None)
    }

    /// Java `SqliteTriggerStore(Connection, Clock, DrivingCycleService,
    /// SignalEdgeState)`。
    pub fn with_signal_edge_state(
        connection: Connection,
        clock: Arc<dyn Clock>,
        driving_cycle_service: Option<Arc<dyn DrivingCycleService>>,
        signal_edge_state: Option<Arc<dyn SignalEdgeState>>,
    ) -> Result<Self, TriggerStoreError> {
        Self::with_information_center_port(
            connection,
            clock,
            driving_cycle_service,
            signal_edge_state,
            None,
        )
    }

    /// Java `SqliteTriggerStore(Connection, Clock, DrivingCycleService,
    /// SignalEdgeState, InformationCenterPort)`——聚合边沿仍取内存默认。
    pub fn with_information_center_port(
        connection: Connection,
        clock: Arc<dyn Clock>,
        driving_cycle_service: Option<Arc<dyn DrivingCycleService>>,
        signal_edge_state: Option<Arc<dyn SignalEdgeState>>,
        information_center_port: Option<Arc<dyn InformationCenterPort + Send + Sync>>,
    ) -> Result<Self, TriggerStoreError> {
        Self::with_collaborators(
            connection,
            clock,
            driving_cycle_service,
            signal_edge_state,
            information_center_port,
            Some(Arc::new(InMemoryAggregateEdgeState::new())),
        )
    }

    /// Java 全参构造器（`AggregateEdgeState` 可显式缺省——None 时
    /// 纯信号 / 混合复合路径整体降级为不触发）。Java 的
    /// `DEFAULT_LEASE_MS`（null `leaseUntil` 的默认租约）随 trait 的
    /// 非 Option 签名一并不可表达。
    #[allow(clippy::too_many_arguments)]
    pub fn with_collaborators(
        connection: Connection,
        clock: Arc<dyn Clock>,
        driving_cycle_service: Option<Arc<dyn DrivingCycleService>>,
        signal_edge_state: Option<Arc<dyn SignalEdgeState>>,
        information_center_port: Option<Arc<dyn InformationCenterPort + Send + Sync>>,
        aggregate_edge_state: Option<Arc<dyn AggregateEdgeState>>,
    ) -> Result<Self, TriggerStoreError> {
        let init = |inner: &mut StoreInner| -> Result<(), TriggerStoreError> {
            let wrap = |err: TriggerStoreError| {
                TriggerStoreError::Backend(format!(
                    "failed to initialize SQLite trigger store: {err}"
                ))
            };
            schema::configure_pragmas(&inner.connection).map_err(wrap)?;
            schema::migrate(&inner.connection).map_err(wrap)?;
            super::materialize::snapshot_definitions_at_startup(inner).map_err(wrap)
        };
        let mut inner = StoreInner::new(connection);
        init(&mut inner)?;
        let store = Self {
            inner: Mutex::new(inner),
            clock,
            driving_cycle_service,
            signal_edge_state,
            information_center_port,
            aggregate_edge_state,
            composite_evaluator:
                crate::awareness::trigger::composite::CompositeConditionEvaluator::new(),
        };
        super::materialize::build_composite_event_baselines(&store).map_err(|err| match err {
            AwarenessError::Store(err) => err,
            other => TriggerStoreError::Backend(other.to_string()),
        })?;
        Ok(store)
    }

    /// Java `schemaVersion()`（版本载体是 `PRAGMA user_version`，design D5）。
    pub fn schema_version(&self) -> Result<i64, TriggerStoreError> {
        let inner = self.lock();
        schema::user_version(&inner.connection)
    }

    /// Java `reevaluateExpiredOccurrences(Instant)`——occurrence 事实过窗后
    /// 周期性重臂整表达式边沿（不产生 run；恒返回空表）。
    pub fn reevaluate_expired_occurrences(
        &self,
        now: DateTime<Utc>,
    ) -> Result<Vec<TriggerRun>, AwarenessError> {
        let mut inner = self.lock();
        super::materialize::reevaluate_expired_occurrences(self, &mut inner, now)
    }

    pub(super) fn lock(&self) -> MutexGuard<'_, StoreInner> {
        self.inner.lock().expect("trigger store lock")
    }

    fn now_ms(&self) -> i64 {
        self.clock.now().timestamp_millis()
    }
}

impl TriggerStore for SqliteTriggerStore {
    fn create_definition(
        &self,
        definition: &TriggerDefinition,
    ) -> Result<TriggerDefinition, AwarenessError> {
        require_non_blank(definition.trigger_id(), "triggerId")?;
        let now_ms = self.now_ms();
        let inner = self.lock();
        let created_at_ms = definition
            .created_at()
            .map(|at| at.timestamp_millis())
            .unwrap_or(now_ms);
        let updated_at_ms = definition
            .updated_at()
            .map(|at| at.timestamp_millis())
            .unwrap_or(now_ms);
        let revision = if definition.revision() > 0 {
            definition.revision()
        } else {
            1
        };
        let condition_data = SqliteCodec::encode_condition(definition.condition())?;
        let action_data = SqliteCodec::encode_action(definition.action())?;
        let result = inner.connection.execute(
            INSERT_DEFINITION,
            params![
                definition.trigger_id(),
                definition.owner_id(),
                definition.device_id(),
                definition.session_id(),
                definition.interaction_id(),
                definition.created_by(),
                definition.delivery_key(),
                definition.name(),
                condition_data,
                action_data,
                revision,
                definition.next_fire_at().map(|at| at.timestamp_millis()),
                definition.enabled(),
                created_at_ms,
                updated_at_ms,
                encode_metadata_key(definition.metadata().automation_key()),
                encode_metadata_key(definition.metadata().candidate_id()),
                encode_metadata_key(definition.metadata().idempotency_key()),
            ],
        );
        match result {
            Ok(_) => {}
            Err(err) if is_unique_violation(&err) => {
                return Err(TriggerStoreError::Backend(format!(
                    "trigger already exists: {}",
                    definition.trigger_id()
                ))
                .into());
            }
            Err(err) => {
                return Err(backend(
                    &format!("failed to create definition {}", definition.trigger_id()),
                    err,
                )
                .into());
            }
        }
        find_definition_on(&inner.connection, definition.trigger_id())?
            .ok_or_else(|| missing_persisted(definition.trigger_id()))
    }

    fn update_definition(
        &self,
        expected_revision: i64,
        definition: &TriggerDefinition,
    ) -> Result<TriggerDefinition, AwarenessError> {
        require_non_blank(definition.trigger_id(), "triggerId")?;
        let mut inner = self.lock();
        let previous = find_definition_on(&inner.connection, definition.trigger_id())?;
        let updated_at_ms = self.now_ms();
        let new_revision = expected_revision + 1;
        let condition_data = SqliteCodec::encode_condition(definition.condition())?;
        let action_data = SqliteCodec::encode_action(definition.action())?;
        let affected = inner
            .connection
            .execute(
                UPDATE_DEFINITION,
                params![
                    definition.owner_id(),
                    definition.device_id(),
                    definition.session_id(),
                    definition.interaction_id(),
                    definition.created_by(),
                    definition.delivery_key(),
                    definition.name(),
                    condition_data,
                    action_data,
                    definition.next_fire_at().map(|at| at.timestamp_millis()),
                    definition.enabled(),
                    encode_metadata_key(definition.metadata().automation_key()),
                    encode_metadata_key(definition.metadata().candidate_id()),
                    encode_metadata_key(definition.metadata().idempotency_key()),
                    updated_at_ms,
                    new_revision,
                    definition.trigger_id(),
                    expected_revision,
                ],
            )
            .map_err(|err| {
                backend(
                    &format!("failed to update definition {}", definition.trigger_id()),
                    err,
                )
            })?;
        if affected == 0 {
            // Java 此处抛的是裸 TriggerStoreException；Rust 按 T09 端口契约
            // 收敛为 RevisionConflict（消息保留 Java 原文）。
            return Err(TriggerStoreError::RevisionConflict(format!(
                "definition {} revision mismatch: expected {}",
                definition.trigger_id(),
                expected_revision
            ))
            .into());
        }
        // revision 递增令旧求值键退役：清掉陈旧运行态，重新启用从干净
        // 基线起步（Java 同语义）。
        if let Some(previous) = &previous {
            super::materialize::clear_composite_event_runtime(self, &mut inner, previous);
        }
        find_definition_on(&inner.connection, definition.trigger_id())?
            .ok_or_else(|| missing_persisted(definition.trigger_id()))
    }

    fn delete_definition(
        &self,
        trigger_id: &str,
        expected_revision: i64,
    ) -> Result<(), AwarenessError> {
        require_non_blank(trigger_id, "triggerId")?;
        let mut inner = self.lock();
        let previous = find_definition_on(&inner.connection, trigger_id)?;
        let tx = inner
            .connection
            .transaction()
            .map_err(|err| backend("failed to delete definition", err))?;
        let outcome = delete_definition_in_txn(&tx, trigger_id, expected_revision);
        match outcome {
            Ok(()) => tx
                .commit()
                .map_err(|err| backend("failed to delete definition", err))?,
            Err(err) => {
                // tx drop → 回滚（Java rollbackQuiet）。
                return Err(err);
            }
        }
        if let Some(previous) = &previous {
            super::materialize::clear_composite_event_runtime(self, &mut inner, previous);
        }
        Ok(())
    }

    fn find_definition(
        &self,
        trigger_id: &str,
    ) -> Result<Option<TriggerDefinition>, AwarenessError> {
        require_non_blank(trigger_id, "triggerId")?;
        let inner = self.lock();
        find_definition_on(&inner.connection, trigger_id)
    }

    fn list_definitions(
        &self,
        owner_id: &str,
        device_id: &str,
    ) -> Result<Vec<TriggerDefinition>, AwarenessError> {
        require_non_blank(owner_id, "ownerId")?;
        require_non_blank(device_id, "deviceId")?;
        let inner = self.lock();
        let mut stmt = inner
            .connection
            .prepare(SELECT_DEFINITIONS_BY_OWNER)
            .map_err(|err| backend("failed to list definitions", err))?;
        let rows = stmt
            .query_map(params![owner_id, device_id], read_definition_row)
            .map_err(|err| backend("failed to list definitions", err))?;
        let mut result = Vec::new();
        for row in rows {
            let row = row.map_err(|err| backend("failed to list definitions", err))?;
            result.push(map_definition_row(row)?);
        }
        Ok(result)
    }

    fn claim_due_occurrences(
        &self,
        now: DateTime<Utc>,
        limit: usize,
    ) -> Result<Vec<TriggerRun>, AwarenessError> {
        let now_ms = now.timestamp_millis();
        let mut inner = self.lock();
        let tx = inner
            .connection
            .transaction()
            .map_err(|err| backend("failed to claim due occurrences", err))?;
        let outcome = (|| -> Result<Vec<TriggerRun>, AwarenessError> {
            let mut due = Vec::new();
            {
                let mut stmt = tx
                    .prepare(SELECT_DUE_DEFINITIONS)
                    .map_err(|err| backend("failed to claim due occurrences", err))?;
                let rows = stmt
                    .query_map(params![now_ms, limit.max(1)], read_definition_row)
                    .map_err(|err| backend("failed to claim due occurrences", err))?;
                for row in rows {
                    let row = row.map_err(|err| backend("failed to claim due occurrences", err))?;
                    due.push(map_definition_row(row)?);
                }
            }
            let mut created = Vec::new();
            for def in &due {
                let Some(next_fire_at) = def.next_fire_at() else {
                    continue;
                };
                let condition = def.condition();
                let scheduled_at_ms = next_fire_at.timestamp_millis();
                let occurrence_key = scheduled_occurrence_key(
                    def.trigger_id(),
                    def.revision(),
                    scheduled_at_ms,
                    condition,
                );
                let action_data = SqliteCodec::encode_action(def.action())?;
                let inserted = try_insert_occurrence_run(
                    &tx,
                    def,
                    &action_data,
                    &occurrence_key,
                    scheduled_at_ms,
                    now_ms,
                )
                .map_err(|err| backend("failed to claim due occurrences", err))?;
                advance_next_fire_at(&tx, def, condition, scheduled_at_ms, now_ms)?;
                if inserted {
                    created.push(
                        read_run_by_occurrence_key(&tx, &occurrence_key)?
                            .ok_or_else(|| missing_occurrence(&occurrence_key))?,
                    );
                }
            }
            Ok(created)
        })();
        match outcome {
            Ok(created) => {
                tx.commit()
                    .map_err(|err| backend("failed to claim due occurrences", err))?;
                Ok(created)
            }
            Err(err) => Err(err),
        }
    }

    fn create_manual_run(
        &self,
        trigger_id: &str,
        request_id: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        require_non_blank(trigger_id, "triggerId")?;
        require_non_blank(request_id, "requestId")?;
        let inner = self.lock();
        let def = find_definition_on(&inner.connection, trigger_id)?.ok_or_else(|| {
            TriggerStoreError::Backend(format!("trigger not found: {trigger_id}"))
        })?;
        let occurrence_key = manual_occurrence_key(trigger_id, request_id);
        let now_ms = self.now_ms();
        let run_id = uuid::Uuid::new_v4().to_string();
        let action_data = SqliteCodec::encode_action(def.action())?;
        let result = inner.connection.execute(
            INSERT_RUN,
            params![
                run_id,
                trigger_id,
                occurrence_key,
                def.owner_id(),
                def.device_id(),
                action_data,
                status_name(TriggerRunStatus::Accepted),
                1,
                true,
                now_ms,
                None::<i64>,
                None::<i64>,
                None::<i64>,
                None::<String>,
                None::<String>,
                None::<String>,
                None::<String>,
                None::<i64>,
                None::<String>,
                now_ms,
            ],
        );
        match result {
            Ok(_) => {}
            Err(err) if is_unique_violation(&err) => {
                return Err(TriggerStoreError::Backend(format!(
                    "manual run already exists for occurrence: {occurrence_key}"
                ))
                .into());
            }
            Err(err) => {
                return Err(backend(
                    &format!("failed to create manual run for {trigger_id}"),
                    err,
                )
                .into());
            }
        }
        read_run_on(&inner.connection, &run_id)?.ok_or_else(|| {
            TriggerStoreError::Backend(format!("manual run {run_id} was not persisted")).into()
        })
    }

    fn materialize_event(
        &self,
        event: &crate::awareness::information::InformationEvent,
        limit: usize,
    ) -> Result<Vec<TriggerRun>, AwarenessError> {
        let mut inner = self.lock();
        super::materialize::materialize_event(self, &mut inner, event, limit)
    }

    fn materialize_signal(
        &self,
        device_id: &str,
        signal_values: &std::collections::HashMap<String, serde_json::Value>,
        observed_at: DateTime<Utc>,
        limit: usize,
    ) -> Result<Vec<TriggerRun>, AwarenessError> {
        require_non_blank(device_id, "deviceId")?;
        let mut inner = self.lock();
        super::materialize::materialize_signal(
            self,
            &mut inner,
            device_id,
            signal_values,
            observed_at,
            limit,
        )
    }

    fn required_signal_uris(&self, device_id: &str) -> Result<HashSet<String>, AwarenessError> {
        require_non_blank(device_id, "deviceId")?;
        let inner = self.lock();
        super::materialize::required_signal_uris(&inner, device_id)
    }

    fn claim_accepted_runs(
        &self,
        worker_id: &str,
        lease_until: DateTime<Utc>,
        limit: usize,
    ) -> Result<Vec<TriggerRun>, AwarenessError> {
        require_non_blank(worker_id, "workerId")?;
        let now_ms = self.now_ms();
        let lease_ms = lease_until.timestamp_millis();
        let inner = self.lock();
        let mut run_ids = Vec::new();
        {
            let mut stmt = inner
                .connection
                .prepare(SELECT_ACCEPTED_RUN_IDS)
                .map_err(|err| backend("failed to select accepted runs", err))?;
            let rows = stmt
                .query_map(
                    params![status_name(TriggerRunStatus::Accepted), limit.max(1)],
                    |row| row.get::<_, String>("run_id"),
                )
                .map_err(|err| backend("failed to select accepted runs", err))?;
            for run_id in rows {
                run_ids.push(run_id.map_err(|err| backend("failed to select accepted runs", err))?);
            }
        }
        let mut claimed = Vec::new();
        for run_id in &run_ids {
            let fencing_token = uuid::Uuid::new_v4().to_string();
            let affected = inner
                .connection
                .execute(
                    CLAIM_RUN,
                    params![worker_id, fencing_token, now_ms, lease_ms, run_id],
                )
                .map_err(|err| backend(&format!("failed to claim run {run_id}"), err))?;
            if affected == 1 {
                claimed.push(read_run_on(&inner.connection, run_id)?.ok_or_else(|| {
                    TriggerStoreError::Backend(format!("claimed run {run_id} disappeared"))
                })?);
            }
        }
        Ok(claimed)
    }

    fn mark_running(
        &self,
        run_id: &str,
        fencing_token: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        require_non_blank(run_id, "runId")?;
        require_non_blank(fencing_token, "fencingToken")?;
        let now_ms = self.now_ms();
        let inner = self.lock();
        let affected = inner
            .connection
            .execute(MARK_RUNNING, params![now_ms, run_id, fencing_token])
            .map_err(|err| backend(&format!("failed to mark running {run_id}"), err))?;
        if affected == 0 {
            return Err(TriggerStoreError::Backend(format!(
                "markRunning rejected: run {run_id} not CLAIMED or fencing token mismatch"
            ))
            .into());
        }
        read_run_on(&inner.connection, run_id)?
            .ok_or_else(|| TriggerStoreError::Backend(format!("run {run_id} disappeared")).into())
    }

    fn finish_succeeded(
        &self,
        run_id: &str,
        fencing_token: &str,
        output: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        self.finish(
            run_id,
            fencing_token,
            output,
            None,
            FINISH_SUCCEEDED,
            "finishSucceeded",
        )
    }

    fn finish_succeeded_with_route(
        &self,
        run_id: &str,
        fencing_token: &str,
        output: &str,
        route_path: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        self.finish(
            run_id,
            fencing_token,
            output,
            Some(route_path),
            FINISH_SUCCEEDED,
            "finishSucceeded",
        )
    }

    fn finish_failed(
        &self,
        run_id: &str,
        fencing_token: &str,
        error: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        self.finish(
            run_id,
            fencing_token,
            error,
            None,
            FINISH_FAILED,
            "finishFailed",
        )
    }

    fn finish_failed_with_route(
        &self,
        run_id: &str,
        fencing_token: &str,
        error: &str,
        route_path: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        self.finish(
            run_id,
            fencing_token,
            error,
            Some(route_path),
            FINISH_FAILED,
            "finishFailed",
        )
    }

    fn finish_timed_out(
        &self,
        run_id: &str,
        fencing_token: &str,
        error: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        self.finish(
            run_id,
            fencing_token,
            error,
            None,
            FINISH_TIMED_OUT,
            "finishTimedOut",
        )
    }

    fn finish_timed_out_with_route(
        &self,
        run_id: &str,
        fencing_token: &str,
        error: &str,
        route_path: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        self.finish(
            run_id,
            fencing_token,
            error,
            Some(route_path),
            FINISH_TIMED_OUT,
            "finishTimedOut",
        )
    }

    fn schedule_retry(
        &self,
        run_id: &str,
        fencing_token: &str,
        next_attempt_at: DateTime<Utc>,
        error: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        require_non_blank(run_id, "runId")?;
        require_non_blank(fencing_token, "fencingToken")?;
        // Java 此处另有未使用的 nowMs 局部（SCHEDULE_RETRY 不带时间戳）。
        let next_ms = next_attempt_at.timestamp_millis();
        let inner = self.lock();
        let affected = inner
            .connection
            .execute(
                SCHEDULE_RETRY,
                params![next_ms, error, run_id, fencing_token],
            )
            .map_err(|err| backend(&format!("failed to schedule retry for {run_id}"), err))?;
        if affected == 0 {
            return Err(TriggerStoreError::Backend(format!(
                "scheduleRetry rejected: run {run_id} not RUNNING or fencing token mismatch"
            ))
            .into());
        }
        read_run_on(&inner.connection, run_id)?
            .ok_or_else(|| TriggerStoreError::Backend(format!("run {run_id} disappeared")).into())
    }

    fn cancel_accepted_or_retrying(&self, run_id: &str) -> Result<TriggerRun, AwarenessError> {
        require_non_blank(run_id, "runId")?;
        let now_ms = self.now_ms();
        let inner = self.lock();
        let affected = inner
            .connection
            .execute(CANCEL_RUN, params![now_ms, run_id])
            .map_err(|err| backend(&format!("failed to cancel {run_id}"), err))?;
        if affected == 0 {
            return Err(TriggerStoreError::Backend(format!(
                "cancel rejected: run {run_id} not in ACCEPTED or RETRY_WAITING"
            ))
            .into());
        }
        read_run_on(&inner.connection, run_id)?
            .ok_or_else(|| TriggerStoreError::Backend(format!("run {run_id} disappeared")).into())
    }

    fn recover_expired_runs(&self, now: DateTime<Utc>) -> Result<Vec<TriggerRun>, AwarenessError> {
        let now_ms = now.timestamp_millis();
        let inner = self.lock();
        let mut run_ids = Vec::new();
        {
            let mut stmt = inner
                .connection
                .prepare(RECOVER_RUNS)
                .map_err(|err| backend("failed to recover expired runs", err))?;
            let rows = stmt
                .query_map(params![now_ms, now_ms], |row| row.get::<_, String>(0))
                .map_err(|err| backend("failed to recover expired runs", err))?;
            for run_id in rows {
                run_ids.push(run_id.map_err(|err| backend("failed to recover expired runs", err))?);
            }
        }
        let mut recovered = Vec::new();
        for run_id in &run_ids {
            recovered.push(read_run_on(&inner.connection, run_id)?.ok_or_else(|| {
                TriggerStoreError::Backend("recovered run disappeared".to_owned())
            })?);
        }
        Ok(recovered)
    }

    fn list_runs(&self, trigger_id: &str, limit: usize) -> Result<Vec<TriggerRun>, AwarenessError> {
        require_non_blank(trigger_id, "triggerId")?;
        let inner = self.lock();
        let mut stmt = inner
            .connection
            .prepare(SELECT_RUNS_BY_TRIGGER)
            .map_err(|err| backend(&format!("failed to list runs for {trigger_id}"), err))?;
        let rows = stmt
            .query_map(params![trigger_id, limit.max(1)], read_run_row)
            .map_err(|err| backend(&format!("failed to list runs for {trigger_id}"), err))?;
        let mut result = Vec::new();
        for row in rows {
            let row =
                row.map_err(|err| backend(&format!("failed to list runs for {trigger_id}"), err))?;
            result.push(map_run_row(row)?);
        }
        Ok(result)
    }

    fn earliest_next_fire_at(&self) -> Result<Option<DateTime<Utc>>, AwarenessError> {
        let inner = self.lock();
        let earliest: Option<i64> = inner
            .connection
            .query_row(SELECT_EARLIEST_NEXT_FIRE, [], |row| {
                row.get::<_, Option<i64>>("earliest")
            })
            .optional()
            .map_err(|err| backend("failed to read earliest next fire time", err))?
            .flatten();
        Ok(earliest.and_then(instant_from_ms))
    }

    fn find_run(&self, run_id: &str) -> Result<Option<TriggerRun>, AwarenessError> {
        require_non_blank(run_id, "runId")?;
        let inner = self.lock();
        read_run_on(&inner.connection, run_id)
    }

    fn finish_canceled(
        &self,
        run_id: &str,
        fencing_token: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        require_non_blank(run_id, "runId")?;
        require_non_blank(fencing_token, "fencingToken")?;
        let now_ms = self.now_ms();
        let inner = self.lock();
        let affected = inner
            .connection
            .execute(FINISH_CANCELED, params![now_ms, run_id, fencing_token])
            .map_err(|err| backend(&format!("failed to finishCanceled {run_id}"), err))?;
        if affected == 0 {
            return Err(TriggerStoreError::Backend(format!(
                "finishCanceled rejected: run {run_id} not RUNNING or fencing token mismatch"
            ))
            .into());
        }
        read_run_on(&inner.connection, run_id)?
            .ok_or_else(|| TriggerStoreError::Backend(format!("run {run_id} disappeared")).into())
    }

    fn append_delivery_event(
        &self,
        owner_id: &str,
        device_id: &str,
        trigger_id: &str,
        run_id: &str,
        type_: &str,
        payload: &str,
        occurred_at: DateTime<Utc>,
    ) -> Result<TriggerDeliveryEvent, AwarenessError> {
        require_non_blank(owner_id, "ownerId")?;
        require_non_blank(device_id, "deviceId")?;
        require_non_blank(trigger_id, "triggerId")?;
        require_non_blank(run_id, "runId")?;
        require_non_blank(type_, "type")?;
        let occurred_at_ms = occurred_at.timestamp_millis();
        let mut inner = self.lock();
        let tx = inner
            .connection
            .transaction()
            .map_err(|err| backend("failed to append delivery event", err))?;
        let outcome = (|| -> Result<i64, AwarenessError> {
            let owner: Option<i64> = tx
                .query_row(
                    SELECT_EVENT_OWNER,
                    params![trigger_id, run_id, owner_id, device_id],
                    |row| row.get::<_, i64>(0),
                )
                .optional()
                .map_err(|err| backend("failed to append delivery event", err))?;
            if owner.is_none() {
                return Err(TriggerStoreError::Backend(format!(
                    "trigger or run not found: {trigger_id}/{run_id}"
                ))
                .into());
            }
            tx.execute(
                INSERT_DELIVERY_EVENT,
                params![
                    owner_id,
                    device_id,
                    trigger_id,
                    run_id,
                    type_,
                    if payload.is_empty() {
                        None
                    } else {
                        Some(payload)
                    },
                    occurred_at_ms,
                ],
            )
            .map_err(|err| backend("failed to append delivery event", err))?;
            let event_id = tx
                .query_row("SELECT last_insert_rowid()", [], |row| row.get::<_, i64>(0))
                .map_err(|err| backend("delivery event key not generated", err))?;
            Ok(event_id)
        })();
        let event_id = match outcome {
            Ok(event_id) => event_id,
            Err(err) => return Err(err),
        };
        tx.commit()
            .map_err(|err| backend("failed to append delivery event", err))?;
        Ok(TriggerDeliveryEvent::new(
            event_id,
            owner_id,
            device_id,
            trigger_id,
            run_id,
            type_,
            payload,
            occurred_at,
        ))
    }

    fn read_delivery_events_after(
        &self,
        owner_id: &str,
        device_id: &str,
        after_event_id: i64,
        limit: usize,
    ) -> Result<Vec<TriggerDeliveryEvent>, AwarenessError> {
        require_non_blank(owner_id, "ownerId")?;
        require_non_blank(device_id, "deviceId")?;
        let inner = self.lock();
        let mut stmt = inner
            .connection
            .prepare(SELECT_DELIVERY_EVENTS_AFTER)
            .map_err(|err| backend("failed to read delivery events", err))?;
        let rows = stmt
            .query_map(
                params![owner_id, device_id, after_event_id, limit.max(1)],
                |row| {
                    let event_id: i64 = row.get("event_id")?;
                    let row_owner_id: String = row.get("owner_id")?;
                    let row_device_id: String = row.get("device_id")?;
                    let row_trigger_id: String = row.get("trigger_id")?;
                    let row_run_id: String = row.get("run_id")?;
                    let row_type: String = row.get("type")?;
                    let row_payload: Option<String> = row.get("payload")?;
                    let occurred_at_ms: Option<i64> = row.get("occurred_at_ms")?;
                    Ok(TriggerDeliveryEvent::new(
                        event_id,
                        &row_owner_id,
                        &row_device_id,
                        &row_trigger_id,
                        &row_run_id,
                        &row_type,
                        row_payload.as_deref().unwrap_or(""),
                        instant_from_ms(occurred_at_ms.unwrap_or_default())
                            .unwrap_or_else(default_instant),
                    ))
                },
            )
            .map_err(|err| backend("failed to read delivery events", err))?;
        let mut result = Vec::new();
        for row in rows {
            result.push(row.map_err(|err| backend("failed to read delivery events", err))?);
        }
        Ok(result)
    }
}

impl SqliteTriggerStore {
    /// Java 私有 `finish(...)`——三个终态 SQL 共用的条件更新。
    fn finish(
        &self,
        run_id: &str,
        fencing_token: &str,
        payload: &str,
        route_path: Option<&str>,
        sql: &str,
        operation: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        require_non_blank(run_id, "runId")?;
        require_non_blank(fencing_token, "fencingToken")?;
        let now_ms = self.now_ms();
        let inner = self.lock();
        let affected = inner
            .connection
            .execute(
                sql,
                params![now_ms, payload, route_path, run_id, fencing_token],
            )
            .map_err(|err| backend(&format!("failed to {operation} {run_id}"), err))?;
        if affected == 0 {
            return Err(TriggerStoreError::Backend(format!(
                "{operation} rejected: run {run_id} not RUNNING or fencing token mismatch"
            ))
            .into());
        }
        read_run_on(&inner.connection, run_id)?
            .ok_or_else(|| TriggerStoreError::Backend(format!("run {run_id} disappeared")).into())
    }
}

/// Java `deleteDefinition` 的事务体（连接方负责 commit/rollback）。
fn delete_definition_in_txn(
    tx: &Transaction<'_>,
    trigger_id: &str,
    expected_revision: i64,
) -> Result<(), AwarenessError> {
    let revision: Option<i64> = tx
        .query_row(SELECT_DEFINITION_REVISION, params![trigger_id], |row| {
            row.get::<_, i64>(0)
        })
        .optional()
        .map_err(|err| backend("failed to delete definition", err))?;
    match revision {
        None => {
            return Err(
                TriggerStoreError::Backend(format!("definition not found: {trigger_id}")).into(),
            );
        }
        Some(actual) if actual != expected_revision => {
            return Err(TriggerStoreError::RevisionConflict(format!(
                "definition {trigger_id} revision mismatch: expected {expected_revision}"
            ))
            .into());
        }
        Some(_) => {}
    }
    tx.execute(DELETE_DELIVERY_EVENTS_BY_TRIGGER, params![trigger_id])
        .map_err(|err| backend("failed to delete definition", err))?;
    tx.execute(DELETE_RUNS_BY_TRIGGER, params![trigger_id])
        .map_err(|err| backend("failed to delete definition", err))?;
    let affected = tx
        .execute(DELETE_DEFINITION, params![trigger_id, expected_revision])
        .map_err(|err| backend("failed to delete definition", err))?;
    if affected == 0 {
        return Err(TriggerStoreError::RevisionConflict(format!(
            "definition {trigger_id} revision mismatch: expected {expected_revision}"
        ))
        .into());
    }
    Ok(())
}

/// Java `tryInsertOccurrenceRun`——唯一键冲突 → `Ok(false)`（幂等跳过）；
/// 其余 SQL 错误原样上抛，由调用方按各自语境包装（claim / event /
/// signal 三处的 Java 消息不同）。`action_data` 由调用方预先编码。
pub(super) fn try_insert_occurrence_run(
    conn: &Connection,
    def: &TriggerDefinition,
    action_data: &str,
    occurrence_key: &str,
    scheduled_at_ms: i64,
    now_ms: i64,
) -> Result<bool, rusqlite::Error> {
    let run_id = uuid::Uuid::new_v4().to_string();
    let result = conn.execute(
        INSERT_RUN,
        params![
            run_id,
            def.trigger_id(),
            occurrence_key,
            def.owner_id(),
            def.device_id(),
            action_data,
            status_name(TriggerRunStatus::Accepted),
            1,
            false,
            scheduled_at_ms,
            None::<i64>,
            None::<i64>,
            None::<i64>,
            None::<String>,
            None::<String>,
            None::<String>,
            None::<String>,
            None::<i64>,
            None::<String>,
            now_ms,
        ],
    );
    match result {
        Ok(_) => Ok(true),
        Err(err) if is_unique_violation(&err) => Ok(false),
        Err(err) => Err(err),
    }
}

/// Java `advanceNextFireAt`——Once 单发后禁用；FixedInterval 追赶 + 上限；
/// Calendar 重算；其余类型报错（整个 claim 事务回滚）。
fn advance_next_fire_at(
    conn: &Connection,
    def: &TriggerDefinition,
    condition: &TriggerCondition,
    current_scheduled_at_ms: i64,
    now_ms: i64,
) -> Result<(), AwarenessError> {
    let next_fire_at_ms: Option<i64>;
    let enabled: bool;
    let calendar: bool;
    match condition {
        TriggerCondition::Once { .. } => {
            next_fire_at_ms = None;
            enabled = false;
            calendar = false;
        }
        TriggerCondition::FixedInterval {
            interval_ms,
            max_iterations,
            ..
        } => {
            let interval_ms = *interval_ms;
            let mut next_ms = current_scheduled_at_ms + interval_ms;
            if next_ms <= now_ms {
                let behind = now_ms - next_ms;
                let steps = behind / interval_ms + 1;
                next_ms += steps * interval_ms;
            }
            let materialized = count_runs_for_prefix(conn, def.trigger_id(), def.revision())?;
            match max_iterations {
                Some(max_iter) if materialized >= *max_iter => {
                    next_fire_at_ms = None;
                    enabled = false;
                }
                _ => {
                    next_fire_at_ms = Some(next_ms);
                    enabled = true;
                }
            }
            calendar = false;
        }
        TriggerCondition::Calendar { schedule } => {
            let now = instant_from_ms(now_ms).unwrap_or_else(default_instant);
            next_fire_at_ms = schedule
                .next_occurrence(&now)
                .map(|at| at.timestamp_millis());
            enabled = true;
            calendar = true;
        }
        other => {
            return Err(TriggerStoreError::Backend(format!(
                "unsupported condition: {}",
                crate::awareness::trigger::composite::java_type_name(other)
            ))
            .into());
        }
    }
    let affected = if calendar {
        conn.execute(
            UPDATE_CALENDAR_DEFINITION_NEXT_FIRE,
            params![
                next_fire_at_ms,
                enabled,
                now_ms,
                def.trigger_id(),
                def.revision(),
                current_scheduled_at_ms,
            ],
        )
    } else {
        conn.execute(
            UPDATE_DEFINITION_NEXT_FIRE,
            params![next_fire_at_ms, enabled, now_ms, def.trigger_id()],
        )
    }
    // SQL 失败在 Java 侧上抛给 claimDueOccurrences 的 catch（"failed to
    // claim due occurrences"）；affected == 0 才是推进被拒。
    .map_err(|err| backend("failed to claim due occurrences", err))?;
    if affected != 1 {
        return Err(TriggerStoreError::Backend(format!(
            "calendar next fire advancement rejected for trigger {}",
            def.trigger_id()
        ))
        .into());
    }
    Ok(())
}

fn count_runs_for_prefix(
    conn: &Connection,
    trigger_id: &str,
    revision: i64,
) -> Result<i64, AwarenessError> {
    let prefix = format!("{trigger_id}{OCCURRENCE_SEPARATOR}{revision}{OCCURRENCE_SEPARATOR}");
    let count: i64 = conn
        .query_row(COUNT_RUNS_BY_PREFIX, params![prefix], |row| row.get(0))
        .map_err(|err| backend("failed to count runs by prefix", err))?;
    Ok(count)
}

fn find_definition_on(
    conn: &Connection,
    trigger_id: &str,
) -> Result<Option<TriggerDefinition>, AwarenessError> {
    let row: Option<DefinitionRow> = conn
        .query_row(SELECT_DEFINITION, params![trigger_id], read_definition_row)
        .optional()
        .map_err(|err| backend(&format!("failed to read definition {trigger_id}"), err))?;
    match row {
        Some(row) => Ok(Some(map_definition_row(row)?)),
        None => Ok(None),
    }
}

fn read_run_on(conn: &Connection, run_id: &str) -> Result<Option<TriggerRun>, AwarenessError> {
    let row: Option<RunRow> = conn
        .query_row(SELECT_RUN, params![run_id], read_run_row)
        .optional()
        .map_err(|err| backend(&format!("failed to read run {run_id}"), err))?;
    match row {
        Some(row) => Ok(Some(map_run_row(row)?)),
        None => Ok(None),
    }
}

pub(super) fn read_run_by_occurrence_key(
    conn: &Connection,
    occurrence_key: &str,
) -> Result<Option<TriggerRun>, AwarenessError> {
    let row: Option<RunRow> = conn
        .query_row(
            SELECT_RUN_BY_OCCURRENCE,
            params![occurrence_key],
            read_run_row,
        )
        .optional()
        .map_err(|err| {
            backend(
                &format!("failed to read run by occurrence {occurrence_key}"),
                err,
            )
        })?;
    match row {
        Some(row) => Ok(Some(map_run_row(row)?)),
        None => Ok(None),
    }
}

/// Java `listAllEnabledDefinitions`（包内可见）。
pub(super) fn list_all_enabled_definitions(
    conn: &Connection,
) -> Result<Vec<TriggerDefinition>, AwarenessError> {
    let mut stmt = conn
        .prepare(SELECT_ALL_ENABLED_DEFINITIONS)
        .map_err(|err| backend("failed to list enabled definitions", err))?;
    let rows = stmt
        .query_map([], read_definition_row)
        .map_err(|err| backend("failed to list enabled definitions", err))?;
    let mut result = Vec::new();
    for row in rows {
        let row = row.map_err(|err| backend("failed to list enabled definitions", err))?;
        result.push(map_definition_row(row)?);
    }
    Ok(result)
}

// ---------- 行读取与映射（codec 错误在 rusqlite 闭包之外解码） ----------

struct DefinitionRow {
    trigger_id: String,
    owner_id: String,
    device_id: String,
    session_id: Option<String>,
    interaction_id: Option<String>,
    created_by: Option<String>,
    delivery_key: Option<String>,
    name: Option<String>,
    condition_data: String,
    action_data: String,
    revision: i64,
    next_fire_at_ms: Option<i64>,
    enabled: bool,
    created_at_ms: i64,
    updated_at_ms: i64,
    automation_key: Option<String>,
    candidate_id: Option<String>,
    idempotency_key: Option<String>,
}

fn read_definition_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DefinitionRow> {
    Ok(DefinitionRow {
        trigger_id: row.get("trigger_id")?,
        owner_id: row.get("owner_id")?,
        device_id: row.get("device_id")?,
        session_id: row.get::<_, Option<String>>("session_id")?,
        interaction_id: row.get::<_, Option<String>>("interaction_id")?,
        created_by: row.get::<_, Option<String>>("created_by")?,
        delivery_key: row.get::<_, Option<String>>("delivery_key")?,
        name: row.get::<_, Option<String>>("name")?,
        condition_data: row.get("condition_data")?,
        action_data: row.get("action_data")?,
        revision: row.get("revision")?,
        next_fire_at_ms: row.get("next_fire_at_ms")?,
        enabled: row.get::<_, i64>("enabled")? == 1,
        created_at_ms: row.get("created_at_ms")?,
        updated_at_ms: row.get("updated_at_ms")?,
        automation_key: read_nullable_string(row, "automation_key")?,
        candidate_id: read_nullable_string(row, "candidate_id")?,
        idempotency_key: read_nullable_string(row, "idempotency_key")?,
    })
}

fn map_definition_row(row: DefinitionRow) -> Result<TriggerDefinition, AwarenessError> {
    let condition = SqliteCodec::decode_condition(&row.condition_data)?;
    let action = SqliteCodec::decode_action(&row.action_data)?;
    let metadata =
        TriggerDefinitionMetadata::new(row.automation_key, row.candidate_id, row.idempotency_key)?;
    Ok(TriggerDefinition::builder()
        .trigger_id(row.trigger_id)
        .owner_id(row.owner_id)
        .device_id(row.device_id)
        .session_id(row.session_id.unwrap_or_default())
        .interaction_id(row.interaction_id.unwrap_or_default())
        .created_by(row.created_by.unwrap_or_default())
        .delivery_key(row.delivery_key.unwrap_or_default())
        .name(row.name.unwrap_or_default())
        .condition(condition)
        .action(action)
        .revision(row.revision)
        .next_fire_at(row.next_fire_at_ms.and_then(instant_from_ms))
        .enabled(row.enabled)
        .created_at(instant_from_ms(row.created_at_ms))
        .updated_at(instant_from_ms(row.updated_at_ms))
        .metadata(Some(metadata))
        .build())
}

struct RunRow {
    run_id: String,
    trigger_id: String,
    occurrence_key: String,
    owner_id: String,
    device_id: String,
    action_data: String,
    status: String,
    attempt: i32,
    manual: bool,
    scheduled_at_ms: Option<i64>,
    claimed_at_ms: Option<i64>,
    started_at_ms: Option<i64>,
    finished_at_ms: Option<i64>,
    worker_id: Option<String>,
    fencing_token: Option<String>,
    error_message: Option<String>,
    route_path: Option<String>,
    output: Option<String>,
}

fn read_run_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RunRow> {
    Ok(RunRow {
        run_id: row.get("run_id")?,
        trigger_id: row.get("trigger_id")?,
        occurrence_key: row.get("occurrence_key")?,
        owner_id: row.get("owner_id")?,
        device_id: row.get("device_id")?,
        action_data: row.get("action_data")?,
        status: row.get("status")?,
        attempt: row.get("attempt")?,
        manual: row.get::<_, i64>("manual")? == 1,
        scheduled_at_ms: row.get("scheduled_at_ms")?,
        claimed_at_ms: row.get("claimed_at_ms")?,
        started_at_ms: row.get("started_at_ms")?,
        finished_at_ms: row.get("finished_at_ms")?,
        worker_id: row.get("worker_id")?,
        fencing_token: row.get("fencing_token")?,
        error_message: row.get("error_message")?,
        route_path: row.get("route_path")?,
        output: row.get("output")?,
    })
}

fn map_run_row(row: RunRow) -> Result<TriggerRun, AwarenessError> {
    let action = SqliteCodec::decode_action(&row.action_data)?;
    Ok(TriggerRun::new(
        &row.run_id,
        &row.trigger_id,
        &row.occurrence_key,
        &row.owner_id,
        &row.device_id,
        action,
        status_from_name(&row.status)?,
        row.attempt,
        row.manual,
        // scheduled_at_ms 列在建表口径下恒非空（物化/认领路径都写值）。
        instant_from_ms(row.scheduled_at_ms.unwrap_or_default()).unwrap_or_else(default_instant),
        row.claimed_at_ms.and_then(instant_from_ms),
        row.started_at_ms.and_then(instant_from_ms),
        row.finished_at_ms.and_then(instant_from_ms),
        row.worker_id,
        row.fencing_token,
        row.error_message,
    )
    .with_route_path(row.route_path)
    .with_output(row.output))
}

// ---------- occurrence keys ----------

pub(super) fn event_occurrence_key(event_id: &str, trigger_id: &str) -> String {
    format!("event{OCCURRENCE_SEPARATOR}{event_id}{OCCURRENCE_SEPARATOR}{trigger_id}")
}

pub(super) fn signal_occurrence_key(
    trigger_id: &str,
    signal_uri: &str,
    observed_at_ms: i64,
) -> String {
    format!("signal{OCCURRENCE_SEPARATOR}{trigger_id}{OCCURRENCE_SEPARATOR}{signal_uri}{OCCURRENCE_SEPARATOR}{observed_at_ms}")
}

pub(super) fn composite_occurrence_key(
    trigger_id: &str,
    revision: i64,
    observed_at_ms: i64,
) -> String {
    format!("composite{OCCURRENCE_SEPARATOR}{trigger_id}{OCCURRENCE_SEPARATOR}{revision}{OCCURRENCE_SEPARATOR}{observed_at_ms}")
}

fn manual_occurrence_key(trigger_id: &str, request_id: &str) -> String {
    format!("{trigger_id}{OCCURRENCE_SEPARATOR}{MANUAL_OCCURRENCE_TAG}{OCCURRENCE_SEPARATOR}{request_id}")
}

fn scheduled_occurrence_key(
    trigger_id: &str,
    revision: i64,
    scheduled_at_ms: i64,
    condition: &TriggerCondition,
) -> String {
    if matches!(condition, TriggerCondition::Calendar { .. }) {
        // Java 此分支刻意用 ":" 分隔（历史口径），保持字节一致。
        format!("calendar:{trigger_id}:{revision}:{scheduled_at_ms}")
    } else {
        format!(
            "{trigger_id}{OCCURRENCE_SEPARATOR}{revision}{OCCURRENCE_SEPARATOR}{scheduled_at_ms}"
        )
    }
}

// ---------- 小工具 ----------

fn status_name(status: TriggerRunStatus) -> &'static str {
    match status {
        TriggerRunStatus::Accepted => "ACCEPTED",
        TriggerRunStatus::Claimed => "CLAIMED",
        TriggerRunStatus::Running => "RUNNING",
        TriggerRunStatus::Succeeded => "SUCCEEDED",
        TriggerRunStatus::Failed => "FAILED",
        TriggerRunStatus::TimedOut => "TIMED_OUT",
        TriggerRunStatus::Canceled => "CANCELED",
        TriggerRunStatus::RetryWaiting => "RETRY_WAITING",
        TriggerRunStatus::Skipped => "SKIPPED",
    }
}

fn status_from_name(name: &str) -> Result<TriggerRunStatus, TriggerStoreError> {
    match name {
        "ACCEPTED" => Ok(TriggerRunStatus::Accepted),
        "CLAIMED" => Ok(TriggerRunStatus::Claimed),
        "RUNNING" => Ok(TriggerRunStatus::Running),
        "SUCCEEDED" => Ok(TriggerRunStatus::Succeeded),
        "FAILED" => Ok(TriggerRunStatus::Failed),
        "TIMED_OUT" => Ok(TriggerRunStatus::TimedOut),
        "CANCELED" => Ok(TriggerRunStatus::Canceled),
        "RETRY_WAITING" => Ok(TriggerRunStatus::RetryWaiting),
        "SKIPPED" => Ok(TriggerRunStatus::Skipped),
        other => Err(TriggerStoreError::Backend(format!(
            "unknown run status: {other}"
        ))),
    }
}

fn instant_from_ms(ms: i64) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp_millis(ms)
}

fn default_instant() -> DateTime<Utc> {
    DateTime::UNIX_EPOCH
}

fn encode_metadata_key(value: Option<&str>) -> Option<&str> {
    value.filter(|v| !v.trim().is_empty())
}

fn read_nullable_string(row: &rusqlite::Row<'_>, column: &str) -> rusqlite::Result<Option<String>> {
    let value: Option<String> = row.get(column)?;
    Ok(value.filter(|v| !v.trim().is_empty()))
}

/// 唯一约束违反的字符串嗅探（sqlite-jdbc 消息形状；runtime_lock 复用）。
pub(super) fn is_unique_violation(err: &rusqlite::Error) -> bool {
    err.to_string().to_lowercase().contains("unique constraint")
}

pub(super) fn backend(context: &str, err: rusqlite::Error) -> TriggerStoreError {
    TriggerStoreError::Backend(format!("{context}: {err}"))
}

/// Java `requireNonBlank`（`IllegalArgumentException` →
/// [`AwarenessError::InvalidContract`]；runtime_lock 构造器复用）。
pub(super) fn require_non_blank(value: &str, field: &str) -> Result<(), AwarenessError> {
    if value.trim().is_empty() {
        return Err(AwarenessError::InvalidContract(format!(
            "{field} must be non-blank"
        )));
    }
    Ok(())
}

fn missing_persisted(trigger_id: &str) -> AwarenessError {
    TriggerStoreError::Backend(format!("definition {trigger_id} was not persisted")).into()
}

fn missing_occurrence(occurrence_key: &str) -> AwarenessError {
    TriggerStoreError::Backend(format!("due occurrence {occurrence_key} was not persisted")).into()
}

#[cfg(all(test, feature = "awareness-sqlite"))]
#[path = "store_tests.rs"]
mod store_tests;
