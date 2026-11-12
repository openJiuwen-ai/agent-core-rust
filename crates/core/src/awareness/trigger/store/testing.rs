//! 测试替身：[`StubTriggerStore`]——Mockito `mock(TriggerStore.class)`
//! 的手写对应物（design §5：仓内无 mockall，不新增依赖）。
//!
//! Java awareness 测试对 `TriggerStore` 只有一处 mock 用法（
//! `TriggerRuntimeEventSourceTest` 的三个用例把 `mock(TriggerStore.class)`
//! 当**纯哑元**传给 `TriggerRuntime` 构造器、从不调用其方法；worker /
//! 时间源 / 信号源的测试全部直连真 `SqliteTriggerStore`）。本 stub 因此
//! 取 Mockito 的宽松语义：
//!
//! - `Optional` / `List` / `Set` / `void` 方法 → `Ok(None)` / 空集合 /
//!   `Ok(())`（Mockito 的类型默认值）；
//! - 必返回值方法（`TriggerRun` / `TriggerDefinition` /
//!   `TriggerDeliveryEvent`——Mockito 会返回 null、调用方随即 NPE）→
//!   `Err(Store(Backend(…)))`，把「未编程」显式化为错误而不是假数据。
//!
//! 无状态、无条件编译且 `pub`（对齐 `crate::store::testing` 先例：集成
//! 测试 crate 与示例也能用，`#[cfg(test)]` 夹具做不到）。将来若某个
//! 迁移测试需要可编程行为（`when(...).thenReturn(...)` 形态），随其
//! 第一个消费者在此扩展，不提前投机。

use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet};

use crate::awareness::errors::{AwarenessError, TriggerStoreError};
use crate::awareness::information::InformationEvent;
use crate::awareness::trigger::model::{TriggerDefinition, TriggerDeliveryEvent, TriggerRun};
use crate::awareness::trigger::store::TriggerStore;

/// `mock(TriggerStore.class)` 的宽松哑元（见模块文档）。
#[derive(Debug, Default)]
pub struct StubTriggerStore;

impl StubTriggerStore {
    fn unprogrammed(what: &str) -> AwarenessError {
        AwarenessError::Store(TriggerStoreError::Backend(format!(
            "StubTriggerStore: {what} is not programmed"
        )))
    }
}

impl TriggerStore for StubTriggerStore {
    fn create_definition(
        &self,
        _definition: &TriggerDefinition,
    ) -> Result<TriggerDefinition, AwarenessError> {
        Err(Self::unprogrammed("createDefinition"))
    }

    fn update_definition(
        &self,
        _expected_revision: i64,
        _definition: &TriggerDefinition,
    ) -> Result<TriggerDefinition, AwarenessError> {
        Err(Self::unprogrammed("updateDefinition"))
    }

    fn delete_definition(
        &self,
        _trigger_id: &str,
        _expected_revision: i64,
    ) -> Result<(), AwarenessError> {
        Ok(())
    }

    fn find_definition(
        &self,
        _trigger_id: &str,
    ) -> Result<Option<TriggerDefinition>, AwarenessError> {
        Ok(None)
    }

    fn list_definitions(
        &self,
        _owner_id: &str,
        _device_id: &str,
    ) -> Result<Vec<TriggerDefinition>, AwarenessError> {
        Ok(Vec::new())
    }

    fn claim_due_occurrences(
        &self,
        _now: DateTime<Utc>,
        _limit: usize,
    ) -> Result<Vec<TriggerRun>, AwarenessError> {
        Ok(Vec::new())
    }

    fn create_manual_run(
        &self,
        _trigger_id: &str,
        _request_id: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        Err(Self::unprogrammed("createManualRun"))
    }

    fn claim_accepted_runs(
        &self,
        _worker_id: &str,
        _lease_until: DateTime<Utc>,
        _limit: usize,
    ) -> Result<Vec<TriggerRun>, AwarenessError> {
        Ok(Vec::new())
    }

    fn mark_running(
        &self,
        _run_id: &str,
        _fencing_token: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        Err(Self::unprogrammed("markRunning"))
    }

    fn finish_succeeded(
        &self,
        _run_id: &str,
        _fencing_token: &str,
        _output: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        Err(Self::unprogrammed("finishSucceeded"))
    }

    fn finish_failed(
        &self,
        _run_id: &str,
        _fencing_token: &str,
        _error: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        Err(Self::unprogrammed("finishFailed"))
    }

    fn schedule_retry(
        &self,
        _run_id: &str,
        _fencing_token: &str,
        _next_attempt_at: DateTime<Utc>,
        _error: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        Err(Self::unprogrammed("scheduleRetry"))
    }

    fn cancel_accepted_or_retrying(&self, _run_id: &str) -> Result<TriggerRun, AwarenessError> {
        Err(Self::unprogrammed("cancelAcceptedOrRetrying"))
    }

    fn recover_expired_runs(&self, _now: DateTime<Utc>) -> Result<Vec<TriggerRun>, AwarenessError> {
        Ok(Vec::new())
    }

