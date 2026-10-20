//! [`crate::multi_agent_bridge`]（端口族 B 类）的 runner 侧实现与安装。
//!
//! 端口文件不命名 `crate::runner`，所以「用 `Runner::run_agent` / 用
//! `CallbackFramework` 背靠这两个 trait」这件事落在本文件——
//! runner → 端口方向合法（同 `runner/resource.rs` 里的 A 类三个 `impl`）。
//!
//! 安装时机：`Runner::global()` 的 `get_or_init`，与 A 类端口的
//! `global_resource_registry::init` 同处（方案 §3.2：「`Runner::global()`
//! 初始化处一并安装」）。`OnceLock` 幂等，重复调用被忽略。

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::common::result::Result as RResult;
use crate::multi_agent_bridge::{TeamAgentExecutor, TeamEvent, TeamEventPayload, TeamEvents};
use crate::session::session::Session;

use super::runner::{AgentRef, Runner};

/// 用 `Runner::run_agent` 背靠 [`TeamAgentExecutor`]。
struct RunnerTeamAgentExecutor;

/// 把 `Runner::run_agent` 的 `Arc<dyn RResult<Value>>` 归一化成朴素 `Result`。
///
/// `Runner::run_agent` 返回 `Arc<dyn RResult<Value>>`；这里归一化后交给
/// multi_agent（本批不把 `Ok`/`Error` 结构体惯用法外溢）。拆解写法同
/// `runner/server_adapter/agent_adapter.rs::AgentHandlers::invoke`。
fn normalize_run_agent(
    agent_id: &str,
    outcome: Arc<dyn RResult<Value>>,
) -> Result<Value, BaseError> {
    if outcome.is_ok() {
        match outcome.get_value() {
            Some(v) => Ok(v.clone()),
            // 形状破损的兜底（`run_agent` 不会产出这种结果）。错误码沿用
            // 本调用点统一的 `RunnerRunAgentError`——它正是 Python
            // `message_router` 在 `Runner.run_agent` 任何失败上抛的码。
            None => Err(build_error(
                StatusCode::RunnerRunAgentError,
                format!("agent_id={agent_id}, reason=run_agent ok result had no value"),
            )),
        }
    } else {
        match outcome.get_error() {
            // `BaseError` 不可 Clone，按 `status` + `message` 重建
            // （沿用 agent_adapter 的做法；错误链本层不消费）。
            Some(e) => Err(build_error(e.status(), e.message())),
            None => Err(build_error(
                StatusCode::RunnerRunAgentError,
                format!("agent_id={agent_id}, reason=run_agent error result had no error"),
            )),
        }
    }
}

#[async_trait]
impl TeamAgentExecutor for RunnerTeamAgentExecutor {
    async fn run_agent(
        &self,
        agent_id: &str,
        inputs: Value,
        session: Option<Session>,
    ) -> Result<Value, BaseError> {
        #[cfg(feature = "multi_agent")]
        {
            run_agent_observed(agent_id, inputs, session).await
        }
        #[cfg(not(feature = "multi_agent"))]
        {
            normalize_run_agent(
                agent_id,
                Runner::run_agent(AgentRef::Id(agent_id.to_string()), inputs, session).await,
            )
        }
    }
}

