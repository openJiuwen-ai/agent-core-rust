//! 触发器存储端口（Java `trigger.store` 包的 `TriggerStore` interface；
//! `TriggerStoreException` / `TriggerRevisionConflictException` 已按
//! design D4 并入 `awareness::errors`——见
//! [`TriggerStoreError`](crate::awareness::errors::TriggerStoreError)）。
//!
//! 端口语义（Java javadoc 原文要点）：
//! - 定义 CRUD 带乐观锁（`expectedRevision` 落后于库内当前值 →
//!   [`RevisionConflict`](crate::awareness::errors::TriggerStoreError::RevisionConflict)）；
//! - [`materialize_event`](TriggerStore::materialize_event) 以
//!   `event:{eventId}:trigger:{triggerId}` 为 occurrence key 幂等物化
//!   ACCEPTED run（同一事件绝不重复）；
//! - [`materialize_signal`](TriggerStore::materialize_signal) 消费
//!   `signal#triggerId#signalUri#observedAtMs` 幂等键 + 注入的信号边沿
//!   状态，施加 EDGE / PERIODIC / cooldown / sustainedFor 语义；
//! - [`earliest_next_fire_at`](TriggerStore::earliest_next_fire_at) 给
//!   时间源单一「何时醒」目标（enabled 行上的单次 `MIN(next_fire_at_ms)`
//!   索引查询）；
//! - [`required_signal_uris`](TriggerStore::required_signal_uris) 供轮询
//!   源把感知查询收敛到活跃定义真正依赖的 URI；
//! - 投递流（[`append_delivery_event`](TriggerStore::append_delivery_event)
//!   / [`read_delivery_events_after`](TriggerStore::read_delivery_events_after)）
//!   先于投递持久化、按 `Last-Event-ID` 游标重放。
//!
//! [`TriggerStore`]: Java 侧 `extends AutoCloseable`；Rust 不设 `close`
//! 方法——资源释放由具体实现（`SqliteTriggerStore`，T11）的 `Drop` 承担。
//!
//! `Send + Sync` 上界沿用仓内并发 port 惯例（T16 的 `TriggerRuntime` 在
//! tokio 任务间共享 store 实例）。全部方法 `&self` + 引用参数，天然
//! object safe（T16 以 `Box<dyn TriggerStore>` 持有）。

use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet};

use crate::awareness::errors::AwarenessError;
use crate::awareness::information::InformationEvent;
use crate::awareness::trigger::model::{TriggerDefinition, TriggerDeliveryEvent, TriggerRun};

pub mod testing;

// SQLite 持久化（T10 起）：codec / schema / store（T11）/ runtime lock（T12）
// 全树随 `awareness-sqlite` 刀出图（design D6；领域表内聚，先例
// `SqliteSessionStore`——见 crate::awareness 门面注释）。
#[cfg(feature = "awareness-sqlite")]
pub mod sqlite;

/// 触发器存储端口（Java `TriggerStore` interface，25 方法 + 3 个带
/// `routePath` 的 default 重载）。
///
/// Java 的 `RuntimeException` 层次 → `Result` 的 [`AwarenessError`]
/// （`TriggerStoreException` → `Store(Backend)`、
/// `TriggerRevisionConflictException` → `Store(RevisionConflict)`）。
pub trait TriggerStore: Send + Sync {
    /// Java `createDefinition`——落库并返回带生成字段（revision 等）的定义。
    fn create_definition(
        &self,
        definition: &TriggerDefinition,
    ) -> Result<TriggerDefinition, AwarenessError>;

    /// Java `updateDefinition(expectedRevision, definition)`——乐观锁更新，
    /// revision 落后 → [`TriggerStoreError::RevisionConflict`]。
    fn update_definition(
        &self,
        expected_revision: i64,
        definition: &TriggerDefinition,
    ) -> Result<TriggerDefinition, AwarenessError>;

    /// Java `deleteDefinition`——物理删除定义及其全部 run 与投递历史。
    fn delete_definition(
        &self,
        trigger_id: &str,
        expected_revision: i64,
    ) -> Result<(), AwarenessError>;

    /// Java `findDefinition`。
    fn find_definition(
        &self,
        trigger_id: &str,
    ) -> Result<Option<TriggerDefinition>, AwarenessError>;

    /// Java `listDefinitions(ownerId, deviceId)`。
    fn list_definitions(
        &self,
        owner_id: &str,
        device_id: &str,
    ) -> Result<Vec<TriggerDefinition>, AwarenessError>;

    /// Java `claimDueOccurrences(now, limit)`——到点 occurrence 的
    /// ACCEPTED → CLAIMED 认领。
    fn claim_due_occurrences(
        &self,
        now: DateTime<Utc>,
        limit: usize,
    ) -> Result<Vec<TriggerRun>, AwarenessError>;

    /// Java `createManualRun(triggerId, requestId)`——手动触发一次。
    fn create_manual_run(
        &self,
        trigger_id: &str,
        request_id: &str,
    ) -> Result<TriggerRun, AwarenessError>;

    /// Java `claimAcceptedRuns(workerId, leaseUntil, limit)`——带租约认领。
    fn claim_accepted_runs(
        &self,
        worker_id: &str,
        lease_until: DateTime<Utc>,
        limit: usize,
    ) -> Result<Vec<TriggerRun>, AwarenessError>;

    /// Java `markRunning`——CLAIMED → RUNNING（fencing token 校验）。
    fn mark_running(&self, run_id: &str, fencing_token: &str)
        -> Result<TriggerRun, AwarenessError>;