    fn list_runs(
        &self,
        _trigger_id: &str,
        _limit: usize,
    ) -> Result<Vec<TriggerRun>, AwarenessError> {
        Ok(Vec::new())
    }

    fn earliest_next_fire_at(&self) -> Result<Option<DateTime<Utc>>, AwarenessError> {
        Ok(None)
    }

    fn materialize_event(
        &self,
        _event: &InformationEvent,
        _limit: usize,
    ) -> Result<Vec<TriggerRun>, AwarenessError> {
        Ok(Vec::new())
    }

    fn materialize_signal(
        &self,
        _device_id: &str,
        _signal_values: &HashMap<String, serde_json::Value>,
        _observed_at: DateTime<Utc>,
        _limit: usize,
    ) -> Result<Vec<TriggerRun>, AwarenessError> {
        Ok(Vec::new())
    }

    fn required_signal_uris(&self, _device_id: &str) -> Result<HashSet<String>, AwarenessError> {
        Ok(HashSet::new())
    }

    fn find_run(&self, _run_id: &str) -> Result<Option<TriggerRun>, AwarenessError> {
        Ok(None)
    }

    fn finish_timed_out(
        &self,
        _run_id: &str,
        _fencing_token: &str,
        _error: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        Err(Self::unprogrammed("finishTimedOut"))
    }

    fn finish_canceled(
        &self,
        _run_id: &str,
        _fencing_token: &str,
    ) -> Result<TriggerRun, AwarenessError> {
        Err(Self::unprogrammed("finishCanceled"))
    }

    #[allow(clippy::too_many_arguments)]
    fn append_delivery_event(
        &self,
        _owner_id: &str,
        _device_id: &str,
        _trigger_id: &str,
        _run_id: &str,
        _type_: &str,
        _payload: &str,
        _occurred_at: DateTime<Utc>,
    ) -> Result<TriggerDeliveryEvent, AwarenessError> {
        Err(Self::unprogrammed("appendDeliveryEvent"))
    }

    fn read_delivery_events_after(
        &self,
        _owner_id: &str,
        _device_id: &str,
        _after_event_id: i64,
        _limit: usize,
    ) -> Result<Vec<TriggerDeliveryEvent>, AwarenessError> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lenient_defaults_match_mockito_semantics() {
        // Mockito 宽松默认：Optional → empty、集合 → 空、void → no-op。
        let store = StubTriggerStore;
        assert_eq!(store.find_definition("t-1").expect("lenient"), None);
        assert!(store
            .list_definitions("owner-1", "car-1")
            .expect("lenient")
            .is_empty());
        assert!(store
            .claim_due_occurrences(Utc::now(), 10)
            .expect("lenient")
            .is_empty());
        assert_eq!(store.earliest_next_fire_at().expect("lenient"), None);
        assert_eq!(store.find_run("r-1").expect("lenient"), None);
        assert!(store
            .required_signal_uris("car-1")
            .expect("lenient")
            .is_empty());
        assert!(store
            .read_delivery_events_after("owner-1", "car-1", 0, 10)
            .expect("lenient")
            .is_empty());
        assert!(store.delete_definition("t-1", 1).is_ok());
    }

    #[test]
    fn unprogrammed_value_methods_surface_backend_errors() {
        // Mockito 对必返回值方法回 null（调用方 NPE）；Rust 无 null，
        // 「未编程」显式化为 Backend 错误。
        let store = StubTriggerStore;
        for name in [
            "createDefinition",
            "updateDefinition",
            "createManualRun",
            "markRunning",
            "finishSucceeded",
            "finishFailed",
            "scheduleRetry",
            "cancelAcceptedOrRetrying",
            "finishTimedOut",
            "finishCanceled",
            "appendDeliveryEvent",
        ] {
            let expected = format!("StubTriggerStore: {name} is not programmed");
            assert_eq!(
                StubTriggerStore::unprogrammed(name).to_string(),
                format!("trigger store error: trigger store backend: {expected}"),
                "{name} 的未编程消息"
            );
        }
        assert!(matches!(
            StubTriggerStore::unprogrammed("x"),
            AwarenessError::Store(TriggerStoreError::Backend(_))
        ));
    }

    #[test]
    fn trait_is_object_safe_and_defaults_delegate() {
        // T16 以 Box<dyn TriggerStore> 持有（runtime 构造器注入）；default
        // 重载必须随 trait object 一起可用并委托三参版本。
        let store: Box<dyn TriggerStore> = Box::new(StubTriggerStore);
        assert_eq!(store.earliest_next_fire_at().expect("lenient"), None);

        let err = store
            .finish_succeeded_with_route("r-1", "f-1", "out", "PRIMARY")
            .expect_err("default delegates to finishSucceeded");
        assert!(err.to_string().contains("finishSucceeded"));

        let err = store
            .finish_failed_with_route("r-1", "f-1", "boom", "SA")
            .expect_err("default delegates to finishFailed");
        assert!(err.to_string().contains("finishFailed"));

        let err = store
            .finish_timed_out_with_route("r-1", "f-1", "boom", "SA")
            .expect_err("default delegates to finishTimedOut");
        assert!(err.to_string().contains("finishTimedOut"));
    }
}