/// Instrumented path: report supervisor/worker lifecycle to
/// [`crate::multi_agent::execution::TeamExecutionObserver`] and race the run
/// against the current team turn's cancellation token.
///
/// When no observer is installed or the session is not part of a team turn,
/// behavior is exactly the uninstrumented path (T-225).
#[cfg(feature = "multi_agent")]
async fn run_agent_observed(
    agent_id: &str,
    inputs: Value,
    session: Option<Session>,
) -> Result<Value, BaseError> {
    let observer = crate::multi_agent::execution::team_execution_observer();
    let session_id = match (&observer, session.as_ref()) {
        (Some(_), Some(session)) => Some(session.get_session_id().to_string()),
        _ => None,
    };

    let token = match (&observer, session_id.as_deref()) {
        (Some(observer), Some(session_id)) => observer.on_agent_start(session_id, agent_id),
        _ => None,
    };

    let outcome = match token {
        Some(token) => tokio::select! {
            outcome = Runner::run_agent(AgentRef::Id(agent_id.to_string()), inputs, session) => {
                Some(normalize_run_agent(agent_id, outcome))
            }
            _ = token.cancelled() => {
                // The ledger already recorded Cancelled; do not report a
                // synthetic end event for a run we stopped waiting on.
                None
            }
        },
        None => Some(normalize_run_agent(
            agent_id,
            Runner::run_agent(AgentRef::Id(agent_id.to_string()), inputs, session).await,
        )),
    };

    if let (Some(observer), Some(session_id), Some(outcome)) =
        (observer.as_ref(), session_id.as_deref(), outcome.as_ref())
    {
        observer.on_agent_end(session_id, agent_id, outcome);
    }

    match outcome {
        Some(outcome) => outcome,
        None => Err(build_error(
            StatusCode::RunnerRunAgentError,
            format!("agent_id={agent_id}, reason=TEAM_CANCELLED: team turn was cancelled"),
        )),
    }
}

/// 用进程级 `CallbackFramework` 背靠 [`TeamEvents`]。
struct RunnerTeamEvents;

#[async_trait]
impl TeamEvents for RunnerTeamEvents {
    async fn emit(&self, event: TeamEvent, payload: TeamEventPayload) {
        // Python 是 `trigger(event, **kwargs)`；Rust 的对应口是
        // `trigger_kwargs(event, HashMap)`。返回值（各 handler 的结果列表）
        // 与 Python 一样丢弃，handler 异常由框架吞掉并记日志。
        let kwargs: HashMap<String, Value> = payload.into_iter().collect();
        Runner::callback_framework()
            .trigger_kwargs(event.as_str(), kwargs)
            .await;
    }
}

