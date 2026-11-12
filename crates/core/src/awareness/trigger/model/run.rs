//! 运行记录（Java `TriggerRun` / `TriggerRunStatus`）。
//!
//! `TriggerRun` 是一次触发执行的持久化状态机快照：`with_*` 方法族对应
//! Java record 的 wither 重载（值语义，返回独立拷贝）。worker（T15）
//! 是这些状态迁移的唯一编排者。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::awareness::trigger::model::TriggerAction;

/// 运行状态（Java `TriggerRunStatus` enum）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TriggerRunStatus {
    Accepted,
    Claimed,
    Running,
    Succeeded,
    Failed,
    TimedOut,
    Canceled,
    RetryWaiting,
    /// Reserved。MVP 经唯一 occurrence key 隐式实现 `OverlapPolicy.Skip`
    /// （冲突的 occurrence 不插入、`nextFireAt` 照常推进）；未来迭代可能
    /// 为可观测性显式落一条 `SKIPPED` 记录（Java javadoc 原语义）。
    Skipped,
}

impl TriggerRunStatus {
    /// Java `isTerminal()`——终态不再迁移。
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            TriggerRunStatus::Succeeded
                | TriggerRunStatus::Failed
                | TriggerRunStatus::TimedOut
                | TriggerRunStatus::Canceled
                | TriggerRunStatus::Skipped
        )
    }

    /// Java `canCancelDeterministically()`——仅未认领 / 退避等待中的
    /// 运行可确定性取消。
    pub fn can_cancel_deterministically(&self) -> bool {
        matches!(
            self,
            TriggerRunStatus::Accepted | TriggerRunStatus::RetryWaiting
        )
    }
}

/// 一次触发执行（Java `TriggerRun` record；无构造校验）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerRun {
    run_id: String,
    trigger_id: String,
    occurrence_key: String,
    owner_id: String,
    device_id: String,
    action: TriggerAction,
    status: TriggerRunStatus,
    attempt: i32,
    manual: bool,
    scheduled_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    claimed_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    started_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    finished_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    worker_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fencing_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error_message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    route_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    output: Option<String>,
}

