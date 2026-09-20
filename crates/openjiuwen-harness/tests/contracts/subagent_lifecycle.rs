use super::*;
use std::{collections::BTreeMap, sync::Mutex, time::Duration};

#[derive(Default)]
struct Resources {
    retained: Mutex<BTreeSet<String>>,
    retain_count: AtomicUsize,
    released: Mutex<BTreeSet<String>>,
    fail_release: std::sync::atomic::AtomicBool,
    allow_recovery: std::sync::atomic::AtomicBool,
}
#[async_trait]
impl ChildResources for Resources {
    async fn retain(&self, child: &ChildSnapshot) -> Result<()> {
        self.retain_count.fetch_add(1, Ordering::SeqCst);
        self.retained
            .lock()
            .unwrap()
            .insert(child.identity.run_id.clone());
        Ok(())
    }
    async fn release(&self, child: &ChildSnapshot) -> Result<()> {
        if self.fail_release.load(Ordering::SeqCst) {
            return Err(RuntimeError::new(ErrorKind::Storage, "release failed"));
        }
        self.retained.lock().unwrap().remove(&child.identity.run_id);
        self.released
            .lock()
            .unwrap()
            .insert(child.identity.run_id.clone());
        Ok(())
    }
    async fn quiesce(&self, _: &ChildSnapshot) -> Result<()> {
        if self.allow_recovery.load(Ordering::SeqCst) {
            Ok(())
        } else {
            Err(RuntimeError::new(
                ErrorKind::Conflict,
                "old process not verified stopped",
            ))
        }
    }
}
struct Factory {
    store: Arc<dyn SessionStore>,
    writes: Arc<AtomicUsize>,
    starts: Arc<AtomicUsize>,
    cancels: Arc<AtomicUsize>,
    contexts: Mutex<BTreeMap<String, ToolExecutionContext>>,
}
struct Runtime {
    ctx: ToolExecutionContext,
    budget: ModelCallBudget,
    executor: DurableToolExecutor,
    starts: Arc<AtomicUsize>,
    cancels: Arc<AtomicUsize>,
    inputs: Mutex<BTreeMap<String, Value>>,
}
impl openjiuwen_harness::HarnessRuntimeFactory for Factory {
    fn bind(
        &self,
        ctx: ToolExecutionContext,
        options: openjiuwen_harness::HarnessBindOptions,
    ) -> Result<Arc<dyn AgentRuntime>> {
        let budget = options.model_budget.ok_or_else(|| {
            RuntimeError::new(ErrorKind::InvalidInput, "child model budget missing")
        })?;
        self.contexts
            .lock()
            .unwrap()
            .insert(ctx.identity.run_id.clone(), ctx.clone());
        Ok(Arc::new(Runtime {
            ctx,
            budget,
            executor: executor(self.store.clone(), &self.writes).with_worker_lease(
                uuid::Uuid::new_v4().to_string(),
                Duration::from_secs(30),
                Arc::new(lease::SystemLeaseClock),
            )?,
            starts: self.starts.clone(),
            cancels: self.cancels.clone(),
            inputs: Mutex::new(BTreeMap::new()),
        }))
    }
}
#[async_trait]
impl AgentRuntime for Runtime {
    async fn start(&self, identity: RunIdentity, input: Value) -> Result<ExecutionSnapshot> {
        assert_eq!(identity, self.ctx.identity);
        self.budget.charge(&identity, "model-attempt-1", 1)?;
        self.starts.fetch_add(1, Ordering::SeqCst);
        if input == "block" {
            std::future::pending::<()>().await;
        }
        let calls = if input == "pause" {
            vec![ToolCall::new("pause", "write", r#"{"text":"child"}"#)]
        } else if input == "deny" {
            vec![ToolCall::new("normal", "forbidden", "{}")]
        } else {
            vec![ToolCall::new("normal", "write", r#"{"text":"child"}"#)]
        };
        self.executor.start(&self.ctx, calls).await
    }
    async fn input(&self, identity: &RunIdentity, request: &str, input: Value) -> Result<()> {
        assert_eq!(identity, &self.ctx.identity);
        let mut inputs = self.inputs.lock().unwrap();
        if inputs.get(request).is_some_and(|old| old != &input) {
            return Err(RuntimeError::new(ErrorKind::Conflict, "changed input"));
        }
        inputs.insert(request.into(), input);
        Ok(())
    }
    async fn resume(
        &self,
        identity: &RunIdentity,
        interrupt: &str,
        request: &str,
        approved: bool,
    ) -> Result<ExecutionSnapshot> {
        assert_eq!(identity, &self.ctx.identity);
        self.executor
            .resume(&self.ctx, interrupt, request, approved)
            .await
    }
    async fn cancel(&self, identity: &RunIdentity) -> Result<()> {
        assert_eq!(identity, &self.ctx.identity);
        self.ctx.cancel.cancel();
        self.cancels.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    async fn snapshot(&self, identity: &RunIdentity) -> Result<ExecutionSnapshot> {
        assert_eq!(identity, &self.ctx.identity);
        self.executor.snapshot(&self.ctx)
    }
    async fn stream(&self, _: &RunIdentity, _: u64) -> Result<Vec<RuntimeEvent>> {
        Err(RuntimeError::new(
            ErrorKind::Unsupported,
            "fixture does not stream",
        ))
    }
}
struct Fixture {
    temp: Temp,
    ctx: ToolExecutionContext,
    registry: Arc<SubagentRegistry>,
    factory: Arc<Factory>,
    resources: Arc<Resources>,
    budget: ModelCallBudget,
    scheduler: SubagentScheduler,
}
impl Fixture {
    fn new(depth: u32, parallel: usize, limit: u64) -> Self {
        let temp = Temp::new();
        let ctx = context(&temp.0);
        let registry =
            Arc::new(SubagentRegistry::open(temp.0.join("children.db"), depth, parallel).unwrap());
        let factory = Arc::new(Factory {
            store: Arc::new(SqliteSessionStore::open(temp.0.join("sessions.db")).unwrap()),
            writes: Arc::new(AtomicUsize::new(0)),
            starts: Arc::new(AtomicUsize::new(0)),
            cancels: Arc::new(AtomicUsize::new(0)),
            contexts: Mutex::new(BTreeMap::new()),
        });
        let resources = Arc::new(Resources::default());
        let budget = ModelCallBudget::open(registry.clone(), ctx.identity.clone(), limit).unwrap();
        let scheduler = SubagentScheduler::new(
            registry.clone(),
            factory.clone(),
            resources.clone(),
            budget.clone(),
        )
        .unwrap();
        Self {
            temp,
            ctx,
            registry,
            factory,
            resources,
            budget,
            scheduler,
        }
    }
    async fn spawn(&self, id: &str, mode: &str) -> ChildSnapshot {
        self.scheduler
            .spawn(&self.ctx, child(&self.ctx, id), mode.into())
            .await
            .unwrap()
    }
    async fn wait(&self, id: &str) -> ChildSnapshot {
        self.scheduler
            .wait(&self.ctx.identity, id, Duration::from_secs(3))
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn scheduler_real_gate_isolation_passive_wait_and_result_restart() {
    let f = Fixture::new(1, 3, 10);
    f.spawn("a1", "pause").await;
    f.spawn("a2", "deny").await;
    let paused = f.wait("a1").await;
    assert_eq!(paused.state, RunState::WaitingInput);
    assert_eq!(f.wait("a2").await.state, RunState::Completed);
    assert_eq!(f.factory.writes.load(Ordering::SeqCst), 0);
    for _ in 0..3 {
        f.wait("a1").await;
        f.scheduler.list(&f.ctx.identity).await.unwrap();
    }
    assert_eq!(f.factory.starts.load(Ordering::SeqCst), 2);
    let interactions = f.registry.interactions(&f.ctx.identity).unwrap();
    assert_eq!(interactions.len(), 1);
    assert_eq!(interactions[0].child, paused.identity);
    assert_eq!(interactions[0].parent_session, f.ctx.identity.session_id);
    f.scheduler
        .input(&f.ctx.identity, "a1", "input-1", Value::Null)
        .await
        .unwrap();
    f.scheduler
        .input(&f.ctx.identity, "a1", "input-1", Value::Null)
        .await
        .unwrap();
    assert!(f
        .scheduler
        .input(&f.ctx.identity, "a1", "input-1", true.into())
        .await
        .is_err());
    let mut wrong = f.ctx.identity.clone();
    wrong.session_id = "wrong".into();
    assert!(f
        .scheduler
        .resume(&wrong, "a1", &interactions[0].interrupt.id, "approve", true)
        .await
        .is_err());
    assert!(f
        .scheduler
        .resume(&f.ctx.identity, "a1", "wrong", "approve", true)
        .await
        .is_err());
    let complete = f
        .scheduler
        .resume(
            &f.ctx.identity,
            "a1",
            &interactions[0].interrupt.id,
            "approve",
            true,
        )
        .await
        .unwrap();
    assert_eq!(complete.state, RunState::Completed);
    assert_eq!(f.factory.writes.load(Ordering::SeqCst), 1);
    assert!(f.resources.released.lock().unwrap().contains("a1"));
    assert!(f
        .registry
        .take_result(&f.ctx.identity, "a1")
        .unwrap()
        .is_some());
    let reopened = SubagentRegistry::open(f.temp.0.join("children.db"), 1, 3).unwrap();
    assert!(reopened
        .take_result(&f.ctx.identity, "a1")
        .unwrap()
        .is_none());
    assert!(f
        .scheduler
        .resume(
            &f.ctx.identity,
            "a1",
            &interactions[0].interrupt.id,
            "approve",
            true
        )
        .await
        .is_err());
    f.scheduler.shutdown().await.unwrap();
}

#[tokio::test]
async fn scheduler_close_only_subtree_parent_cancel_releases_waiting_children() {
    let f = Fixture::new(2, 4, 20);
    f.spawn("one", "pause").await;
    f.wait("one").await;
    f.spawn("two", "pause").await;
    f.wait("two").await;
    let one_ctx = f.factory.contexts.lock().unwrap()["one"].clone();
    assert!(f
        .registry
        .spawn(&one_ctx, child(&one_ctx, &f.ctx.identity.run_id))
        .is_err());
    f.scheduler
        .spawn(&one_ctx, child(&one_ctx, "grand"), "block".into())
        .await
        .unwrap();
    f.scheduler.close(&f.ctx.identity, "one").await.unwrap();
    assert_eq!(f.wait("one").await.state, RunState::Cancelled);
    assert_eq!(
        f.registry.list(&one_ctx.identity).unwrap()[0].state,
        RunState::Cancelled
    );
    assert_eq!(f.wait("two").await.state, RunState::WaitingInput);
    assert!(!f.ctx.cancel.is_cancelled());
    assert!(f
        .scheduler
        .spawn(&one_ctx, child(&one_ctx, "late"), Value::Null)
        .await
        .is_err());
    f.ctx.cancel.cancel();
    // wait returns WaitingInput immediately by design; close awaits finalization.
    f.scheduler.shutdown().await.unwrap();
    assert_eq!(f.wait("two").await.state, RunState::Cancelled);
    assert_eq!(f.resources.released.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn scheduler_admission_fence_and_identity_limits_survive_connections() {
    let f = Fixture::new(1, 1, 10);
    f.spawn("one", "pause").await;
    f.wait("one").await;
    let second = SubagentRegistry::open(f.temp.0.join("children.db"), 1, 1).unwrap();
    assert!(second.spawn(&f.ctx, child(&f.ctx, "two")).is_err());
    f.scheduler.finish_parent(&f.ctx.identity).await.unwrap();
    assert_eq!(
        second.spawn(&f.ctx, child(&f.ctx, "two")).unwrap_err().kind,
        ErrorKind::Cancelled
    );
    let mut unrelated = f.ctx.clone();
    unrelated.identity.run_id = "other".into();
    let mut reused = child(&unrelated, "three");
    reused.identity.session_id = "s-one".into();
    assert_eq!(
        second.spawn(&unrelated, reused).unwrap_err().kind,
        ErrorKind::Conflict
    );
}

#[tokio::test]
async fn model_budget_aggregates_parent_children_and_is_durable() {
    let f = Fixture::new(1, 3, 3);
    assert_eq!(
        f.budget.charge(&f.ctx.identity, "parent-call", 1).unwrap(),
        2
    );
    f.spawn("one", "pause").await;
    f.wait("one").await;
    f.spawn("two", "pause").await;
    f.wait("two").await;
    assert!(f
        .budget
        .charge(&f.ctx.identity, "parent-call-2", 1)
        .is_err());
    assert!(f.budget.charge(&f.ctx.identity, "parent-call", 2).is_err());
    let registry = Arc::new(SubagentRegistry::open(f.temp.0.join("children.db"), 1, 3).unwrap());
    let budget = ModelCallBudget::open(registry, f.ctx.identity.clone(), 3).unwrap();
    assert_eq!(budget.charge(&f.ctx.identity, "parent-call", 1).unwrap(), 0);
    let mut forged = f.ctx.identity.clone();
    forged.agent_id = "wrong".into();
    assert!(budget.charge(&forged, "x", 1).is_err());
    f.scheduler.shutdown().await.unwrap();
}

#[tokio::test]
async fn scheduler_deadline_and_failed_resource_release_are_observable() {
    let mut f = Fixture::new(1, 3, 10);
    f.ctx.deadline = Some(tokio::time::Instant::now() + Duration::from_millis(50));
    f.spawn("one", "block").await;
    assert_eq!(f.wait("one").await.state, RunState::Cancelled);
    assert_eq!(f.factory.cancels.load(Ordering::SeqCst), 1);
    f.ctx.deadline = None;
    f.resources.fail_release.store(true, Ordering::SeqCst);
    f.spawn("two", "complete").await;
    assert_eq!(f.wait("two").await.state, RunState::RecoveryRequired);
    assert!(f.scheduler.close(&f.ctx.identity, "two").await.is_err());
    assert!(f
        .registry
        .take_result(&f.ctx.identity, "two")
        .unwrap()
        .is_none());
    f.resources.fail_release.store(false, Ordering::SeqCst);
    f.resources.allow_recovery.store(true, Ordering::SeqCst);
    // Closed trees remain cancelled on recovery, never replay a completed write.
    f.scheduler.reattach(&f.ctx, "two").await.unwrap();
    f.scheduler.shutdown().await.unwrap();
    assert_eq!(f.factory.writes.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn scheduler_restart_reconciles_original_interrupt_without_start_replay() {
    let f = Fixture::new(1, 3, 10);
    // Simulate persisted child/session from a previous process with no futures.
    let c = f.registry.spawn(&f.ctx, child(&f.ctx, "one")).unwrap();
    let mut ctx = f.ctx.clone();
    ctx.identity = c.identity.clone();
    ctx.allowed_tools = c.allowed_tools.clone();
    let paused = executor(f.factory.store.clone(), &f.factory.writes)
        .start(&ctx, vec![ToolCall::new("pause", "write", "{}")])
        .await
        .unwrap();
    f.registry.update(&paused).unwrap();
    assert!(f.scheduler.reattach(&f.ctx, "one").await.is_err());
    f.resources.allow_recovery.store(true, Ordering::SeqCst);
    let mut narrowed = f.ctx.clone();
    narrowed.allowed_tools.clear();
    assert!(f.scheduler.reattach(&narrowed, "one").await.is_err());
    let restored = f.scheduler.reattach(&f.ctx, "one").await.unwrap();
    assert_eq!(restored.state, RunState::WaitingInput);
    assert_eq!(f.factory.starts.load(Ordering::SeqCst), 0);
    f.scheduler
        .resume(
            &f.ctx.identity,
            "one",
            &restored.pending.unwrap().id,
            "approve",
            true,
        )
        .await
        .unwrap();
    assert_eq!(f.factory.writes.load(Ordering::SeqCst), 1);
    assert!(f
        .registry
        .take_result(&f.ctx.identity, "one")
        .unwrap()
        .is_some());
    f.scheduler.shutdown().await.unwrap();
}

#[tokio::test]
async fn scheduler_unknown_queued_restart_never_replays_start() {
    let f = Fixture::new(1, 3, 10);
    f.registry.spawn(&f.ctx, child(&f.ctx, "one")).unwrap();
    f.resources.allow_recovery.store(true, Ordering::SeqCst);
    assert_eq!(
        f.scheduler.reattach(&f.ctx, "one").await.unwrap().state,
        RunState::RecoveryRequired
    );
    assert_eq!(f.factory.starts.load(Ordering::SeqCst), 0);
    assert_eq!(f.factory.writes.load(Ordering::SeqCst), 0);
}

struct CountModel(Arc<AtomicUsize>);
#[async_trait]
impl openjiuwen_core::foundation::llm::client::BaseModelClient for CountModel {
    async fn invoke(
        &self,
        _: &str,
        _: &[openjiuwen_core::foundation::llm::message::BaseMessage],
        _: Option<&[openjiuwen_core::foundation::tool::tool_info::ToolInfo]>,
    ) -> std::result::Result<
        openjiuwen_core::foundation::llm::message::AssistantMessage,
        openjiuwen_core::common::exception::BaseError,
    > {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(openjiuwen_core::foundation::llm::message::AssistantMessage::new("done"))
    }
    fn stream(
        &self,
        _: &str,
        _: &[openjiuwen_core::foundation::llm::message::BaseMessage],
        _: Option<&[openjiuwen_core::foundation::tool::tool_info::ToolInfo]>,
    ) -> std::pin::Pin<
        Box<
            dyn futures::Stream<
                    Item = std::result::Result<
                        openjiuwen_core::foundation::llm::chunk::AssistantMessageChunk,
                        openjiuwen_core::common::exception::BaseError,
                    >,
                > + Send,
        >,
    > {
        self.0.fetch_add(1, Ordering::SeqCst);
        let mut chunk = openjiuwen_core::foundation::llm::chunk::AssistantMessageChunk::empty();
        chunk.content = Some("done".into());
        Box::pin(futures::stream::iter(vec![Ok(chunk)]))
    }
}
#[tokio::test]
async fn native_react_parent_child_share_budget_invoke_and_stream() {
    use openjiuwen_core::{
        foundation::llm::{model::Model, model_request_config::ModelClientConfig},
        session::session::create_agent_session,
        single_agent::{agent_card::AgentCard, react_agent::ReActAgent},
    };
    for streaming in [false, true] {
        let f = Fixture::new(1, 3, 1);
        let c = f.registry.spawn(&f.ctx, child(&f.ctx, "one")).unwrap();
        let mut child_ctx = f.ctx.clone();
        child_ctx.identity = c.identity;
        let count = Arc::new(AtomicUsize::new(0));
        for (idx, ctx) in [f.ctx.clone(), child_ctx].into_iter().enumerate() {
            let mut agent = ReActAgent::new(AgentCard::new(
                &ctx.identity.agent_id,
                &ctx.identity.agent_id,
                "",
            ));
            agent.set_llm(Some(Model::with_client(
                Box::new(CountModel(count.clone())),
                ModelClientConfig::new("OpenAI", "fixture", "http://localhost"),
                None,
            )));
            Arc::new(openjiuwen_harness::rails::ModelBudgetCallback::new(
                f.budget.clone(),
                ctx.clone(),
            ))
            .install(&mut agent)
            .unwrap();
            let mut session =
                create_agent_session(Some(&ctx.identity.session_id), Some(&ctx.identity.agent_id));
            let response = if streaming {
                agent.react_loop_stream(&mut session, "hello").await
            } else {
                agent.react_loop_invoke(&mut session, "hello").await
            }
            .unwrap();
            if idx == 1 {
                assert_eq!(response["error"]["kind"], "Conflict");
            }
        }
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn concurrent_budget_connections_cannot_overspend() {
    let f = Fixture::new(1, 3, 3);
    let handles: Vec<_> = (0..8)
        .map(|i| {
            let path = f.temp.0.join("children.db");
            let root = f.ctx.identity.clone();
            std::thread::spawn(move || {
                let registry = Arc::new(SubagentRegistry::open(path, 1, 3).unwrap());
                ModelCallBudget::open(registry, root.clone(), 3)
                    .unwrap()
                    .charge(&root, &format!("attempt-{i}"), 1)
                    .is_ok()
            })
        })
        .collect();
    assert_eq!(
        handles
            .into_iter()
            .map(|h| h.join().unwrap() as usize)
            .sum::<usize>(),
        3
    );
}

#[tokio::test]
async fn completed_registry_commit_failure_recovers_without_repeating_effect() {
    let f = Fixture::new(1, 3, 10);
    let db = rusqlite::Connection::open(f.temp.0.join("children.db")).unwrap();
    db.execute_batch("CREATE TRIGGER fail_completion BEFORE UPDATE ON coding_children WHEN NEW.data LIKE '%\"state\":\"Completed\"%' BEGIN SELECT RAISE(ABORT, 'injected'); END;").unwrap();
    f.spawn("one", "complete").await;
    // Completion is not visible until registry persistence succeeds.
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if f.resources.released.lock().unwrap().contains("one") {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(f.wait("one").await.state, RunState::RecoveryRequired);
    assert!(f
        .registry
        .take_result(&f.ctx.identity, "one")
        .unwrap()
        .is_none());
    assert_eq!(f.factory.writes.load(Ordering::SeqCst), 1);
    db.execute_batch("DROP TRIGGER fail_completion").unwrap();
    f.resources.allow_recovery.store(true, Ordering::SeqCst);
    let recovered = f.scheduler.reattach(&f.ctx, "one").await.unwrap();
    assert_eq!(recovered.state, RunState::Completed);
    assert!(f
        .registry
        .take_result(&f.ctx.identity, "one")
        .unwrap()
        .is_some());
    assert_eq!(f.resources.retain_count.load(Ordering::SeqCst), 1);
    f.scheduler.shutdown().await.unwrap();
    assert_eq!(f.factory.writes.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn parent_token_cancels_paused_worker_without_close_command() {
    let f = Fixture::new(1, 3, 10);
    f.spawn("one", "pause").await;
    f.wait("one").await;
    f.ctx.cancel.cancel();
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if f.registry.list(&f.ctx.identity).unwrap()[0].state == RunState::Cancelled {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(f.factory.cancels.load(Ordering::SeqCst), 1);
    assert!(f.resources.released.lock().unwrap().contains("one"));
    f.scheduler.shutdown().await.unwrap();
}

#[tokio::test]
async fn repeated_child_lifecycles_release_all_resource_owners() {
    let f = Fixture::new(1, 3, 100);
    for index in 0..100 {
        let id = format!("cycle-{index}");
        let result = f
            .scheduler
            .spawn_foreground(
                &f.ctx,
                child(&f.ctx, &id),
                "complete".into(),
                Duration::from_secs(3),
            )
            .await
            .unwrap();
        assert_eq!(result.state, RunState::Completed);
    }
    f.scheduler.shutdown().await.unwrap();
    assert_eq!(f.resources.released.lock().unwrap().len(), 100);
    assert!(f.resources.retained.lock().unwrap().is_empty());
    assert_eq!(f.factory.writes.load(Ordering::SeqCst), 100);
}