/// Install the B-class bridge (idempotent). Called from `Runner::global()`.
pub(crate) fn install() {
    crate::multi_agent_bridge::install(
        Arc::new(RunnerTeamAgentExecutor),
        Arc::new(RunnerTeamEvents),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::pin::Pin;
    use std::sync::Mutex;

    use futures::Stream;

    use crate::runner::callback::types::Callback;
    use crate::session::stream::OutputSchema;
    use crate::single_agent::ability::BaseAbilityManager;
    use crate::single_agent::agent_card::AgentCard;
    use crate::single_agent::base::{AgentFactory, BaseAgent};
    use crate::single_agent::prompt_builder::SystemPromptBuilder;
    use crate::single_agent::rail::AgentRail;

    /// 最小 `BaseAgent`（同 `global_resource_registry.rs` / `runner/resource.rs`
    /// 用例里的同款夹具——三处各留一份，保持用例自足）。
    struct DummyAgent {
        card: AgentCard,
        ability: BaseAbilityManager,
        prompt: SystemPromptBuilder,
    }

    impl DummyAgent {
        fn new(id: &str) -> Self {
            Self {
                card: AgentCard::new(id, id, "dummy"),
                ability: BaseAbilityManager::new(),
                prompt: SystemPromptBuilder::new(),
            }
        }
    }

    #[async_trait]
    impl BaseAgent for DummyAgent {
        fn card(&self) -> &AgentCard {
            &self.card
        }
        fn ability_manager(&self) -> &BaseAbilityManager {
            &self.ability
        }
        fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager {
            &mut self.ability
        }
        fn prompt_builder(&self) -> &SystemPromptBuilder {
            &self.prompt
        }
        fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
            &mut self.prompt
        }
        async fn register_rail(&mut self, _rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
            Ok(())
        }
        async fn invoke(
            &mut self,
            _inputs: Value,
            _session: Option<Session>,
        ) -> Result<Value, BaseError> {
            Ok(serde_json::json!({"dummy": true}))
        }
        fn stream(
            self: Box<Self>,
            _inputs: Value,
            _session: Option<Session>,
        ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
            drop(self);
            Box::pin(futures::stream::empty())
        }
    }

    /// 端口装上后两个槽都指向 runner 侧实现。
    #[tokio::test]
    async fn runner_global_installs_the_bridge() {
        let _ = Runner::global(); // 幂等安装；本进程首个调用者负责装
        assert!(crate::multi_agent_bridge::executor().is_some());
        assert!(crate::multi_agent_bridge::events().is_some());
    }

    /// 未注册的 agent 报错不 panic，且错误码是 `RunnerRunAgentError` ——
    /// Python `message_router` 对该调用的**任何**失败都抛这个码
    /// （`message_router.py:71-76` / `:155-160`）。
    #[tokio::test]
    async fn unregistered_agent_is_a_run_agent_error() {
        // The bridge is installed by `Runner::global()`; don't rely on another
        // test in the process having called it first.
        let _ = Runner::global();
        let executor = crate::multi_agent_bridge::executor().expect("bridge installed");
        let err = executor
            .run_agent("m03-not-registered", Value::Null, None)
            .await
            .expect_err("unknown agent must fail");
        assert_eq!(err.status(), StatusCode::RunnerRunAgentError);
    }

    /// 已注册的 agent 经端口跑通，返回朴素 `Value`（`RResult` 已归一化）。
    #[tokio::test]
    async fn registered_agent_returns_a_plain_value() {
        let factory: AgentFactory =
            Arc::new(|| Box::new(DummyAgent::new("m03-ok")) as Box<dyn BaseAgent>);
        Runner::global().write().await.add_agent(
            AgentCard::new("m03-ok", "M03 Ok", "d"),
            factory,
            "",
        );

        let executor = crate::multi_agent_bridge::executor().expect("bridge installed");
        let out = executor
            .run_agent("m03-ok", serde_json::json!({"ping": 1}), None)
            .await
            .expect("registered agent runs");
        assert_eq!(out["dummy"], serde_json::json!(true));
    }

    /// 事件端把 (事件, 载荷) 转成 `trigger_kwargs` —— 用假 handler 收口。
    /// 事件名是 team 专有的，不触引擎/agent 的控制流事件
    /// （同 `graph::hooks` 用例的顾虑）。
    #[tokio::test]
    async fn team_events_reach_the_callback_framework() {
        let _ = Runner::global();
        let seen = Arc::new(Mutex::new(Vec::<HashMap<String, Value>>::new()));
        let captured = Arc::clone(&seen);
        let cb: Callback = Arc::new(move |kwargs: HashMap<String, Value>| {
            captured.lock().expect("lock").push(kwargs);
            Value::Null
        });
        let fw = Runner::callback_framework();
        let event = crate::multi_agent_bridge::events::AGENT_P2P_RECEIVED;
        // 用独立 namespace 注册，收尾按 namespace 注销——`unregister(event, key)`
        // 要的是 `id_key()`（`name@created_at`），按名字注销匹配不上；而
        // "default" namespace 是全进程共用的，不能整体清。
        const NS: &str = "m03-bridge-probe";
        fw.register(
            event,
            cb,
            0,
            false,
            NS,
            HashSet::new(),
            Vec::new(),
            None,
            None,
            0,
            0.0,
            None,
            NS,
            "sync",
        )
        .await;

        let events = crate::multi_agent_bridge::events().expect("bridge installed");
        let mut payload = TeamEventPayload::new();
        payload.insert(
            "recipient".to_string(),
            Value::String("m03-target".to_string()),
        );
        events.emit(TeamEvent::P2pReceived, payload).await;

        // 注销本用例的探针，别把回调留给后续用例（进程级框架）。
        fw.unregister_namespace(NS).await;
        let got = seen.lock().expect("lock");
        assert_eq!(got.len(), 1, "probe handler must have been triggered once");
        assert_eq!(got[0]["recipient"], Value::String("m03-target".into()));
    }

    /// P2: executor instrumentation. The global observer is process-wide, so
    /// the instrumentation tests serialize on this lock and clear it on exit.
    #[cfg(feature = "multi_agent")]
    mod team_execution_instrumentation {
        use super::*;
        use std::time::Duration;

        use crate::multi_agent::execution::{
            set_team_execution_observer, TeamCancelReason, TeamEventSink, TeamExecutionEvent,
            TeamExecutionEventType, TeamExecutionObserver, TeamExecutionService,
            TeamExecutionStatus, TeamRunner, TeamStartRequest,
        };

        static OBSERVER_TEST_LOCK: Mutex<()> = Mutex::new(());

        fn observer_guard() -> std::sync::MutexGuard<'static, ()> {
            OBSERVER_TEST_LOCK
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
        }

        #[derive(Default)]
        struct RecordingSink {
            events: Mutex<Vec<TeamExecutionEvent>>,
        }

        impl RecordingSink {
            fn types(&self) -> Vec<TeamExecutionEventType> {
                self.events
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .iter()
                    .map(|event| event.event_type)
                    .collect()
            }

            fn events_of(&self, event_type: TeamExecutionEventType) -> Vec<TeamExecutionEvent> {
                self.events
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .iter()
                    .filter(|event| event.event_type == event_type)
                    .cloned()
                    .collect()
            }

            async fn wait_for(&self, event_type: TeamExecutionEventType) {
                for _ in 0..400 {
                    if !self.events_of(event_type).is_empty() {
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                panic!("timed out waiting for {event_type:?}");
            }
        }

        impl TeamEventSink for RecordingSink {
            fn publish(&self, event: TeamExecutionEvent) {
                self.events
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(event);
            }
        }

        struct IdleRunner;

        #[async_trait]
        impl TeamRunner for IdleRunner {
            async fn run(&self, _session_id: &str, _message: Value) -> Result<Value, BaseError> {
                Ok(Value::Null)
            }
        }

        struct SlowAgent {
            card: AgentCard,
            ability: BaseAbilityManager,
            prompt: SystemPromptBuilder,
        }

        impl SlowAgent {
            fn new(id: &str) -> Self {
                Self {
                    card: AgentCard::new(id, id, "slow"),
                    ability: BaseAbilityManager::new(),
                    prompt: SystemPromptBuilder::new(),
                }
            }
        }

        #[async_trait]
        impl BaseAgent for SlowAgent {
            fn card(&self) -> &AgentCard {
                &self.card
            }
            fn ability_manager(&self) -> &BaseAbilityManager {
                &self.ability
            }
            fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager {
                &mut self.ability
            }
            fn prompt_builder(&self) -> &SystemPromptBuilder {
                &self.prompt
            }
            fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
                &mut self.prompt
            }
            async fn register_rail(&mut self, _rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
                Ok(())
            }
            async fn invoke(
                &mut self,
                _inputs: Value,
                _session: Option<Session>,
            ) -> Result<Value, BaseError> {
                tokio::time::sleep(Duration::from_secs(60)).await;
                Ok(serde_json::json!({"slow": true}))
            }
            fn stream(
                self: Box<Self>,
                _inputs: Value,
                _session: Option<Session>,
            ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
                drop(self);
                Box::pin(futures::stream::empty())
            }
        }

        async fn register_agent(id: &str, factory: AgentFactory) {
            let _ = Runner::global();
            Runner::global()
                .write()
                .await
                .add_agent(AgentCard::new(id, id, "p2"), factory, "");
        }

        async fn install_observer(svc: &Arc<TeamExecutionService>, sink: &Arc<RecordingSink>) {
            let sink_ref: Arc<dyn TeamEventSink> = sink.clone();
            svc.set_event_sink(Some(sink_ref));
            let observer: Arc<dyn TeamExecutionObserver> = svc.clone();
            set_team_execution_observer(Some(observer));
        }

        fn start_task(svc: &TeamExecutionService, session_id: &str, supervisor_id: &str) -> String {
            svc.start(
                Arc::new(IdleRunner),
                TeamStartRequest::new("team", session_id, supervisor_id, Value::Null),
            )
            .expect("start")
            .task_id
        }

        fn session(session_id: &str, agent_id: &str) -> Session {
            Session::with_agent(Some(session_id), agent_id)
        }

        /// T-220/T-221/T-222: supervisor and workers each get start/end events
        /// with the right role, and parallel workers do not cross their ids.
        #[tokio::test]
        async fn team_t_220_222_supervisor_and_parallel_workers_report_events() {
            let _guard = observer_guard();
            let svc = Arc::new(TeamExecutionService::new());
            let sink = Arc::new(RecordingSink::default());
            install_observer(&svc, &sink).await;

            {
                let id = "p2-sup";
                let factory: AgentFactory =
                    Arc::new(|| Box::new(DummyAgent::new("p2-sup")) as Box<dyn BaseAgent>);
                register_agent(id, factory).await;
            }
            for id in ["p2-w1", "p2-w2"] {
                let owned = id.to_string();
                let factory: AgentFactory =
                    Arc::new(move || Box::new(DummyAgent::new(&owned)) as Box<dyn BaseAgent>);
                register_agent(id, factory).await;
            }

            let session_id = "p2-session-events";
            let task_id = start_task(&svc, session_id, "p2-sup");
            let executor = crate::multi_agent_bridge::executor().expect("bridge installed");

            executor
                .run_agent(
                    "p2-sup",
                    serde_json::json!({}),
                    Some(session(session_id, "p2-sup")),
                )
                .await
                .expect("supervisor run");
            let (w1, w2) = tokio::join!(
                executor.run_agent(
                    "p2-w1",
                    serde_json::json!({}),
                    Some(session(session_id, "p2-w1")),
                ),
                executor.run_agent(
                    "p2-w2",
                    serde_json::json!({}),
                    Some(session(session_id, "p2-w2")),
                ),
            );
            w1.expect("worker 1 run");
            w2.expect("worker 2 run");

            let starts = sink.events_of(TeamExecutionEventType::AgentStarted);
            let ends = sink.events_of(TeamExecutionEventType::AgentCompleted);
            assert_eq!(starts.len(), 3, "one start per agent");
            assert_eq!(ends.len(), 3, "one end per agent");
            for (event_type, events) in [
                (TeamExecutionEventType::AgentStarted, &starts),
                (TeamExecutionEventType::AgentCompleted, &ends),
            ] {
                for event in events {
                    let agent_id = event.agent_id.as_deref().expect("agent id");
                    let expected_role = if agent_id == "p2-sup" {
                        "supervisor"
                    } else {
                        "worker"
                    };
                    assert_eq!(event.role.as_deref(), Some(expected_role), "{event_type:?}");
                    assert_eq!(event.payload["agentId"], agent_id);
                    assert_eq!(event.payload["role"], expected_role);
                }
            }
            let started_ids: HashSet<&str> = starts
                .iter()
                .filter_map(|event| event.agent_id.as_deref())
                .collect();
            assert_eq!(
                started_ids,
                HashSet::from(["p2-sup", "p2-w1", "p2-w2"]),
                "parallel workers must not cross their ids"
            );
            assert_eq!(svc.status(&task_id), Some(TeamExecutionStatus::Accepted));
            set_team_execution_observer(None);
        }

        /// T-223: the executor stops waiting as soon as the turn's token fires.
        #[tokio::test]
        async fn team_t_223_cancel_token_aborts_the_executor_await() {
            let _guard = observer_guard();
            let svc = Arc::new(TeamExecutionService::new());
            let sink = Arc::new(RecordingSink::default());
            install_observer(&svc, &sink).await;

            let factory: AgentFactory =
                Arc::new(|| Box::new(SlowAgent::new("p2-slow")) as Box<dyn BaseAgent>);
            register_agent("p2-slow", factory).await;

            let session_id = "p2-session-cancel";
            let task_id = start_task(&svc, session_id, "p2-sup");
            let executor = crate::multi_agent_bridge::executor().expect("bridge installed");
            let call = tokio::spawn(async move {
                executor
                    .run_agent(
                        "p2-slow",
                        serde_json::json!({}),
                        Some(session(session_id, "p2-slow")),
                    )
                    .await
            });

            sink.wait_for(TeamExecutionEventType::AgentStarted).await;
            assert!(svc
                .cancel(&task_id, TeamCancelReason::Explicit)
                .expect("cancel"));

            let result = tokio::time::timeout(Duration::from_secs(5), call)
                .await
                .expect("executor must stop waiting on cancel")
                .expect("join");
            let error = result.expect_err("cancelled run must return an error");
            assert!(error.to_dict()["message"]
                .as_str()
                .unwrap_or_default()
                .contains("TEAM_CANCELLED"));
            assert_eq!(svc.status(&task_id), Some(TeamExecutionStatus::Cancelled));
            assert!(
                sink.events_of(TeamExecutionEventType::AgentCompleted)
                    .is_empty(),
                "an aborted await must not report a completed agent"
            );
            set_team_execution_observer(None);
        }

        /// Simulates cancel racing a worker completion: the observer cancels
        /// the turn before forwarding the end callback.
        struct CancelThenForward {
            svc: Arc<TeamExecutionService>,
            task_id: String,
        }

        impl TeamExecutionObserver for CancelThenForward {
            fn on_agent_start(
                &self,
                session_id: &str,
                agent_id: &str,
            ) -> Option<tokio_util::sync::CancellationToken> {
                self.svc.agent_started(session_id, agent_id)
            }

            fn on_agent_end(
                &self,
                session_id: &str,
                agent_id: &str,
                result: &Result<Value, BaseError>,
            ) {
                let _ = self
                    .svc
                    .cancel(&self.task_id, TeamCancelReason::UserBargeIn);
                self.svc.agent_finished(session_id, agent_id, result);
            }
        }

        /// T-224: a worker result arriving after cancel becomes TEAM_LATE and
        /// never produces a merge broadcast.
        #[tokio::test]
        async fn team_t_224_late_worker_result_after_cancel_is_not_merged() {
            let _guard = observer_guard();
            let svc = Arc::new(TeamExecutionService::new());
            let sink = Arc::new(RecordingSink::default());
            let sink_ref: Arc<dyn TeamEventSink> = sink.clone();
            svc.set_event_sink(Some(sink_ref));

            let factory: AgentFactory =
                Arc::new(|| Box::new(DummyAgent::new("p2-late")) as Box<dyn BaseAgent>);
            register_agent("p2-late", factory).await;

            let session_id = "p2-session-late";
            let task_id = start_task(&svc, session_id, "p2-sup");
            set_team_execution_observer(Some(Arc::new(CancelThenForward {
                svc: Arc::clone(&svc),
                task_id: task_id.clone(),
            })));

            let executor = crate::multi_agent_bridge::executor().expect("bridge installed");
            executor
                .run_agent(
                    "p2-late",
                    serde_json::json!({}),
                    Some(session(session_id, "p2-late")),
                )
                .await
                .expect("worker run completes");

            let late = sink
                .events_of(TeamExecutionEventType::TeamLate)
                .pop()
                .expect("late event");
            assert_eq!(late.payload["delivery"], "drop");
            assert_eq!(late.payload["agentId"], "p2-late");
            assert!(sink
                .events_of(TeamExecutionEventType::TeamMerged)
                .is_empty());
            assert_eq!(svc.status(&task_id), Some(TeamExecutionStatus::Cancelled));
            set_team_execution_observer(None);
        }

        /// T-225: an installed observer does not change non-team calls.
        #[tokio::test]
        async fn team_t_225_non_team_call_is_uninstrumented() {
            let _guard = observer_guard();
            let svc = Arc::new(TeamExecutionService::new());
            let sink = Arc::new(RecordingSink::default());
            install_observer(&svc, &sink).await;

            let factory: AgentFactory =
                Arc::new(|| Box::new(DummyAgent::new("p2-plain")) as Box<dyn BaseAgent>);
            register_agent("p2-plain", factory).await;

            let executor = crate::multi_agent_bridge::executor().expect("bridge installed");
            let out = executor
                .run_agent(
                    "p2-plain",
                    serde_json::json!({"ping": 1}),
                    Some(session("p2-no-team-turn", "p2-plain")),
                )
                .await
                .expect("non-team run");
            assert_eq!(out["dummy"], serde_json::json!(true));
            assert!(
                sink.types().is_empty(),
                "a session without an active team turn must stay silent"
            );

            // No session at all behaves exactly like the old path too.
            let out = executor
                .run_agent("p2-plain", serde_json::json!({"ping": 2}), None)
                .await
                .expect("session-less run");
            assert_eq!(out["dummy"], serde_json::json!(true));
            assert!(sink.types().is_empty());
            set_team_execution_observer(None);
        }
    }
}