impl TriggerRun {
    /// Java 16 参构造器重载（`routePath` / `output` 缺省 null）。
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        run_id: &str,
        trigger_id: &str,
        occurrence_key: &str,
        owner_id: &str,
        device_id: &str,
        action: TriggerAction,
        status: TriggerRunStatus,
        attempt: i32,
        manual: bool,
        scheduled_at: DateTime<Utc>,
        claimed_at: Option<DateTime<Utc>>,
        started_at: Option<DateTime<Utc>>,
        finished_at: Option<DateTime<Utc>>,
        worker_id: Option<String>,
        fencing_token: Option<String>,
        error_message: Option<String>,
    ) -> Self {
        Self {
            run_id: run_id.to_owned(),
            trigger_id: trigger_id.to_owned(),
            occurrence_key: occurrence_key.to_owned(),
            owner_id: owner_id.to_owned(),
            device_id: device_id.to_owned(),
            action,
            status,
            attempt,
            manual,
            scheduled_at,
            claimed_at,
            started_at,
            finished_at,
            worker_id,
            fencing_token,
            error_message,
            route_path: None,
            output: None,
        }
    }

    /// Java 17 参构造器重载的补充（带 `routePath`，`output` 缺省 null）。
    pub fn with_route_path(&self, route_path: Option<String>) -> Self {
        let mut next = self.clone();
        next.route_path = route_path;
        next
    }

    /// `output` 的 wither（Java 全参构造器的 `output` 形参；store 行映射
    /// 消费，T11）。
    pub fn with_output(&self, output: Option<String>) -> Self {
        let mut next = self.clone();
        next.output = output;
        next
    }

    /// Java `withStatus(newStatus)`——仅换状态。
    pub fn with_status(&self, new_status: TriggerRunStatus) -> Self {
        let mut next = self.clone();
        next.status = new_status;
        next
    }

    /// Java `withStatus(newStatus, startedAt, finishedAt, errorMessage)`
    /// ——换状态并覆盖执行时间戳与错误信息。
    pub fn with_status_detail(
        &self,
        new_status: TriggerRunStatus,
        started_at: Option<DateTime<Utc>>,
        finished_at: Option<DateTime<Utc>>,
        error_message: Option<String>,
    ) -> Self {
        let mut next = self.clone();
        next.status = new_status;
        next.started_at = started_at;
        next.finished_at = finished_at;
        next.error_message = error_message;
        next
    }

    /// Java `withRetry(nextAttempt, nextScheduledAt, errorMessage)`——
    /// 进入 `RETRY_WAITING`：清空 claimed / started / finished 陈旧
    /// 时间戳，保留 `routePath` / `output`。
    pub fn with_retry(
        &self,
        next_attempt: i32,
        next_scheduled_at: DateTime<Utc>,
        error_message: Option<String>,
    ) -> Self {
        let mut next = self.clone();
        next.status = TriggerRunStatus::RetryWaiting;
        next.attempt = next_attempt;
        next.scheduled_at = next_scheduled_at;
        next.claimed_at = None;
        next.started_at = None;
        next.finished_at = None;
        next.error_message = error_message;
        next
    }

    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    pub fn trigger_id(&self) -> &str {
        &self.trigger_id
    }

    pub fn occurrence_key(&self) -> &str {
        &self.occurrence_key
    }

    pub fn owner_id(&self) -> &str {
        &self.owner_id
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn action(&self) -> &TriggerAction {
        &self.action
    }

    pub fn status(&self) -> TriggerRunStatus {
        self.status
    }

    pub fn attempt(&self) -> i32 {
        self.attempt
    }

    pub fn manual(&self) -> bool {
        self.manual
    }

    pub fn scheduled_at(&self) -> &DateTime<Utc> {
        &self.scheduled_at
    }

    pub fn claimed_at(&self) -> Option<&DateTime<Utc>> {
        self.claimed_at.as_ref()
    }

    pub fn started_at(&self) -> Option<&DateTime<Utc>> {
        self.started_at.as_ref()
    }

    pub fn finished_at(&self) -> Option<&DateTime<Utc>> {
        self.finished_at.as_ref()
    }

    pub fn worker_id(&self) -> Option<&str> {
        self.worker_id.as_deref()
    }

    pub fn fencing_token(&self) -> Option<&str> {
        self.fencing_token.as_deref()
    }

    pub fn error_message(&self) -> Option<&str> {
        self.error_message.as_deref()
    }

    pub fn route_path(&self) -> Option<&str> {
        self.route_path.as_deref()
    }

    pub fn output(&self) -> Option<&str> {
        self.output.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::awareness::trigger::model::action::ToolAction;
    use chrono::TimeZone;
    use std::collections::HashMap;

    fn at(h: u32, m: u32, s: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 8, 20, h, m, s).unwrap()
    }

    fn running_run() -> TriggerRun {
        // Java TriggerRunWithRetryTest.withRetryClearsStaleExecutionTimestamps
        // 的 RUNNING 态样本（16 参构造器，routePath / output 缺省 null）。
        TriggerRun::new(
            "run-1",
            "trigger-1",
            "occ-1",
            "owner-1",
            "device-1",
            TriggerAction::Tool(ToolAction::approved("echo", HashMap::new())),
            TriggerRunStatus::Running,
            1,
            false,
            at(10, 0, 0),
            Some(at(10, 0, 5)),
            Some(at(10, 0, 6)),
            Some(at(10, 0, 10)),
            Some("worker-1".into()),
            Some("fence-1".into()),
            Some("boom".into()),
        )
    }

    #[test]
    fn with_retry_clears_stale_execution_timestamps() {
        // Java: withRetryClearsStaleExecutionTimestamps（逐字段断言平移）。
        let running = running_run();
        let retried = running.with_retry(2, at(10, 0, 30), Some("transient".into()));

        assert_eq!(retried.status(), TriggerRunStatus::RetryWaiting);
        assert_eq!(retried.attempt(), 2);
        assert_eq!(retried.scheduled_at(), &at(10, 0, 30));
        assert_eq!(retried.claimed_at(), None);
        assert_eq!(retried.started_at(), None);
        assert_eq!(retried.finished_at(), None);
        assert_eq!(retried.error_message(), Some("transient"));
        assert_eq!(retried.run_id(), "run-1");
        assert_eq!(retried.trigger_id(), "trigger-1");
        assert_eq!(retried.occurrence_key(), "occ-1");
        assert_eq!(retried.owner_id(), "owner-1");
        assert_eq!(retried.device_id(), "device-1");
        assert_eq!(retried.fencing_token(), Some("fence-1"));
        assert_eq!(retried.action(), running.action());
    }

    #[test]
    fn status_terminal_and_cancel_classification() {
        // Java TriggerRunStatus 无独立测试文件；isTerminal /
        // canCancelDeterministically 的分类断言为 T15 worker 状态机的
        // 前置冒烟。
        for terminal in [
            TriggerRunStatus::Succeeded,
            TriggerRunStatus::Failed,
            TriggerRunStatus::TimedOut,
            TriggerRunStatus::Canceled,
            TriggerRunStatus::Skipped,
        ] {
            assert!(terminal.is_terminal(), "{terminal:?} 应为终态");
            assert!(!terminal.can_cancel_deterministically());
        }
        for cancelable in [TriggerRunStatus::Accepted, TriggerRunStatus::RetryWaiting] {
            assert!(!cancelable.is_terminal());
            assert!(cancelable.can_cancel_deterministically());
        }
        for active in [TriggerRunStatus::Claimed, TriggerRunStatus::Running] {
            assert!(!active.is_terminal());
            assert!(!active.can_cancel_deterministically());
        }
    }

    #[test]
    fn with_status_variants_keep_other_fields() {
        let running = running_run();
        let only_status = running.with_status(TriggerRunStatus::Succeeded);
        assert_eq!(only_status.status(), TriggerRunStatus::Succeeded);
        // 仅换状态：其余字段（含 started/finished/errorMessage）原样保留。
        assert_eq!(only_status.started_at(), running.started_at());
        assert_eq!(only_status.error_message(), running.error_message());
        assert_eq!(only_status.run_id(), "run-1");

        let detailed = running.with_status_detail(
            TriggerRunStatus::Failed,
            Some(at(10, 0, 6)),
            Some(at(10, 0, 12)),
            Some("boom-2".into()),
        );
        assert_eq!(detailed.status(), TriggerRunStatus::Failed);
        assert_eq!(detailed.finished_at(), Some(&at(10, 0, 12)));
        assert_eq!(detailed.error_message(), Some("boom-2"));

        // with_route_path：Java 17 参构造器的补充，其余字段不动。
        let routed = running.with_route_path(Some("tool".into()));
        assert_eq!(routed.route_path(), Some("tool"));
        assert_eq!(routed.output(), None);
        assert_eq!(routed.status(), TriggerRunStatus::Running);
    }

    #[test]
    fn run_round_trips_through_camel_case_json() {
        let running = running_run();
        let json = serde_json::to_value(&running).expect("serialize");
        assert_eq!(json.get("runId").and_then(|v| v.as_str()), Some("run-1"));
        assert_eq!(json.get("status").and_then(|v| v.as_str()), Some("RUNNING"));
        assert_eq!(
            json.get("action")
                .and_then(|a| a.get("kind"))
                .and_then(|k| k.as_str()),
            Some("tool")
        );
        let back: TriggerRun = serde_json::from_value(json).expect("deserialize");
        assert_eq!(back, running);
    }
}
