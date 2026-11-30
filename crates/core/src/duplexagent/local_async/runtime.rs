use std::sync::{Arc, OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::common::exception::BaseError;

use super::events::{AsyncToolEventSink, LocalAsyncToolEvent, LocalAsyncToolEventType};
use super::merge::{
    LateResultDecision, LateResultPolicy, LateResultReconciler, MergeArrival, MergeEmitPlan,
    MergeSettings, MergeWindowCoordinator,
};
use super::registry::LocalAsyncToolRegistry;
use super::task::{
    AsyncToolCompletion, AsyncToolFailure, AsyncToolHandle, AsyncToolProgress,
    AsyncToolSnapshot, CancelReason, LocalAsyncToolStatus, StartAsyncToolRequest,
};

static GLOBAL_SERVICE: OnceLock<LocalAsyncToolService> = OnceLock::new();

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Process-level service owning the local async tool ledger.
pub struct LocalAsyncToolService {
    registry: LocalAsyncToolRegistry,
    /// Present for the process-wide service; plain `new()` keeps the ledger-only
    /// behaviour used by the P1 unit tests.
    merge: Option<Arc<MergeWindowCoordinator>>,
    late_policy: RwLock<LateResultPolicy>,
}

impl LocalAsyncToolService {
    pub fn new() -> Self {
        Self {
            registry: LocalAsyncToolRegistry::new(),
            merge: None,
            late_policy: RwLock::new(LateResultPolicy::Drop),
        }
    }

    /// Ledger + merge windows, using the default merge policy.
    pub fn with_merge(settings: MergeSettings) -> Self {
        Self {
            registry: LocalAsyncToolRegistry::new(),
            merge: Some(Arc::new(MergeWindowCoordinator::new(settings))),
            late_policy: RwLock::new(LateResultPolicy::Drop),
        }
    }

    /// Process-wide singleton used by the JNI bridge.
    pub fn global() -> &'static Self {
        GLOBAL_SERVICE.get_or_init(|| Self::with_merge(MergeSettings::default()))
    }

    /// Install (or clear, with `None`) the event sink receiving task events.
    /// Sinks are called after the ledger lock is released.
    pub fn set_event_sink(&self, sink: Option<Arc<dyn AsyncToolEventSink>>) {
        self.registry.set_event_sink(sink);
    }

    /// P3.5/P4.8: what to do with results that arrive after their window closed.
    pub fn set_late_result_policy(&self, policy: LateResultPolicy) {
        let mut guard = self
            .late_policy
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = policy;
    }

    fn late_policy(&self) -> LateResultPolicy {
        *self
            .late_policy
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub async fn start(
        &self,
        request: StartAsyncToolRequest,
    ) -> Result<AsyncToolHandle, BaseError> {
        let session_id = request.session_id.clone();
        let call_id = request.call_id.clone();
        let merge_group_id = request.merge_group_id.clone();
        let handle = self.registry.start(request)?;
        if let (Some(merge), Some(group)) = (&self.merge, merge_group_id) {
            merge.add_expected(&session_id, &group, &call_id).await;
        }
        Ok(handle)
    }

    pub async fn mark_running(&self, task_id: &str) -> Result<(), BaseError> {
        self.registry.mark_running(task_id)
    }

    pub async fn progress(&self, progress: AsyncToolProgress) -> Result<(), BaseError> {
        self.registry.progress(progress)
    }

    pub async fn complete(&self, completion: AsyncToolCompletion) -> Result<(), BaseError> {
        let task_id = completion.task_id.clone();
        self.registry.complete(completion)?;
        self.feed_merge(&task_id, None).await;
        Ok(())
    }

    pub async fn fail(&self, failure: AsyncToolFailure) -> Result<(), BaseError> {
        let task_id = failure.task_id.clone();
        let error = json!({
            "error": {
                "code": failure.code,
                "message": failure.message,
                "retryable": failure.retryable,
            }
        });
        self.registry.fail(failure)?;
        // A failed task is still part of its merge window's expected set; feed
        // the error as an arrival so peers do not wait for the timeout.
        self.feed_merge(&task_id, Some(error)).await;
        Ok(())
    }

    pub async fn cancel(
        &self,
        task_id: &str,
        reason: CancelReason,
    ) -> Result<bool, BaseError> {
        let info = self.registry.completion_info(task_id);
        let cancelled = self.registry.cancel(task_id, reason)?;
        if cancelled {
            if let (Some(merge), Some(info)) = (&self.merge, info) {
                if let (Some(group), Some(plan)) = (
                    info.merge_group_id.clone(),
                    merge.on_cancel(&info.session_id, &info.call_id).await?,
                ) {
                    self.publish_merged(
                        &info.session_id,
                        &group,
                        &plan,
                        info.tool_name.clone(),
                        info.user_query.clone(),
                    );
                }
            }
        }
        Ok(cancelled)
    }

    pub async fn cancel_by_session(
        &self,
        session_id: &str,
        reason: CancelReason,
    ) -> Result<usize, BaseError> {
        let open = self.registry.list_open(session_id);
        let count = self.registry.cancel_by_session(session_id, reason)?;
        if count > 0 {
            if let Some(merge) = &self.merge {
                for snapshot in open {
                    if let Some(plan) = merge.on_cancel(session_id, &snapshot.call_id).await? {
                        if let Some(group) = snapshot.merge_group_id.clone() {
                            let info = self
                                .registry
                                .first_group_task_info(session_id, &group);
                            let (tool_name, user_query) = info
                                .map(|info| (info.tool_name, info.user_query))
                                .unwrap_or_default();
                            self.publish_merged(
                                session_id,
                                &group,
                                &plan,
                                tool_name,
                                user_query,
                            );
                        }
                    }
                }
            }
        }
        Ok(count)
    }

    pub async fn cancel_by_call_id(
        &self,
        session_id: &str,
        call_id: &str,
        reason: CancelReason,
    ) -> Result<bool, BaseError> {
        let info = self
            .registry
            .completion_info_by_call_id(session_id, call_id);
        let cancelled = self
            .registry
            .cancel_by_call_id(session_id, call_id, reason)?;
        if cancelled {
            if let (Some(merge), Some(info)) = (&self.merge, info) {
                if let (Some(group), Some(plan)) = (
                    info.merge_group_id.clone(),
                    merge.on_cancel(session_id, call_id).await?,
                ) {
                    self.publish_merged(
                        session_id,
                        &group,
                        &plan,
                        info.tool_name.clone(),
                        info.user_query.clone(),
                    );
                }
            }
        }
        Ok(cancelled)
    }

    pub async fn cancel_by_group(
        &self,
        session_id: &str,
        group_id: &str,
        reason: CancelReason,
    ) -> Result<usize, BaseError> {
        let open = self.registry.list_open(session_id);
        let count = self.registry.cancel_by_group(session_id, group_id, reason)?;
        if count > 0 {
            if let Some(merge) = &self.merge {
                for snapshot in open {
                    if snapshot.merge_group_id.as_deref() != Some(group_id) {
                        continue;
                    }
                    if let Some(plan) = merge.on_cancel(session_id, &snapshot.call_id).await? {
                        let info = self
                            .registry
                            .first_group_task_info(session_id, group_id);
                        let (tool_name, user_query) = info
                            .map(|info| (info.tool_name, info.user_query))
                            .unwrap_or_default();
                        self.publish_merged(
                            session_id,
                            group_id,
                            &plan,
                            tool_name,
                            user_query,
                        );
                    }
                }
            }
        }
        Ok(count)
    }

    pub async fn is_cancelled(&self, task_id: &str) -> bool {
        self.registry.is_cancelled(task_id)
    }

    pub async fn status(&self, task_id: &str) -> Option<LocalAsyncToolStatus> {
        self.registry.status(task_id)
    }

    pub async fn result(&self, task_id: &str) -> Option<Value> {
        self.registry.result(task_id)
    }

    pub async fn list_open(&self, session_id: &str) -> Vec<AsyncToolSnapshot> {
        self.registry.list_open(session_id)
    }

    pub async fn release_session(&self, session_id: &str) -> Result<(), BaseError> {
        self.registry.release_session(session_id)?;
        if let Some(merge) = &self.merge {
            merge.on_session_release(session_id).await?;
        }
        Ok(())
    }

    /// Advance the logical clock and sweep deadlines/TTL. Returns the number of
    /// tasks transitioned by this sweep.
    pub async fn sweep(&self, now_ms: i64) -> usize {
        self.registry.sweep(now_ms)
    }

    /// Close merge windows whose wait window expired, publish one `Merged`
    /// event per window (missing results become `执行中` placeholders), and reap
    /// closed windows past `window_ttl_ms`.
    pub async fn sweep_merges(&self, now_ms: i64) -> usize {
        let Some(merge) = &self.merge else {
            return 0;
        };
        let reaped = merge.sweep_closed_windows(now_ms).await;
        let expired = merge.expired_windows(now_ms).await;
        let mut emitted = 0;
        for (session_id, group_id) in expired {
            let info = self
                .registry
                .first_group_task_info(&session_id, &group_id);
            match merge.on_timeout(&session_id, &group_id).await {
                Ok(plan) => {
                    let tool_name = info
                        .as_ref()
                        .map(|info| info.tool_name.clone())
                        .unwrap_or_default();
                    let user_query = info.and_then(|info| info.user_query);
                    self.publish_merged(
                        &session_id,
                        &group_id,
                        &plan,
                        tool_name,
                        user_query,
                    );
                    emitted += 1;
                }
                Err(error) => {
                    log::warn!(
                        "local_async: merge timeout failed session={} group={}: {}",
                        session_id,
                        group_id,
                        error.message()
                    );
                }
            }
        }
        emitted + reaped
    }

    async fn feed_merge(&self, task_id: &str, override_result: Option<Value>) {
        let Some(merge) = &self.merge else {
            return;
        };
        let Some(info) = self.registry.completion_info(task_id) else {
            return;
        };
        if !matches!(
            info.status,
            LocalAsyncToolStatus::Completed | LocalAsyncToolStatus::Failed
        ) {
            return;
        }
        let Some(group_id) = info.merge_group_id.clone() else {
            return;
        };

        let expected = self
            .registry
            .merge_group_call_ids(&info.session_id, &group_id);
        if let Err(error) = merge
            .ensure_expected(&info.session_id, &group_id, expected)
            .await
        {
            log::warn!(
                "local_async: merge ensure_expected failed session={} group={}: {}",
                info.session_id,
                group_id,
                error.message()
            );
            return;
        }

        let arrival = MergeArrival {
            call_id: info.call_id.clone(),
            task_id: info.task_id.clone(),
            group_id: group_id.clone(),
            result: override_result
                .or_else(|| info.result.clone())
                .unwrap_or(Value::Null),
            ua_turn_seq: info.ua_turn_seq,
            background: false,
            cancelled: false,
            working_control: false,
            tool_name: Some(info.tool_name.clone()),
            user_query: info.user_query.clone(),
        };

        match merge
            .on_arrival(&info.session_id, &group_id, arrival)
            .await
        {
            Ok(decision) => {
                if let Some(late) = decision.late {
                    self.publish_late(&info.session_id, &group_id, late);
                }
                if let Some(plan) = decision.emit {
                    self.publish_merged(
                        &info.session_id,
                        &group_id,
                        &plan,
                        info.tool_name,
                        info.user_query,
                    );
                }
            }
            Err(error) => {
                log::warn!(
                    "local_async: merge arrival failed session={} group={}: {}",
                    info.session_id,
                    group_id,
                    error.message()
                );
            }
        }
    }

    fn publish_merged(
        &self,
        session_id: &str,
        group_id: &str,
        plan: &MergeEmitPlan,
        tool_name: String,
        user_query: Option<String>,
    ) {
        let event = LocalAsyncToolEvent {
            event_type: LocalAsyncToolEventType::Merged,
            task_id: None,
            session_id: session_id.to_string(),
            merge_group_id: Some(group_id.to_string()),
            window_id: Some(plan.window_id.clone()),
            leader_call_id: Some(plan.leader_call_id.clone()),
            payload: json!({
                "mergedResult": plan.merged_result,
                "emitCallIds": plan.emit_call_ids,
                "pendingCallIds": plan.pending_call_ids,
                "timedOut": plan.timed_out,
                "toolName": tool_name,
                "userQuery": user_query,
            }),
            ts_ms: now_ms(),
        };
        self.registry.publish_event(event);
    }

    fn publish_late(&self, session_id: &str, group_id: &str, arrival: MergeArrival) {
        let decision = LateResultReconciler::new(self.late_policy())
            .reconcile(&arrival, None);
        let (delivery, result) = match &decision {
            LateResultDecision::Drop { call_id } => {
                ("drop", json!({ "callId": call_id }))
            }
            LateResultDecision::Background { call_id, payload } => {
                ("background", json!({ "callId": call_id, "payload": payload }))
            }
        };
        let event = LocalAsyncToolEvent {
            event_type: LocalAsyncToolEventType::Late,
            task_id: Some(arrival.task_id.clone()),
            session_id: session_id.to_string(),
            merge_group_id: Some(group_id.to_string()),
            window_id: None,
            leader_call_id: None,
            payload: json!({
                "delivery": delivery,
                "result": result,
                "callId": arrival.call_id,
                "toolName": arrival.tool_name,
                "userQuery": arrival.user_query,
            }),
            ts_ms: now_ms(),
        };
        self.registry.publish_event(event);
    }
}

impl Default for LocalAsyncToolService {
    fn default() -> Self {
        Self::new()
    }
}
