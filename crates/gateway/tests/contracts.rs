use async_trait::async_trait;
use futures::Stream;
use openjiuwen_core::{
    agents::{
        runtime::{
            self,
            react::{ReactAgentFactory, ReactRuntimeConfig},
            store::InMemorySessionStore,
            Cancellation, ContextualTool, ExecutionBackend, ToolDecision, ToolExecutionContext,
            ToolGate, WorkspaceBinding,
        },
        AgentCard, ReActAgent,
    },
    common::exception::BaseError,
    models::{
        AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
        ModelClientConfig, ToolCall,
    },
    tools::ToolInfo,
};
use openjiuwen_gateway::{
    channel::*, core_run::*, cron::*, model::*, store::FileGatewayStore, tools::ScheduleCreateTool,
    Error, Result,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    pin::Pin,
    sync::{
        atomic::{AtomicI64, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::sync::oneshot;

const FIRE: i64 = 1792980000;
#[cfg(feature = "feishu")]
#[path = "feishu_faults/mod.rs"]
mod feishu_faults;
#[cfg(feature = "feishu")]
#[path = "feishu_websocket/mod.rs"]
mod feishu_websocket;
#[cfg(feature = "openai")]
#[path = "live_model/mod.rs"]
mod live_model;
#[path = "management/mod.rs"]
mod management;
#[cfg(feature = "sqlite")]
#[path = "process_scenarios/mod.rs"]
mod process_scenarios;
#[path = "runtime_scenarios/mod.rs"]
mod runtime_scenarios;
mod time_rules;
#[cfg(feature = "wechat")]
#[path = "wechat/mod.rs"]
mod wechat;
struct TestClock(AtomicI64);
impl Clock for TestClock {
    fn now(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}
struct Policy;
impl GatewayPolicy for Policy {
    fn check_binding(&self, b: &Binding) -> Result<()> {
        if b.owner != "owner" || b.target.tenant_id != "tenant-A" {
            Err(Error::Denied("owner".into()))
        } else {
            Ok(())
        }
    }
    fn allowed_tools(&self, b: &Binding, kind: RunKind) -> Result<BTreeSet<String>> {
        self.check_binding(b)?;
        Ok([if kind == RunKind::Chat {
            "schedule_create"
        } else {
            "daily_task"
        }
        .to_owned()]
        .into())
    }
}
struct Gate;
#[async_trait]
impl ToolGate for Gate {
    async fn decide(
        &self,
        _: &ToolExecutionContext,
        _: &ToolCall,
    ) -> runtime::Result<ToolDecision> {
        Ok(ToolDecision::Allow)
    }
}
struct Business(Arc<AtomicUsize>);
#[async_trait]
impl ContextualTool for Business {
    fn name(&self) -> &str {
        "daily_task"
    }
    async fn invoke(&self, _: &ToolExecutionContext, _: Value) -> runtime::Result<Value> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(json!({"daily":"done"}))
    }
}
struct FixtureModel {
    chat_schedule: JobSpec,
    calls: AtomicUsize,
    cron: bool,
    history: Arc<Mutex<Vec<Vec<String>>>>,
}
#[async_trait]
impl BaseModelClient for FixtureModel {
    async fn invoke(
        &self,
        _: &str,
        messages: &[BaseMessage],
        _: Option<&[ToolInfo]>,
    ) -> std::result::Result<AssistantMessage, BaseError> {
        self.history
            .lock()
            .unwrap()
            .push(messages.iter().map(|m| m.content_str()).collect());
        if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
            let (name, args) = if self.cron {
                ("daily_task", json!({}))
            } else {
                (
                    "schedule_create",
                    serde_json::to_value(&self.chat_schedule).unwrap(),
                )
            };
            Ok(AssistantMessage::with_tool_calls(
                "",
                vec![ToolCall::new("call-one", name, &args.to_string())],
            ))
        } else {
            Ok(AssistantMessage::new(if self.cron {
                "daily result"
            } else {
                "job saved"
            }))
        }
    }
    fn stream(
        &self,
        _: &str,
        _: &[BaseMessage],
        _: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = std::result::Result<AssistantMessageChunk, BaseError>> + Send>>
    {
        Box::pin(futures::stream::empty())
    }
}
struct FakeAdapter {
    sends: AtomicUsize,
    targets: Mutex<Vec<Target>>,
    fail_at: usize,
    proactive: bool,
}
impl FakeAdapter {
    fn new(fail_at: usize) -> Self {
        Self {
            sends: AtomicUsize::new(0),
            targets: Mutex::new(vec![]),
            fail_at,
            proactive: true,
        }
    }
}
#[async_trait]
impl ChannelAdapter for FakeAdapter {
    fn capabilities(&self) -> ChannelCapabilities {
        ChannelCapabilities {
            proactive_text: self.proactive,
            idempotent_send: true,
        }
    }
    async fn run(
        &self,
        _: InboundSink,
        stop: Cancellation,
        ready: oneshot::Sender<()>,
    ) -> Result<()> {
        let _ = ready.send(());
        stop.cancelled().await;
        Ok(())
    }
    async fn send(&self, d: &Delivery) -> std::result::Result<String, SendFailure> {
        let n = self.sends.fetch_add(1, Ordering::SeqCst) + 1;
        self.targets.lock().unwrap().push(d.binding.target.clone());
        if n == self.fail_at {
            Err(SendFailure {
                message: "rate limited".into(),
                retryable: true,
                uncertain: false,
                retry_after_secs: Some(2),
            })
        } else {
            Ok(format!("receipt-{n}"))
        }
    }
}
fn spec() -> JobSpec {
    JobSpec {
        schedule: Schedule {
            expression: "0 10 * * 1-5".into(),
            timezone: "Asia/Shanghai".into(),
        },
        prompt: "execute daily task".into(),
    }
}
fn binding() -> Binding {
    Binding {
        owner: "owner".into(),
        target: Target {
            instance_id: "bot-A".into(),
            tenant_id: "tenant-A".into(),
            conversation_id: "group-7".into(),
            thread_id: None,
        },
    }
}
fn event() -> VerifiedMessage {
    VerifiedMessage {
        event_id: "evt001".into(),
        binding: binding(),
        text: "UNIQUE_CREATION_CONTEXT: create weekdays schedule".into(),
    }
}
struct Fixture {
    dir: tempfile::TempDir,
    store: Arc<FileGatewayStore>,
    clock: Arc<TestClock>,
    core: CoreDeps,
    adapter: Arc<FakeAdapter>,
    channel: ChannelService,
    jobs: Arc<JobService>,
    business: Arc<AtomicUsize>,
    history: Arc<Mutex<Vec<Vec<String>>>>,
}
impl Fixture {
    fn new() -> Self {
        Self::with_schedule(spec())
    }
    fn with_schedule(chat_schedule: JobSpec) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let store =
            Arc::new(FileGatewayStore::open_exclusive(root.join("cron_jobs.json")).unwrap());
        let clock = Arc::new(TestClock(AtomicI64::new(FIRE - 60)));
        let business = Arc::new(AtomicUsize::new(0));
        let history = Arc::new(Mutex::new(vec![]));
        let h = history.clone();
        let factory: Arc<dyn ReactAgentFactory> = Arc::new(move |ctx: &ToolExecutionContext| {
            let mut a = ReActAgent::new(AgentCard::new(&ctx.identity.agent_id, "fixture", ""));
            a.set_llm(Some(Model::with_client(
                Box::new(FixtureModel {
                    chat_schedule: chat_schedule.clone(),
                    calls: AtomicUsize::new(0),
                    cron: ctx.identity.agent_id == "cron",
                    history: h.clone(),
                }),
                ModelClientConfig::new("OpenAI", "fixture", "https://unused.invalid"),
                None,
            )));
            Ok(a)
        });
        let core = CoreDeps {
            store: Arc::new(InMemorySessionStore::default()),
            factory,
            gate: Arc::new(Gate),
            workspace: WorkspaceBinding {
                backend: ExecutionBackend::LocalControlled,
                project_id: "test".into(),
                repo_id: None,
                worktree_id: None,
                root: root.clone(),
                cwd: root.clone(),
                data_dir: root.clone(),
                temp_dir: root,
                branch: None,
            },
            tools: vec![RegisteredTool {
                tool: Arc::new(Business(business.clone())),
                schema: ToolInfo::new(
                    "daily_task",
                    "business",
                    json!({"type":"object","properties":{}}),
                ),
            }],
            policy: Arc::new(Policy),
            config: ReactRuntimeConfig {
                context_processing: false,
                streaming: false,
                max_iterations: 4,
                ..Default::default()
            },
            capacity: Some(Arc::new(tokio::sync::Semaphore::new(1))),
        };
        let adapter = Arc::new(FakeAdapter::new(2));
        let mut channel = ChannelService::new(store.clone(), core.clone(), clock.clone());
        channel.register("bot-A", adapter.clone()).unwrap();
        let jobs = Arc::new(JobService::new(
            store.clone(),
            channel.capabilities(),
            core.clone(),
            clock.clone(),
        ));
        channel
            .register_run_tool(ScheduleCreateTool::registered(jobs.clone()))
            .unwrap();
        Self {
            dir,
            store,
            clock,
            core,
            adapter,
            channel,
            jobs,
            business,
            history,
        }
    }
    fn cron(&self) -> CronService {
        CronService::new(
            self.store.clone(),
            self.core.clone(),
            self.channel.outbox(),
            self.clock.clone(),
            CronConfig::default(),
        )
        .unwrap()
    }
}

#[tokio::test]
async fn real_core_creation_occurrence_and_delivery_retry_are_separate() {
    let f = Fixture::new();
    let sink = f.channel.inbound("bot-A").unwrap();
    assert!(matches!(sink.accept(event()).unwrap(), Accepted::New(_)));
    assert!(matches!(
        sink.accept(event()).unwrap(),
        Accepted::Duplicate(_)
    ));
    let mut changed = event();
    changed.text = "different".into();
    assert!(sink.accept(changed).is_err());
    assert!(f.channel.run_one().await.unwrap());
    assert_eq!(f.jobs.list("owner").unwrap().len(), 1);
    assert_eq!(f.business.load(Ordering::SeqCst), 0);
    let out = f.channel.outbox();
    assert!(out.send_one(FIRE - 60).await.unwrap());
    let cron = f.cron();
    f.clock.0.store(FIRE, Ordering::SeqCst);
    assert_eq!(cron.tick(FIRE).unwrap().len(), 1);
    assert!(cron.tick(FIRE).unwrap().is_empty());
    assert!(cron.run_one().await.unwrap());
    assert_eq!(f.business.load(Ordering::SeqCst), 1);
    assert!(out.send_one(FIRE).await.unwrap());
    assert!(!out.send_one(FIRE + 1).await.unwrap());
    assert!(out.send_one(FIRE + 2).await.unwrap());
    assert_eq!(f.business.load(Ordering::SeqCst), 1);
    assert_eq!(f.adapter.sends.load(Ordering::SeqCst), 3);
    assert!(f
        .adapter
        .targets
        .lock()
        .unwrap()
        .iter()
        .all(|t| t == &binding().target));
    let state = f.store.snapshot().unwrap();
    assert_eq!(state.work.len(), 2);
    assert!(state
        .work
        .values()
        .all(|w| w.status == WorkStatus::Completed));
    assert!(state
        .deliveries
        .values()
        .all(|d| d.status == DeliveryStatus::Delivered));
    let ids: Vec<_> = state
        .work
        .values()
        .map(|w| w.identity.session_id.clone())
        .collect();
    assert_ne!(ids[0], ids[1]);
    let prompts = f.history.lock().unwrap();
    assert_eq!(prompts.len(), 4);
    assert!(prompts[0]
        .iter()
        .any(|p| p.contains("UNIQUE_CREATION_CONTEXT")));
    assert!(!prompts[2]
        .iter()
        .any(|p| p.contains("UNIQUE_CREATION_CONTEXT")));
}
#[test]
fn file_exclusive_lock_corruption_and_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cron_jobs.json");
    let store = FileGatewayStore::open_exclusive(&path).unwrap();
    assert!(FileGatewayStore::open_exclusive(&path).is_err());
    let revision = store.snapshot().unwrap().revision;
    drop(store);
    let reopened = FileGatewayStore::open_exclusive(&path).unwrap();
    assert_eq!(reopened.snapshot().unwrap().revision, revision);
    drop(reopened);
    std::fs::write(&path, b"{broken").unwrap();
    assert!(FileGatewayStore::open_exclusive(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"{broken");
}
#[test]
fn schedule_calendar_and_validation() {
    assert_eq!(spec().schedule.next_after(FIRE - 60).unwrap(), FIRE);
    let friday = chrono::DateTime::parse_from_rfc3339("2026-10-30T10:00:00+08:00")
        .unwrap()
        .timestamp();
    let monday = chrono::DateTime::parse_from_rfc3339("2026-11-02T10:00:00+08:00")
        .unwrap()
        .timestamp();
    assert_eq!(spec().schedule.next_after(friday).unwrap(), monday);
    assert!(Schedule {
        expression: "0 10 1 * 1".into(),
        timezone: "Asia/Shanghai".into()
    }
    .next_after(FIRE)
    .is_err());
    assert!(Schedule {
        expression: "* * * * * * * *".into(),
        timezone: "UTC".into()
    }
    .next_after(FIRE)
    .is_err());
    assert!(Schedule {
        expression: "0 10 * * *".into(),
        timezone: "invalid".into()
    }
    .next_after(FIRE)
    .is_err());
}
#[test]
fn job_idempotency_revision_and_owner_guards() {
    let f = Fixture::new();
    let job = f.jobs.create(spec(), binding(), "key".into()).unwrap();
    assert_eq!(
        f.jobs.create(spec(), binding(), "key".into()).unwrap().id,
        job.id
    );
    let mut changed = spec();
    changed.prompt = "changed".into();
    assert!(f
        .jobs
        .create(changed.clone(), binding(), "key".into())
        .is_err());
    assert!(f.jobs.get(&job.id, "other").is_err());
    let updated = f.jobs.update(&job.id, "owner", 1, changed).unwrap();
    assert_eq!(updated.revision, 2);
    assert!(f.jobs.set_enabled(&job.id, "owner", 1, false).is_err());
    f.jobs.set_enabled(&job.id, "owner", 2, false).unwrap();
    assert!(f.cron().tick(FIRE).unwrap().is_empty());
}
#[tokio::test]
async fn overlap_and_misfire_are_recorded_without_duplicate_execution() {
    let f = Fixture::new();
    f.jobs.create(spec(), binding(), "key".into()).unwrap();
    let cron = f.cron();
    cron.tick(FIRE).unwrap();
    cron.tick(FIRE + 86400).unwrap();
    let state = f.store.snapshot().unwrap();
    assert_eq!(
        state
            .work
            .values()
            .filter(|w| w.status == WorkStatus::Skipped)
            .count(),
        1
    );
    assert!(cron.run_one().await.unwrap());
    assert!(!cron.run_one().await.unwrap());
    assert_eq!(f.business.load(Ordering::SeqCst), 1);
    cron.tick(FIRE + 2 * 86400 + 61).unwrap();
    assert_eq!(
        f.store
            .snapshot()
            .unwrap()
            .work
            .values()
            .filter(|w| w.status == WorkStatus::Skipped)
            .count(),
        2
    );
}
#[tokio::test]
async fn start_stop_releases_all_workers_and_file_lock() {
    let f = Fixture::new();
    let cron = f.cron();
    let path = f.store.path().to_path_buf();
    let mut cr = cron.start().await.unwrap();
    let mut ch = f.channel.start().await.unwrap();
    cr.shutdown(Duration::from_secs(1)).await.unwrap();
    ch.shutdown(Duration::from_secs(1)).await.unwrap();
    drop(cr);
    drop(ch);
    drop(f.jobs);
    drop(f.store);
    drop(f.core);
    let reopened = FileGatewayStore::open_exclusive(path).unwrap();
    assert_eq!(reopened.snapshot().unwrap().work.len(), 0);
    drop(reopened);
    drop(f.dir);
}

#[tokio::test]
async fn completed_core_snapshot_repairs_missing_outbox_without_reexecution() {
    let f = Fixture::new();
    f.channel.inbound("bot-A").unwrap().accept(event()).unwrap();
    f.channel.run_one().await.unwrap();
    let mut interrupted = f.store.snapshot().unwrap();
    for w in interrupted.work.values_mut() {
        w.status = WorkStatus::Running;
        w.result = None;
    }
    interrupted.deliveries.clear();
    // Fault fixture: Core committed completion, gateway result transaction lost.
    let recovered_dir = tempfile::tempdir().unwrap();
    let path = recovered_dir.path().join("cron_jobs.json");
    std::fs::write(&path, serde_json::to_vec(&interrupted).unwrap()).unwrap();
    let recovered = Arc::new(FileGatewayStore::open_exclusive(&path).unwrap());
    let mut channel = ChannelService::new(recovered.clone(), f.core.clone(), f.clock.clone());
    channel.register("bot-A", f.adapter.clone()).unwrap();
    assert_eq!(channel.reconcile().unwrap(), 1);
    assert_eq!(channel.reconcile().unwrap(), 0);
    assert_eq!(recovered.snapshot().unwrap().deliveries.len(), 1);
    assert!(!channel.run_one().await.unwrap());
    assert_eq!(f.history.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn missing_core_snapshot_and_interrupted_send_are_never_blindly_retried() {
    let f = Fixture::new();
    f.channel.inbound("bot-A").unwrap().accept(event()).unwrap();
    f.channel
        .outbox()
        .enqueue("independent".into(), binding(), "saved result".into(), FIRE)
        .unwrap();
    let mut interrupted = f.store.snapshot().unwrap();
    for w in interrupted.work.values_mut() {
        w.status = WorkStatus::Running;
    }
    for d in interrupted.deliveries.values_mut() {
        d.status = DeliveryStatus::Sending;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cron_jobs.json");
    std::fs::write(&path, serde_json::to_vec(&interrupted).unwrap()).unwrap();
    let store = Arc::new(FileGatewayStore::open_exclusive(path).unwrap());
    let mut channel = ChannelService::new(store.clone(), f.core.clone(), f.clock.clone());
    channel.register("bot-A", f.adapter.clone()).unwrap();
    channel.reconcile().unwrap();
    assert!(!channel.run_one().await.unwrap());
    assert!(!channel.outbox().send_one(FIRE).await.unwrap());
    let s = store.snapshot().unwrap();
    assert!(s.work.values().all(|w| w.status == WorkStatus::NeedsReview));
    assert!(s
        .deliveries
        .values()
        .all(|d| d.status == DeliveryStatus::NeedsReview));
    assert_eq!(f.business.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn duplicate_live_service_and_adapter_start_failure_are_reported() {
    let f = Fixture::new();
    let mut first = f.cron().start().await.unwrap();
    assert!(f.cron().start().await.is_err());
    assert!(f.cron().reconcile().is_err());
    first.shutdown(Duration::from_secs(1)).await.unwrap();
    struct Broken;
    #[async_trait]
    impl ChannelAdapter for Broken {
        fn capabilities(&self) -> ChannelCapabilities {
            ChannelCapabilities {
                proactive_text: false,
                idempotent_send: false,
            }
        }
        async fn run(&self, _: InboundSink, _: Cancellation, _: oneshot::Sender<()>) -> Result<()> {
            Err(Error::Service("cannot bind".into()))
        }
        async fn send(&self, _: &Delivery) -> std::result::Result<String, SendFailure> {
            unreachable!()
        }
    }
    let mut c = ChannelService::new(f.store.clone(), f.core.clone(), f.clock.clone());
    c.register("broken", Arc::new(Broken)).unwrap();
    assert!(c.start().await.is_err());
    let mut c = ChannelService::new(f.store.clone(), f.core.clone(), f.clock.clone());
    c.register("bot-A", f.adapter.clone()).unwrap();
    let mut h = c.start().await.unwrap();
    h.shutdown(Duration::from_secs(1)).await.unwrap();
}

#[tokio::test]
async fn accepted_events_keep_order_even_with_clock_reversal() {
    let f = Fixture::new();
    let sink = f.channel.inbound("bot-A").unwrap();
    sink.accept(event()).unwrap();
    f.clock.0.store(FIRE - 120, Ordering::SeqCst);
    let mut second = event();
    second.event_id = "evt002".into();
    second.text = "SECOND".into();
    sink.accept(second).unwrap();
    f.channel.run_one().await.unwrap();
    let state = f.store.snapshot().unwrap();
    let completed = state
        .work
        .values()
        .find(|w| w.status == WorkStatus::Completed)
        .unwrap();
    assert!(completed.prompt.contains("UNIQUE_CREATION_CONTEXT"));
}

async fn eventually(mut condition: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(3), async {
        while !condition() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("background service did not make progress");
}

#[tokio::test]
async fn host_background_loops_complete_both_runs_and_retry_delivery() {
    let f = Fixture::new();
    let sink = f.channel.inbound("bot-A").unwrap();
    let cron = f.cron();
    let mut ch = f.channel.start().await.unwrap();
    let mut cr = cron.start().await.unwrap();
    sink.accept(event()).unwrap();
    eventually(|| {
        f.store.snapshot().unwrap().jobs.len() == 1 && f.adapter.sends.load(Ordering::SeqCst) == 1
    })
    .await;
    f.clock.0.store(FIRE, Ordering::SeqCst);
    eventually(|| f.adapter.sends.load(Ordering::SeqCst) == 2).await;
    assert_eq!(f.business.load(Ordering::SeqCst), 1);
    f.clock.0.store(FIRE + 3, Ordering::SeqCst);
    eventually(|| {
        f.store
            .snapshot()
            .unwrap()
            .deliveries
            .values()
            .filter(|d| d.status == DeliveryStatus::Delivered)
            .count()
            == 2
    })
    .await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(1);
    ch.stop_ingress();
    cr.stop_triggers();
    ch.stop_runs();
    cr.stop_runs();
    ch.drain_ingress(deadline).await.unwrap();
    ch.drain_runs(deadline).await.unwrap();
    cr.drain_runs(deadline).await.unwrap();
    ch.drain_outbound(deadline).await.unwrap();
    assert_eq!(f.business.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn shutdown_deadline_releases_blocked_worker_and_preserves_uncertain_work() {
    let f = Fixture::new();
    f.jobs.create(spec(), binding(), "blocked".into()).unwrap();
    let mut core = f.core.clone();
    core.capacity = Some(Arc::new(tokio::sync::Semaphore::new(0)));
    let cron = CronService::new(
        f.store.clone(),
        core,
        f.channel.outbox(),
        f.clock.clone(),
        CronConfig::default(),
    )
    .unwrap();
    cron.tick(FIRE).unwrap();
    let mut handle = cron.start().await.unwrap();
    eventually(|| {
        f.store
            .snapshot()
            .unwrap()
            .work
            .values()
            .any(|w| w.status == WorkStatus::Running)
    })
    .await;
    assert!(handle.shutdown(Duration::from_millis(20)).await.is_err());
    let recovery = f.cron();
    recovery.reconcile().unwrap();
    assert!(f
        .store
        .snapshot()
        .unwrap()
        .work
        .values()
        .all(|w| w.status == WorkStatus::NeedsReview));
    assert_eq!(f.business.load(Ordering::SeqCst), 0);
}

#[cfg(feature = "sqlite")]
#[tokio::test]
async fn reopened_sqlite_core_repairs_json_result_gap() {
    use openjiuwen_core::agents::runtime::store_sqlite::SqliteSessionStore;
    let f = Fixture::new();
    let db = f.dir.path().join("core.db");
    let mut core = f.core.clone();
    core.store = Arc::new(SqliteSessionStore::open(&db).unwrap());
    let mut c = ChannelService::new(f.store.clone(), core.clone(), f.clock.clone());
    c.register("bot-A", f.adapter.clone()).unwrap();
    c.register_run_tool(ScheduleCreateTool::registered(f.jobs.clone()))
        .unwrap();
    c.inbound("bot-A").unwrap().accept(event()).unwrap();
    c.run_one().await.unwrap();
    let mut state = f.store.snapshot().unwrap();
    for w in state.work.values_mut() {
        w.status = WorkStatus::Running;
        w.result = None;
    }
    state.deliveries.clear();
    drop(c);
    drop(core);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cron_jobs.json");
    std::fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let reopened = Arc::new(FileGatewayStore::open_exclusive(path).unwrap());
    let mut core = f.core.clone();
    core.store = Arc::new(SqliteSessionStore::open(&db).unwrap());
    let c = ChannelService::new(reopened.clone(), core, f.clock.clone());
    c.reconcile().unwrap();
    assert_eq!(reopened.snapshot().unwrap().deliveries.len(), 1);
    assert!(!c.run_one().await.unwrap());
    assert_eq!(f.history.lock().unwrap().len(), 2);
}

#[cfg(feature = "feishu")]
mod feishu_tests {
    use super::*;
    use axum::{
        http::{HeaderMap, HeaderValue},
        routing::post,
        Json, Router,
    };
    use base64::Engine;
    use cbc::cipher::{block_padding::Pkcs7, BlockEncryptMut, KeyIvInit};
    use openjiuwen_gateway::feishu::{FeishuAdapter, FeishuConfig, FeishuReceiveMode};
    fn config() -> FeishuConfig {
        FeishuConfig {
            receive_mode: FeishuReceiveMode::Webhook,
            instance_id: "bot-A".into(),
            tenant_id: "tenant-A".into(),
            app_id: "app-A".into(),
            app_secret: "test-only-secret".into(),
            verification_token: "test-only-token".into(),
            encrypt_key: None,
            listen: "127.0.0.1:0".parse().unwrap(),
            api_base: "https://open.feishu.cn".into(),
            owners: [("ou-42".into(), "owner".into())].into(),
        }
    }
    fn signed(body: &[u8], time: i64) -> HeaderMap {
        let mut h = HeaderMap::new();
        let time = time.to_string();
        let mut d = ring::digest::Context::new(&ring::digest::SHA256);
        for b in [time.as_bytes(), b"nonce", b"test-key", body] {
            d.update(b);
        }
        h.insert(
            "x-lark-request-timestamp",
            HeaderValue::from_str(&time).unwrap(),
        );
        h.insert("x-lark-request-nonce", HeaderValue::from_static("nonce"));
        h.insert(
            "x-lark-signature",
            HeaderValue::from_str(
                &d.finish()
                    .as_ref()
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>(),
            )
            .unwrap(),
        );
        h
    }
    #[test]
    fn plaintext_webhook_metadata_requires_token_without_encrypt_key() {
        let adapter =
            FeishuAdapter::new(config(), Arc::new(TestClock(AtomicI64::new(FIRE)))).unwrap();
        let body = json!({"header":{"token":"test-only-token"},"event":{}}).to_string();
        let complete_headers = signed(body.as_bytes(), FIRE);
        let mut metadata_headers = complete_headers.clone();
        metadata_headers.remove("x-lark-signature");

        // Feishu can include request metadata even without an Encrypt Key.
        // In this configured mode the verification token authenticates plaintext.
        for headers in [&metadata_headers, &complete_headers] {
            assert!(adapter.decode_webhook(headers, body.as_bytes()).is_ok());
            assert!(adapter
                .decode_webhook(headers, br#"{"header":{"token":"wrong"}}"#)
                .is_err());
            assert!(adapter
                .decode_webhook(headers, br#"{"header":{},"event":{}}"#)
                .is_err());
            assert!(adapter
                .decode_webhook(headers, br#"{"encrypt":"ciphertext-without-a-key"}"#)
                .is_err());
        }
    }
    #[test]
    fn signature_encryption_token_and_replay_window() {
        let clock = Arc::new(TestClock(AtomicI64::new(FIRE)));
        let mut cfg = config();
        cfg.encrypt_key = Some("test-key".into());
        let adapter = FeishuAdapter::new(cfg, clock.clone()).unwrap();
        let clear =
            json!({"type":"url_verification","token":"test-only-token","challenge":"hello"})
                .to_string();
        assert!(adapter
            .decode_webhook(&HeaderMap::new(), clear.as_bytes())
            .is_err());
        assert!(adapter
            .decode_webhook(&signed(clear.as_bytes(), FIRE - 301), clear.as_bytes())
            .is_err());
        assert!(adapter
            .decode_webhook(&signed(clear.as_bytes(), FIRE), clear.as_bytes())
            .is_ok());
        let mut wrong_signature = signed(clear.as_bytes(), FIRE);
        wrong_signature.insert("x-lark-signature", HeaderValue::from_static("wrong"));
        assert!(adapter
            .decode_webhook(&wrong_signature, clear.as_bytes())
            .is_err());
        let key = ring::digest::digest(&ring::digest::SHA256, b"test-key");
        let iv = [7u8; 16];
        let encrypted = cbc::Encryptor::<aes::Aes256>::new_from_slices(key.as_ref(), &iv)
            .unwrap()
            .encrypt_padded_vec_mut::<Pkcs7>(clear.as_bytes());
        let mut data = iv.to_vec();
        data.extend(encrypted);
        let body =
            json!({"encrypt":base64::engine::general_purpose::STANDARD.encode(data)}).to_string();
        assert_eq!(
            adapter
                .decode_webhook(&signed(body.as_bytes(), FIRE), body.as_bytes())
                .unwrap()["challenge"],
            "hello"
        );
        assert!(adapter
            .decode_webhook(&signed(clear.as_bytes(), FIRE), body.as_bytes())
            .is_err());
        let plain = FeishuAdapter::new(config(), clock).unwrap();
        assert!(plain
            .decode_webhook(&HeaderMap::new(), br#"{"token":"wrong"}"#)
            .is_err());
    }
    #[tokio::test]
    async fn webhook_ack_commits_inbox_and_rejects_cross_tenant_sender() {
        let f = Fixture::new();
        let port = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = port.local_addr().unwrap();
        drop(port);
        let mut cfg = config();
        cfg.listen = addr;
        let adapter = Arc::new(FeishuAdapter::new(cfg, f.clock.clone()).unwrap());
        let sink = f.channel.inbound("bot-A").unwrap();
        let stop = Cancellation::default();
        let (tx, rx) = oneshot::channel();
        let cancel = stop.clone();
        let server = tokio::spawn(async move { adapter.run(sink, cancel, tx).await });
        rx.await.unwrap();
        let mut metadata_headers = HeaderMap::new();
        metadata_headers.insert(
            "x-lark-request-timestamp",
            HeaderValue::from_str(&FIRE.to_string()).unwrap(),
        );
        metadata_headers.insert(
            "x-lark-request-nonce",
            HeaderValue::from_static("http-nonce"),
        );
        let client = reqwest::Client::builder()
            .default_headers(metadata_headers)
            .build()
            .unwrap();
        let url = format!("http://{addr}/feishu/events");
        let mut body = json!({"header":{"token":"test-only-token","app_id":"app-A","tenant_key":"tenant-A","event_id":"evt-http","event_type":"im.message.receive_v1"},"event":{"sender":{"sender_type":"user","sender_id":{"open_id":"ou-42"}},"message":{"message_type":"text","chat_type":"group","chat_id":"group-7","content":"{\"text\":\"create task\"}"}}});
        assert_eq!(
            client.post(&url).json(&body).send().await.unwrap().status(),
            200
        );
        assert_eq!(f.store.snapshot().unwrap().work.len(), 1);
        let disk: State = serde_json::from_slice(&std::fs::read(f.store.path()).unwrap()).unwrap();
        assert_eq!(disk.work.len(), 1);
        assert_eq!(
            client.post(&url).json(&body).send().await.unwrap().status(),
            200
        );
        assert_eq!(f.store.snapshot().unwrap().work.len(), 1);
        body["header"]["app_id"] = json!("other-app");
        assert_eq!(
            client.post(&url).json(&body).send().await.unwrap().status(),
            403
        );
        body["header"]["app_id"] = json!("app-A");
        body["header"]["tenant_key"] = json!("other");
        assert_eq!(
            client.post(&url).json(&body).send().await.unwrap().status(),
            403
        );
        body["header"]["tenant_key"] = json!("tenant-A");
        body["event"]["sender"]["sender_id"]["open_id"] = json!("unmapped");
        assert_eq!(
            client.post(&url).json(&body).send().await.unwrap().status(),
            403
        );
        assert_eq!(f.store.snapshot().unwrap().work.len(), 1);
        stop.cancel();
        server.await.unwrap().unwrap();
    }
    #[tokio::test]
    async fn outbound_http_uses_fixed_target_stable_uuid_and_cached_token() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let tokens = Arc::new(AtomicUsize::new(0));
        let messages = Arc::new(Mutex::new(Vec::<Value>::new()));
        let t = tokens.clone();
        let m = messages.clone();
        let router=Router::new().route("/open-apis/auth/v3/tenant_access_token/internal",post(move||{let t=t.clone();async move{t.fetch_add(1,Ordering::SeqCst);Json(json!({"code":0,"tenant_access_token":"mock-access-token","expire":7200}))}})).route("/open-apis/im/v1/messages",post(move|headers:HeaderMap,Json(value):Json<Value>|{let m=m.clone();async move{assert_eq!(headers["authorization"],"Bearer mock-access-token");let mut messages=m.lock().unwrap();messages.push(value);Json(if messages.len()==1{json!({"code":99991400})}else{json!({"code":0,"data":{"message_id":"platform-id"}})})}}));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let mut cfg = config();
        cfg.api_base = format!("http://{addr}");
        let adapter = FeishuAdapter::new(cfg, Arc::new(TestClock(AtomicI64::new(FIRE)))).unwrap();
        adapter.check_credentials().await.unwrap();
        assert!(messages.lock().unwrap().is_empty());
        let d = Delivery {
            id: new_id(),
            key: "result".into(),
            binding: binding(),
            text: "daily result".into(),
            status: DeliveryStatus::Sending,
            attempts: 1,
            next_retry: FIRE,
            receipt: None,
            error: None,
        };
        assert!(adapter.send(&d).await.unwrap_err().retryable);
        assert_eq!(adapter.send(&d).await.unwrap(), "platform-id");
        assert_eq!(tokens.load(Ordering::SeqCst), 1);
        {
            let sent = messages.lock().unwrap();
            assert_eq!(sent.len(), 2);
            assert!(sent
                .iter()
                .all(|v| v["receive_id"] == "group-7" && v["uuid"] == d.id));
        }
        server.abort();
        let _ = server.await;
    }
}
