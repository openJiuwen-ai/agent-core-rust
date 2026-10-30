use super::*;

#[derive(Clone, Copy)]
enum Mode {
    Echo,
    Fail,
    Block,
}
struct ModelScenario {
    mode: Mode,
    requests: Arc<Mutex<Vec<Vec<String>>>>,
    active: Arc<AtomicUsize>,
}
struct ActiveGuard(Arc<AtomicUsize>);
impl ActiveGuard {
    fn new(active: Arc<AtomicUsize>) -> Self {
        active.fetch_add(1, Ordering::SeqCst);
        Self(active)
    }
}
impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}
#[async_trait]
impl BaseModelClient for ModelScenario {
    async fn invoke(
        &self,
        _: &str,
        messages: &[BaseMessage],
        _: Option<&[ToolInfo]>,
    ) -> std::result::Result<AssistantMessage, BaseError> {
        self.requests
            .lock()
            .unwrap()
            .push(messages.iter().map(|m| m.content_str()).collect());
        match self.mode {
            Mode::Echo => Ok(AssistantMessage::new(
                &messages
                    .iter()
                    .rev()
                    .find(|m| m.role == "user")
                    .unwrap()
                    .content_str(),
            )),
            Mode::Fail => Err(openjiuwen_core::common::exception::build_error(
                openjiuwen_core::common::exception::StatusCode::ModelCallFailed,
                "simulated provider failure",
            )),
            Mode::Block => {
                let _guard = ActiveGuard::new(self.active.clone());
                std::future::pending().await
            }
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
type RecordedRequests = Arc<Mutex<Vec<Vec<String>>>>;
fn core_with(f: &Fixture, mode: Mode) -> (CoreDeps, RecordedRequests, Arc<AtomicUsize>) {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let active = Arc::new(AtomicUsize::new(0));
    let r = requests.clone();
    let a = active.clone();
    let mut core = f.core.clone();
    core.factory = Arc::new(move |ctx: &ToolExecutionContext| {
        let mut agent = ReActAgent::new(AgentCard::new(&ctx.identity.agent_id, "scenario", ""));
        agent.set_llm(Some(Model::with_client(
            Box::new(ModelScenario {
                mode,
                requests: r.clone(),
                active: a.clone(),
            }),
            ModelClientConfig::new("OpenAI", "fixture", "https://unused.invalid"),
            None,
        )));
        Ok(agent)
    });
    (core, requests, active)
}
#[tokio::test]
async fn sequential_chat_runs_preserve_history_and_same_text_with_new_event_is_distinct() {
    let f = Fixture::new();
    let (core, requests, _) = core_with(&f, Mode::Echo);
    let mut channel = ChannelService::new(f.store.clone(), core, f.clock.clone());
    channel.register("bot-A", f.adapter.clone()).unwrap();
    channel
        .register_run_tool(ScheduleCreateTool::registered(f.jobs.clone()))
        .unwrap();
    let sink = channel.inbound("bot-A").unwrap();
    let mut first = event();
    first.text = "remember marker A17".into();
    let a = sink.accept(first.clone()).unwrap();
    assert_eq!(
        sink.accept(first).unwrap(),
        match a {
            Accepted::New(id) => Accepted::Duplicate(id),
            _ => unreachable!(),
        }
    );
    for (id, text) in [
        ("evt002", "recall marker"),
        ("evt003", "same text"),
        ("evt004", "same text"),
    ] {
        let mut msg = event();
        msg.event_id = id.into();
        msg.text = text.into();
        sink.accept(msg).unwrap();
    }
    for _ in 0..4 {
        assert!(channel.run_one().await.unwrap());
    }
    assert!(!channel.run_one().await.unwrap());
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 4);
    assert!(requests[1].iter().any(|s| s == "remember marker A17"));
    let mut works = f
        .store
        .snapshot()
        .unwrap()
        .work
        .into_values()
        .collect::<Vec<_>>();
    works.sort_by_key(|w| w.sequence);
    assert_eq!(
        works.iter().map(|w| w.prompt.as_str()).collect::<Vec<_>>(),
        [
            "remember marker A17",
            "recall marker",
            "same text",
            "same text"
        ]
    );
    assert!(works.iter().all(|w| w.status == WorkStatus::Completed));
    assert_eq!(
        works
            .iter()
            .map(|w| &w.identity.session_id)
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        1
    );
}

#[tokio::test]
async fn provider_failure_records_terminal_failure_without_business_or_success_delivery() {
    let f = Fixture::new();
    let (core, requests, _) = core_with(&f, Mode::Fail);
    let mut channel = ChannelService::new(f.store.clone(), core, f.clock.clone());
    channel.register("bot-A", f.adapter.clone()).unwrap();
    channel
        .register_run_tool(ScheduleCreateTool::registered(f.jobs.clone()))
        .unwrap();
    channel.inbound("bot-A").unwrap().accept(event()).unwrap();
    channel.run_one().await.unwrap();
    let state = f.store.snapshot().unwrap();
    let work = state.work.values().next().unwrap();
    assert_eq!(work.status, WorkStatus::Failed);
    assert!(work.error.is_some());
    assert!(work.result.is_none());
    assert!(state.deliveries.is_empty());
    assert!(state.jobs.is_empty());
    assert_eq!(f.business.load(Ordering::SeqCst), 0);
    assert!(!requests.lock().unwrap().is_empty());
    channel.reconcile().unwrap();
    assert!(!channel.run_one().await.unwrap());
}

#[tokio::test]
async fn shutdown_aborts_blocked_model_future_and_preserves_reviewable_run() {
    let f = Fixture::new();
    let (core, _, active) = core_with(&f, Mode::Block);
    let mut channel = ChannelService::new(f.store.clone(), core.clone(), f.clock.clone());
    channel.register("bot-A", f.adapter.clone()).unwrap();
    channel
        .register_run_tool(ScheduleCreateTool::registered(f.jobs.clone()))
        .unwrap();
    channel.inbound("bot-A").unwrap().accept(event()).unwrap();
    let mut handle = channel.start().await.unwrap();
    eventually(|| active.load(Ordering::SeqCst) == 1).await;
    assert!(handle.shutdown(Duration::from_millis(30)).await.is_err());
    assert_eq!(
        active.load(Ordering::SeqCst),
        0,
        "blocked model future must be dropped"
    );
    let channel = ChannelService::new(f.store.clone(), core, f.clock.clone());
    channel.reconcile().unwrap();
    assert_eq!(
        f.store
            .snapshot()
            .unwrap()
            .work
            .values()
            .next()
            .unwrap()
            .status,
        WorkStatus::NeedsReview
    );
    assert!(!channel.run_one().await.unwrap());
}

#[tokio::test]
async fn sustained_backlog_drains_without_loss_and_retains_per_conversation_history() {
    const N: usize = 120;
    let f = Fixture::new();
    let (core, requests, _) = core_with(&f, Mode::Echo);
    let adapter = Arc::new(FakeAdapter::new(0));
    let mut channel = ChannelService::new(f.store.clone(), core, f.clock.clone());
    channel.register("bot-A", adapter.clone()).unwrap();
    channel
        .register_run_tool(ScheduleCreateTool::registered(f.jobs.clone()))
        .unwrap();
    let sink = channel.inbound("bot-A").unwrap();
    let started = std::time::Instant::now();
    let mut accepted_at = std::collections::BTreeMap::new();
    let mut completed_latency = std::collections::BTreeMap::new();
    let mut delivered_latency = std::collections::BTreeMap::new();
    for i in 0..N {
        let mut msg = event();
        msg.event_id = format!("load-{i}");
        msg.text = format!("load message {i}");
        msg.binding.target.conversation_id = format!("chat-{}", i % 12);
        let at = std::time::Instant::now();
        let Accepted::New(id) = sink.accept(msg).unwrap() else {
            panic!("unique load event")
        };
        accepted_at.insert(id, at);
    }
    let accepted_ms = started.elapsed().as_millis();
    let mut handle = channel.start().await.unwrap();
    tokio::time::timeout(Duration::from_secs(45), async {
        loop {
            let state = f.store.snapshot().unwrap();
            let observed = std::time::Instant::now();
            for work in state
                .work
                .values()
                .filter(|w| w.status == WorkStatus::Completed)
            {
                completed_latency
                    .entry(work.id.clone())
                    .or_insert_with(|| observed.duration_since(accepted_at[&work.id]).as_millis());
            }
            for delivery in state
                .deliveries
                .values()
                .filter(|d| d.status == DeliveryStatus::Delivered)
            {
                let id = delivery.key.strip_prefix("result:").unwrap();
                delivered_latency
                    .entry(id.to_owned())
                    .or_insert_with(|| observed.duration_since(accepted_at[id]).as_millis());
            }
            if state
                .work
                .values()
                .filter(|w| w.status == WorkStatus::Completed)
                .count()
                == N
                && state
                    .deliveries
                    .values()
                    .filter(|d| d.status == DeliveryStatus::Delivered)
                    .count()
                    == N
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    handle.shutdown(Duration::from_secs(2)).await.unwrap();
    assert_eq!(adapter.sends.load(Ordering::SeqCst), N);
    assert_eq!(requests.lock().unwrap().len(), N);
    let state = f.store.snapshot().unwrap();
    assert_eq!(state.sessions.len(), 12);
    assert_eq!(state.work.len(), N);
    assert_eq!(state.deliveries.len(), N);
    let percentiles = |latencies: &std::collections::BTreeMap<String, u128>| {
        assert_eq!(latencies.len(), N);
        let mut sorted = latencies.values().copied().collect::<Vec<_>>();
        sorted.sort();
        json!({"p50_ms":sorted[N.div_ceil(2)-1],"p95_ms":sorted[(N*95).div_ceil(100)-1],"max_ms":sorted[N-1]})
    };
    let result = json!({"messages":N,"conversations":12,"accept_ms":accepted_ms,"total_ms":started.elapsed().as_millis(),
        "state_bytes":std::fs::metadata(f.store.path()).unwrap().len(),"completed":N,"delivered":N,"model":"local echo fixture",
        "completion_latency":percentiles(&completed_latency),"delivery_latency":percentiles(&delivered_latency),
        "latency_definition":"from immediately before durable accept to first observed terminal state; 25ms observation interval; includes backlog wait; local adapter, not Feishu latency"});
    if let Some(path) = std::env::var_os("JIUWEN_VALIDATION_EVIDENCE_DIR") {
        let path = std::path::PathBuf::from(path);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(
            path.join("local-backlog.json"),
            serde_json::to_vec_pretty(&result).unwrap(),
        )
        .unwrap();
    }
    println!("{result}");
}

#[tokio::test]
async fn shutdown_preserves_pending_backlog_and_review_blocks_only_its_own_session() {
    let f = Fixture::new();
    let (blocked_core, _, active) = core_with(&f, Mode::Block);
    let mut channel = ChannelService::new(f.store.clone(), blocked_core, f.clock.clone());
    channel.register("bot-A", f.adapter.clone()).unwrap();
    channel
        .register_run_tool(ScheduleCreateTool::registered(f.jobs.clone()))
        .unwrap();
    let sink = channel.inbound("bot-A").unwrap();
    for i in 0..8 {
        let mut msg = event();
        msg.event_id = format!("queued-{i}");
        msg.text = format!("queued {i}");
        sink.accept(msg).unwrap();
    }
    let original_ids = f
        .store
        .snapshot()
        .unwrap()
        .work
        .into_keys()
        .collect::<BTreeSet<_>>();
    let mut handle = channel.start().await.unwrap();
    eventually(|| active.load(Ordering::SeqCst) == 1).await;
    assert!(handle.shutdown(Duration::from_millis(30)).await.is_err());
    assert_eq!(active.load(Ordering::SeqCst), 0);
    let (core, requests, _) = core_with(&f, Mode::Echo);
    let mut resumed = ChannelService::new(f.store.clone(), core, f.clock.clone());
    resumed.register("bot-A", f.adapter.clone()).unwrap();
    resumed
        .register_run_tool(ScheduleCreateTool::registered(f.jobs.clone()))
        .unwrap();
    resumed.reconcile().unwrap();
    assert!(
        !resumed.run_one().await.unwrap(),
        "same session waits for uncertain prior Run"
    );
    let state = f.store.snapshot().unwrap();
    assert_eq!(
        state.work.keys().cloned().collect::<BTreeSet<_>>(),
        original_ids
    );
    assert_eq!(
        state
            .work
            .values()
            .filter(|w| w.status == WorkStatus::Pending)
            .count(),
        7
    );
    assert_eq!(
        state
            .work
            .values()
            .filter(|w| w.status == WorkStatus::NeedsReview)
            .count(),
        1
    );
    let mut other = event();
    other.event_id = "other-chat-after-stop".into();
    other.text = "independent conversation".into();
    other.binding.target.conversation_id = "other-chat".into();
    resumed.inbound("bot-A").unwrap().accept(other).unwrap();
    assert!(resumed.run_one().await.unwrap());
    assert_eq!(requests.lock().unwrap().len(), 1);
    let state = f.store.snapshot().unwrap();
    assert_eq!(
        state
            .work
            .values()
            .filter(|w| w.status == WorkStatus::Completed)
            .count(),
        1
    );
    assert_eq!(
        state
            .work
            .values()
            .filter(|w| w.status == WorkStatus::Pending)
            .count(),
        7
    );
    assert!(!resumed.run_one().await.unwrap());
}

struct SlowBusiness {
    entered: Arc<AtomicUsize>,
    active: Arc<AtomicUsize>,
    release: Arc<tokio::sync::Notify>,
}
#[async_trait]
impl ContextualTool for SlowBusiness {
    fn name(&self) -> &str {
        "daily_task"
    }
    async fn invoke(&self, _: &ToolExecutionContext, _: Value) -> runtime::Result<Value> {
        self.entered.fetch_add(1, Ordering::SeqCst);
        let _guard = ActiveGuard::new(self.active.clone());
        self.release.notified().await;
        Ok(json!({"daily":"slow completed"}))
    }
}

async fn slow_business_case(abort: bool) {
    let f = Fixture::new();
    let entered = Arc::new(AtomicUsize::new(0));
    let active = Arc::new(AtomicUsize::new(0));
    let release = Arc::new(tokio::sync::Notify::new());
    let mut core = f.core.clone();
    core.tools[0].tool = Arc::new(SlowBusiness {
        entered: entered.clone(),
        active: active.clone(),
        release: release.clone(),
    });
    f.jobs
        .create(spec(), binding(), "slow-business".into())
        .unwrap();
    f.clock.0.store(FIRE, Ordering::SeqCst);
    let cron = CronService::new(
        f.store.clone(),
        core.clone(),
        f.channel.outbox(),
        f.clock.clone(),
        CronConfig::default(),
    )
    .unwrap();
    let mut handle = cron.start().await.unwrap();
    eventually(|| active.load(Ordering::SeqCst) == 1).await;
    assert_eq!(entered.load(Ordering::SeqCst), 1);
    // Move the real scheduler's injected clock while the tool future is active.
    f.clock.0.store(FIRE + 86400, Ordering::SeqCst);
    eventually(|| {
        f.store
            .snapshot()
            .unwrap()
            .work
            .values()
            .any(|w| w.status == WorkStatus::Skipped && w.error.as_deref() == Some("overlap"))
    })
    .await;
    assert_eq!(entered.load(Ordering::SeqCst), 1);
    if abort {
        assert!(handle.shutdown(Duration::from_millis(30)).await.is_err());
        assert_eq!(active.load(Ordering::SeqCst), 0);
        let recovery = CronService::new(
            f.store.clone(),
            core,
            f.channel.outbox(),
            f.clock.clone(),
            CronConfig::default(),
        )
        .unwrap();
        recovery.reconcile().unwrap();
        assert!(f
            .store
            .snapshot()
            .unwrap()
            .work
            .values()
            .any(|w| w.status == WorkStatus::NeedsReview));
        assert!(!recovery.run_one().await.unwrap());
    } else {
        handle.stop_triggers();
        release.notify_one();
        eventually(|| {
            f.store
                .snapshot()
                .unwrap()
                .work
                .values()
                .any(|w| w.status == WorkStatus::Completed)
        })
        .await;
        handle.shutdown(Duration::from_secs(2)).await.unwrap();
        assert_eq!(active.load(Ordering::SeqCst), 0);
        assert_eq!(f.store.snapshot().unwrap().deliveries.len(), 1);
    }
    assert_eq!(entered.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn running_slow_tool_skips_overlapping_occurrence_and_completes_once() {
    slow_business_case(false).await;
}

#[tokio::test]
async fn shutdown_drops_slow_tool_and_recovery_requires_review_without_reexecution() {
    slow_business_case(true).await;
}

#[cfg(all(feature = "openai", feature = "feishu"))]
#[tokio::test]
async fn actual_model_http_timeout_is_terminal_and_does_not_run_business() {
    let f = Fixture::new();
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    let app = axum::Router::new().fallback(axum::routing::post(move || {
        let hits = h.clone();
        async move {
            hits.fetch_add(1, Ordering::SeqCst);
            std::future::pending::<String>().await
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut core = f.core.clone();
    core.config.max_model_retries = 0;
    core.factory = Arc::new(move |ctx: &ToolExecutionContext| {
        let mut cfg = ModelClientConfig::new("OpenAI", "local-test-key", &endpoint);
        cfg.timeout = 1.0;
        cfg.max_retries = 0;
        let mut a = ReActAgent::new(AgentCard::new(&ctx.identity.agent_id, "http-timeout", ""));
        a.set_llm(Some(
            Model::new(
                cfg,
                Some(openjiuwen_core::models::ModelRequestConfig::new(
                    "local-test",
                )),
            )
            .map_err(|e| runtime::RuntimeError::new(runtime::ErrorKind::Provider, e.to_string()))?,
        ));
        Ok(a)
    });
    let mut channel = ChannelService::new(f.store.clone(), core, f.clock.clone());
    channel.register("bot-A", f.adapter.clone()).unwrap();
    channel
        .register_run_tool(ScheduleCreateTool::registered(f.jobs.clone()))
        .unwrap();
    channel.inbound("bot-A").unwrap().accept(event()).unwrap();
    tokio::time::timeout(Duration::from_secs(8), channel.run_one())
        .await
        .unwrap()
        .unwrap();
    server.abort();
    let _ = server.await;
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    let state = f.store.snapshot().unwrap();
    let work = state.work.values().next().unwrap();
    assert_eq!(work.status, WorkStatus::Failed);
    assert!(work.error.is_some());
    assert!(state.jobs.is_empty());
    assert!(state.deliveries.is_empty());
    assert_eq!(f.business.load(Ordering::SeqCst), 0);
    assert!(!channel.run_one().await.unwrap());
}
