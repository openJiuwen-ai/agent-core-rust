//! Explicit opt-in real provider acceptance, with isolated state and no Feishu sends.
use super::*;

struct LivePolicy;
impl GatewayPolicy for LivePolicy {
    fn check_binding(&self, b: &Binding) -> Result<()> {
        Policy.check_binding(b)
    }
    fn allowed_tools(&self, b: &Binding, kind: RunKind) -> Result<BTreeSet<String>> {
        self.check_binding(b)?;
        Ok(if kind == RunKind::Cron {
            ["daily_task".into()].into()
        } else {
            [
                "schedule_create",
                "schedule_list",
                "schedule_get",
                "schedule_update",
                "schedule_set_enabled",
                "schedule_delete",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect()
        })
    }
}
struct AuditTool {
    inner: Arc<dyn ContextualTool>,
    calls: Arc<Mutex<Vec<String>>>,
}
#[async_trait]
impl ContextualTool for AuditTool {
    fn name(&self) -> &str {
        self.inner.name()
    }
    async fn invoke(&self, ctx: &ToolExecutionContext, args: Value) -> runtime::Result<Value> {
        let result = self.inner.invoke(ctx, args).await;
        if result.is_ok() {
            self.calls.lock().unwrap().push(self.name().into());
        }
        result
    }
}

#[tokio::test]
#[ignore = "Requires explicitly supplied real model credentials; incurs provider usage"]
async fn real_provider_manages_schedules_and_cron_executes_in_isolated_state() {
    let f = Fixture::new();
    let _evidence = AttemptEvidence(f.store.clone(), f.business.clone());
    let core = real_core(&f);
    management_case(&f, core).await;
}

fn real_core(f: &Fixture) -> CoreDeps {
    let mut config = ModelClientConfig::new(
        "OpenAI",
        &std::env::var("MODEL_API_KEY").unwrap(),
        &std::env::var("MODEL_API_BASE").unwrap(),
    )
    .with_verify_ssl(true);
    config.timeout = 45.0;
    config.max_retries = 0;
    let mut request =
        openjiuwen_core::models::ModelRequestConfig::new(&std::env::var("MODEL_NAME").unwrap());
    request.max_tokens = Some(2048);
    request.temperature = 0.0;
    let mut core = f.core.clone();
    core.policy = Arc::new(LivePolicy);
    core.config.max_iterations = 10;
    core.config.max_model_retries = 0;
    core.factory = Arc::new(move |ctx: &ToolExecutionContext| {
        let mut a = ReActAgent::new(AgentCard::new(
            &ctx.identity.agent_id,
            "real-model-validation",
            "",
        ));
        a.configure(openjiuwen_core::agents::ReActAgentConfig {
            model_name: request.model_name.clone(),
            prompt_template: vec![json!({"role":"system","content": if ctx.identity.agent_id == "cron" {
                "你正在执行已获授权的定时任务。只执行本次任务，业务示例工具为 daily_task，不修改或创建其他计划。请实际调用工具，根据工具结果简洁回复。"
            } else {
                "You are validating scheduling tools. Execute the requested tool operation, do not merely describe it. Read current revision before mutations. Do not create extra jobs. Chat creates plans only; a separate cron agent has daily_task. Reply concisely only after actual tool success."
            }})],
            ..Default::default()
        });
        a.set_llm(Some(
            Model::new(config.clone(), Some(request.clone())).map_err(|e| {
                runtime::RuntimeError::new(runtime::ErrorKind::Provider, e.to_string())
            })?,
        ));
        Ok(a)
    });
    core
}

// Persist every opt-in management attempt, including provider/model failures.
// Only synthetic probe prompts/results are included; never credentials or bindings.
struct AttemptEvidence(Arc<FileGatewayStore>, Arc<AtomicUsize>);
impl Drop for AttemptEvidence {
    fn drop(&mut self) {
        if let (Some(root), Ok(state)) = (
            std::env::var_os("JIUWEN_VALIDATION_EVIDENCE_DIR"),
            self.0.snapshot(),
        ) {
            let result = json!({"test_panicked":std::thread::panicking(),"business_calls":self.1.load(Ordering::SeqCst),
                "jobs_remaining":state.jobs.len(),"work":state.work.values().map(|w|json!({"agent":w.identity.agent_id,"status":w.status,"prompt":w.prompt,"result":w.result,"error":w.error})).collect::<Vec<_>>()});
            if let Ok(bytes) = serde_json::to_vec_pretty(&result) {
                let _ = std::fs::write(
                    std::path::PathBuf::from(root)
                        .join(format!("real-model-attempt-{}.json", new_id())),
                    bytes,
                );
            }
        }
    }
}

async fn management_case(f: &Fixture, core: CoreDeps) {
    let adapter = Arc::new(FakeAdapter::new(0));
    let mut channel = ChannelService::new(f.store.clone(), core.clone(), f.clock.clone());
    channel.register("bot-A", adapter).unwrap();
    let calls = Arc::new(Mutex::new(Vec::<String>::new()));
    for mut tool in schedule_tools(f.jobs.clone()) {
        tool.tool = Arc::new(AuditTool {
            inner: tool.tool,
            calls: calls.clone(),
        });
        channel.register_run_tool(tool).unwrap();
    }
    let sink = channel.inbound("bot-A").unwrap();
    let started = std::time::Instant::now();
    for (index, prompt) in [
        "调用 schedule_create：schedule.expression 为 0 10 * * 1-5，schedule.timezone 为 Asia/Shanghai，prompt 为调用 daily_task 一次并输出结果。只创建一个任务。",
        "调用 schedule_list 列出当前聊天任务，再调用 schedule_get 读取刚才创建的任务。",
        "读取任务当前 revision，调用 schedule_update 保持原时间规则，把 prompt 修改为：调用 daily_task 一次并输出示例日报，不做其他操作。",
        "读取当前 revision，调用 schedule_set_enabled 把刚才的任务暂停，enabled=false。",
        "读取当前 revision，调用 schedule_set_enabled 恢复刚才的任务，enabled=true。",
    ].iter().enumerate() {
        let mut msg = event(); msg.event_id = format!("real-model-{index}"); msg.text = (*prompt).into();
        sink.accept(msg).unwrap();
        tokio::time::timeout(Duration::from_secs(180), channel.run_one()).await.unwrap().unwrap();
        let state = f.store.snapshot().unwrap();
        assert!(state.work.values().all(|w| w.status == WorkStatus::Completed), "real model Run did not complete at step {index}");
        assert_eq!(state.jobs.len(), 1, "exactly one isolated job required at step {index}");
        let job = state.jobs.values().next().unwrap();
        assert_eq!(job.enabled, index != 3);
        assert_eq!(f.business.load(Ordering::SeqCst), 0, "creation/management must not execute business");
    }
    let job = f
        .store
        .snapshot()
        .unwrap()
        .jobs
        .into_values()
        .next()
        .unwrap();
    assert_eq!(job.revision, 4);
    assert!(job.spec.prompt.contains("示例日报"));
    f.clock.0.store(FIRE, Ordering::SeqCst);
    let cron = CronService::new(
        f.store.clone(),
        core,
        channel.outbox(),
        f.clock.clone(),
        CronConfig::default(),
    )
    .unwrap();
    assert_eq!(cron.tick(FIRE).unwrap().len(), 1);
    tokio::time::timeout(Duration::from_secs(180), cron.run_one())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(f.business.load(Ordering::SeqCst), 1);
    let mut msg = event();
    msg.event_id = "real-model-delete".into();
    msg.text = "读取任务当前 revision，调用 schedule_delete 删除刚才创建的任务。".into();
    sink.accept(msg).unwrap();
    tokio::time::timeout(Duration::from_secs(180), channel.run_one())
        .await
        .unwrap()
        .unwrap();
    let state = f.store.snapshot().unwrap();
    assert!(state.jobs.is_empty());
    assert!(state
        .work
        .values()
        .all(|w| w.status == WorkStatus::Completed));
    let used = calls.lock().unwrap().clone();
    for name in [
        "schedule_create",
        "schedule_list",
        "schedule_get",
        "schedule_update",
        "schedule_set_enabled",
        "schedule_delete",
    ] {
        assert!(
            used.iter().any(|s| s == name),
            "real model did not successfully invoke {name}"
        );
    }
    let evidence = json!({"layer":"real model + Host-injected verified inputs + local outbound adapter", "feishu_inbound":false,"feishu_send":false,"management_calls":used,"completed_runs":state.work.len(),"business_calls":1,"jobs_remaining":0,"elapsed_ms":started.elapsed().as_millis(),"cron_clock":"injected"});
    if let Some(path) = std::env::var_os("JIUWEN_VALIDATION_EVIDENCE_DIR") {
        std::fs::write(
            std::path::PathBuf::from(path).join("real-model-management.json"),
            serde_json::to_vec_pretty(&evidence).unwrap(),
        )
        .unwrap();
    }
    println!("{evidence}");
}

#[cfg(feature = "feishu")]
#[path = "../../examples/support/feishu.rs"]
mod feishu_support;

#[cfg(feature = "feishu")]
struct ExactPolicy(Binding);
#[cfg(feature = "feishu")]
impl GatewayPolicy for ExactPolicy {
    fn check_binding(&self, b: &Binding) -> Result<()> {
        if b == &self.0 {
            Ok(())
        } else {
            Err(Error::Denied("outside live probe binding".into()))
        }
    }
    fn allowed_tools(&self, b: &Binding, _: RunKind) -> Result<BTreeSet<String>> {
        self.check_binding(b)?;
        Ok(["daily_task".into()].into())
    }
}

/// No inbound listener. Host-created plan, real clock/model/Feishu outbound only.
#[cfg(feature = "feishu")]
#[tokio::test]
#[ignore = "Sends one real scheduled Feishu message; requires explicit opt-in and paired credentials"]
async fn real_clock_persisted_cron_delivers_once_and_skips_late_slot() {
    assert_eq!(
        std::env::var("JIUWEN_ALLOW_FEISHU_SEND").as_deref(),
        Ok("1")
    );
    let f = Fixture::new();
    let cfg = feishu_support::config(true).unwrap();
    let binding = Binding {
        owner: feishu_support::owner(),
        target: Target {
            instance_id: cfg.instance_id.clone(),
            tenant_id: cfg.tenant_id.clone(),
            conversation_id: feishu_support::test_chat_id(&cfg.app_id).unwrap(),
            thread_id: None,
        },
    };
    let mut core = real_core(&f);
    core.policy = Arc::new(ExactPolicy(binding.clone()));
    let clock = Arc::new(SystemClock);
    let adapter =
        Arc::new(openjiuwen_gateway::feishu::FeishuAdapter::new(cfg, clock.clone()).unwrap());
    let path = f.dir.path().join("live-cron.json");
    let assemble = || {
        let store = Arc::new(FileGatewayStore::open_exclusive(&path).unwrap());
        let mut ch = ChannelService::new(store.clone(), core.clone(), clock.clone());
        ch.register(&binding.target.instance_id, adapter.clone())
            .unwrap();
        let jobs = JobService::new(
            store.clone(),
            ch.capabilities(),
            core.clone(),
            clock.clone(),
        );
        let cron = CronService::new(
            store.clone(),
            core.clone(),
            ch.outbox(),
            clock.clone(),
            CronConfig::default(),
        )
        .unwrap();
        (store, ch, jobs, cron)
    };
    let started = clock.now();
    let (store, ch, jobs, cron) = assemble();
    let job = jobs.create(JobSpec { schedule:Schedule {expression:"* * * * *".into(),timezone:"Asia/Shanghai".into()},
        prompt:"调用 daily_task 恰好一次。根据实际工具结果用中文简要回复，开头写【Cron联网验证】。这是隔离测试的示例结果，不是真实业务日报。".into()}, binding.clone(), "real-clock-first".into()).unwrap();
    assert!(store.snapshot().unwrap().work.is_empty());
    drop((cron, jobs, ch, store));
    // All gateway services and the exclusive JSON owner are recreated from disk.
    let (store, ch, jobs, cron) = assemble();
    let restored = jobs.get(&job.id, &binding.owner).unwrap();
    assert_eq!(
        serde_json::to_value(&restored).unwrap(),
        serde_json::to_value(&job).unwrap()
    );
    let wait = (job.next_fire - clock.now()).max(0) as u64;
    tokio::time::sleep(Duration::from_secs(wait)).await;
    assert_eq!(cron.tick(clock.now()).unwrap().len(), 1);
    // Stop future triggers before model/network work, even if the provider fails.
    let paused = jobs
        .set_enabled(&job.id, &binding.owner, job.revision, false)
        .unwrap();
    tokio::time::timeout(Duration::from_secs(150), cron.run_one())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(f.business.load(Ordering::SeqCst), 1);
    assert!(ch.outbox().send_one(clock.now()).await.unwrap());
    let snapshot = store.snapshot().unwrap();
    assert_eq!(snapshot.deliveries.len(), 1);
    let delivery = snapshot.deliveries.values().next().unwrap();
    assert_eq!(delivery.status, DeliveryStatus::Delivered);
    assert!(delivery.receipt.as_deref().is_some_and(|s| !s.is_empty()));
    jobs.remove(&job.id, &binding.owner, paused.revision)
        .unwrap();
    // A separate plan misses an actual minute boundary by more than the grace.
    let late = jobs
        .create(
            JobSpec {
                schedule: Schedule {
                    expression: "* * * * *".into(),
                    timezone: "Asia/Shanghai".into(),
                },
                prompt: "must skip after downtime".into(),
            },
            binding.clone(),
            "real-clock-misfire".into(),
        )
        .unwrap();
    drop((cron, jobs, ch, store));
    let wait = (late.next_fire + 62 - clock.now()).max(0) as u64;
    tokio::time::sleep(Duration::from_secs(wait)).await;
    let (store, ch, jobs, cron) = assemble();
    assert_eq!(cron.tick(clock.now()).unwrap().len(), 1);
    assert!(!cron.run_one().await.unwrap());
    assert_eq!(f.business.load(Ordering::SeqCst), 1);
    assert!(!ch.outbox().send_one(clock.now()).await.unwrap());
    let state = store.snapshot().unwrap();
    assert!(state
        .work
        .values()
        .any(|w| w.status == WorkStatus::Skipped && w.error.as_deref() == Some("misfire")));
    let current = jobs.get(&late.id, &binding.owner).unwrap();
    jobs.remove(&late.id, &binding.owner, current.revision)
        .unwrap();
    assert!(store.snapshot().unwrap().jobs.is_empty());
    let evidence = json!({"layer":"Host-created plan + real wall clock + real model + real Feishu outbound", "feishu_inbound":false,
        "services_recreated_from_json":true,"separate_os_process":false,"scheduled_slot":job.next_fire,"started_at":started,"finished_at":clock.now(),
        "completed_runs":state.work.values().filter(|w|w.status==WorkStatus::Completed).count(),"misfire_skipped":1,"business_calls":1,"feishu_delivered":1,"receipt_present":true,"jobs_remaining":0});
    if let Some(path) = std::env::var_os("JIUWEN_VALIDATION_EVIDENCE_DIR") {
        std::fs::write(
            std::path::PathBuf::from(path).join("real-clock-feishu-cron.json"),
            serde_json::to_vec_pretty(&evidence).unwrap(),
        )
        .unwrap();
    }
    println!("{evidence}");
}