    /// Java `finishSucceeded`——RUNNING → SUCCEEDED。
    fn finish_succeeded(
        &self,
        run_id: &str,
        fencing_token: &str,
        output: &str,
    ) -> Result<TriggerRun, AwarenessError>;

    /// Java default `finishSucceeded(…, routePath)`——委托三参版本。
    fn finish_succeeded_with_route(
        &self,
        run_id: &str,
        fencing_token: &str,
        output: &str,
        route_path: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        let _ = route_path;
        self.finish_succeeded(run_id, fencing_token, output)
    }

    /// Java `finishFailed`——RUNNING → FAILED。
    fn finish_failed(
        &self,
        run_id: &str,
        fencing_token: &str,
        error: &str,
    ) -> Result<TriggerRun, AwarenessError>;

    /// Java default `finishFailed(…, routePath)`——委托三参版本。
    fn finish_failed_with_route(
        &self,
        run_id: &str,
        fencing_token: &str,
        error: &str,
        route_path: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        let _ = route_path;
        self.finish_failed(run_id, fencing_token, error)
    }

    /// Java `scheduleRetry`——退避重排（RETRY_WAITING）。
    fn schedule_retry(
        &self,
        run_id: &str,
        fencing_token: &str,
        next_attempt_at: DateTime<Utc>,
        error: &str,
    ) -> Result<TriggerRun, AwarenessError>;

    /// Java `cancelAcceptedOrRetrying`——确定性取消（仅 ACCEPTED /
    /// RETRY_WAITING，见 `TriggerRunStatus::can_cancel_deterministically`）。
    fn cancel_accepted_or_retrying(&self, run_id: &str) -> Result<TriggerRun, AwarenessError>;

    /// Java `recoverExpiredRuns(now)`——租约过期的 RUNNING/CLAIMED 恢复。
    fn recover_expired_runs(&self, now: DateTime<Utc>) -> Result<Vec<TriggerRun>, AwarenessError>;

    /// Java `listRuns(triggerId, limit)`。
    fn list_runs(&self, trigger_id: &str, limit: usize) -> Result<Vec<TriggerRun>, AwarenessError>;

    /// Java `earliestNextFireAt`——enabled 定义的最早 `nextFireAt`；
    /// 无可调度定义 → `None`。
    fn earliest_next_fire_at(&self) -> Result<Option<DateTime<Utc>>, AwarenessError>;

    /// Java `materializeEvent(event, limit)`——匹配的 EventCondition 定义
    /// 幂等物化为 ACCEPTED run（`event:{eventId}:trigger:{triggerId}` 幂等键；
    /// eventType 全等、subject 非空则匹配、attributes 非空则子集匹配）。
    fn materialize_event(
        &self,
        event: &InformationEvent,
        limit: usize,
    ) -> Result<Vec<TriggerRun>, AwarenessError>;

    /// Java `materializeSignal(deviceId, signalValues, observedAt, limit)`——
    /// 信号阈值驱动的物化（`signal#triggerId#signalUri#observedAtMs` 幂等键
    /// + EDGE / PERIODIC / cooldown / sustainedFor 边沿语义）。
    fn materialize_signal(
        &self,
        device_id: &str,
        signal_values: &HashMap<String, serde_json::Value>,
        observed_at: DateTime<Utc>,
        limit: usize,
    ) -> Result<Vec<TriggerRun>, AwarenessError>;

    /// Java `requiredSignalUris(deviceId)`——enabled 信号驱动定义依赖的
    /// URI 全集（顶层 SignalThreshold + 纯信号 AllOf 的每个叶子）。
    fn required_signal_uris(&self, device_id: &str) -> Result<HashSet<String>, AwarenessError>;

    /// Java `findRun`——worker 取取消前状态以发布精确 observer 事件。
    fn find_run(&self, run_id: &str) -> Result<Option<TriggerRun>, AwarenessError>;

    /// Java `finishTimedOut`——RUNNING → TIMED_OUT（保留超时区别，不塌缩
    /// 为 FAILED）。
    fn finish_timed_out(
        &self,
        run_id: &str,
        fencing_token: &str,
        error: &str,
    ) -> Result<TriggerRun, AwarenessError>;

    /// Java default `finishTimedOut(…, routePath)`——委托三参版本。
    fn finish_timed_out_with_route(
        &self,
        run_id: &str,
        fencing_token: &str,
        error: &str,
        route_path: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        let _ = route_path;
        self.finish_timed_out(run_id, fencing_token, error)
    }

    /// Java `finishCanceled`——RUNNING → CANCELED（运行中取消被网关确认后
    /// 必须落库，不得静默留在 RUNNING）。
    fn finish_canceled(
        &self,
        run_id: &str,
        fencing_token: &str,
    ) -> Result<TriggerRun, AwarenessError>;

    /// Java `appendDeliveryEvent`——追加 owner/device 流的不可变投递记录，
    /// 返回带 store 生成的单调 `eventId` 的落库副本。
    #[allow(clippy::too_many_arguments)]
    fn append_delivery_event(
        &self,
        owner_id: &str,
        device_id: &str,
        trigger_id: &str,
        run_id: &str,
        type_: &str,
        payload: &str,
        occurred_at: DateTime<Utc>,
    ) -> Result<TriggerDeliveryEvent, AwarenessError>;

    /// Java `readDeliveryEventsAfter`——`afterEventId`（排他游标）之后按
    /// `eventId` 升序、至多 `limit` 条；非正游标从流头读起。
    fn read_delivery_events_after(
        &self,
        owner_id: &str,
        device_id: &str,
        after_event_id: i64,
        limit: usize,
    ) -> Result<Vec<TriggerDeliveryEvent>, AwarenessError>;
}
