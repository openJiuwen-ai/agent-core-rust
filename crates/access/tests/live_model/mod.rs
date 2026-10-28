//! Explicit opt-in real provider acceptance, with isolated state and no Feishu sends.
use super::*;

struct LivePolicy;
impl AccessPolicy for LivePolicy {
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
            prompt_template: vec![json!({"role":"system","content":"You are validating scheduling tools. Execute the requested tool operation, do not merely describe it. Read current revision before mutations. Do not create extra jobs. Chat creates plans only; a separate cron agent has daily_task. Reply concisely only after actual tool success."})],
            ..Default::default()
        });
        a.set_llm(Some(
            Model::new(config.clone(), Some(request.clone())).map_err(|e| {
                runtime::RuntimeError::new(runtime::ErrorKind::Provider, e.to_string())
            })?,
        ));
        Ok(a)
    });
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
