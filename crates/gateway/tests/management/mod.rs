//! Contextual scheduling API tests against the real durable Store and JobService.
use super::*;
use openjiuwen_gateway::cron::schedule_tools;

async fn invoke(
    tools: &[RegisteredTool],
    name: &str,
    ctx: &ToolExecutionContext,
    args: Value,
) -> runtime::Result<Value> {
    tools
        .iter()
        .find(|t| t.tool.name() == name)
        .unwrap()
        .tool
        .invoke(ctx, args)
        .await
}

fn context(f: &Fixture, identity: runtime::RunIdentity) -> ToolExecutionContext {
    ToolExecutionContext {
        identity,
        workspace: f.core.workspace.clone(),
        allowed_tools: schedule_tools(f.jobs.clone())
            .iter()
            .map(|t| t.schema.name.clone())
            .collect(),
        deadline: None,
        cancel: Cancellation::default(),
        events: None,
    }
}

#[tokio::test]
async fn management_tools_enforce_revisions_binding_and_full_lifecycle() {
    let f = Fixture::new();
    let tools = schedule_tools(f.jobs.clone());
    let mut channel = ChannelService::new(f.store.clone(), f.core.clone(), f.clock.clone());
    channel.register("bot-A", f.adapter.clone()).unwrap();
    channel.inbound("bot-A").unwrap().accept(event()).unwrap();
    let permit = f
        .core
        .capacity
        .clone()
        .unwrap()
        .acquire_owned()
        .await
        .unwrap();
    let task = tokio::spawn(async move { channel.run_one().await });
    eventually(|| {
        f.store
            .snapshot()
            .unwrap()
            .work
            .values()
            .any(|w| w.status == WorkStatus::Running)
    })
    .await;
    let work = f
        .store
        .snapshot()
        .unwrap()
        .work
        .values()
        .next()
        .unwrap()
        .clone();
    let ctx = context(&f, work.identity);
    let job = invoke(
        &tools,
        "schedule_create",
        &ctx,
        serde_json::to_value(spec()).unwrap(),
    )
    .await
    .unwrap();
    let id = job["job_id"].as_str().unwrap();
    assert_eq!(job["revision"], 1);
    assert_eq!(job["enabled"], true);
    let again = invoke(
        &tools,
        "schedule_create",
        &ctx,
        serde_json::to_value(spec()).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(
        job["job_id"], again["job_id"],
        "same Run/spec must be idempotent"
    );
    let list = invoke(&tools, "schedule_list", &ctx, json!({}))
        .await
        .unwrap();
    assert_eq!(list["jobs"].as_array().unwrap().len(), 1);
    assert_eq!(
        invoke(&tools, "schedule_get", &ctx, json!({"job_id":id}))
            .await
            .unwrap()["revision"],
        1
    );
    for args in [
        json!({"owner":"other"}),
        json!({"target":binding().target}),
        json!({"anything":1}),
    ] {
        assert!(invoke(&tools, "schedule_list", &ctx, args).await.is_err());
    }
    assert!(invoke(
        &tools,
        "schedule_update",
        &ctx,
        json!({"job_id":id,"expected_revision":0,"schedule":spec().schedule,"prompt":"updated"})
    )
    .await
    .is_err());
    let updated=invoke(&tools,"schedule_update",&ctx,json!({"job_id":id,"expected_revision":1,"schedule":{"expression":"* * * * *","timezone":"Asia/Shanghai"},"prompt":"updated"})).await.unwrap();
    assert_eq!(updated["revision"], 2);
    assert_eq!(updated["prompt"], "updated");
    assert!(invoke(
        &tools,
        "schedule_set_enabled",
        &ctx,
        json!({"job_id":id,"expected_revision":1,"enabled":false})
    )
    .await
    .is_err());
    let paused = invoke(
        &tools,
        "schedule_set_enabled",
        &ctx,
        json!({"job_id":id,"expected_revision":2,"enabled":false}),
    )
    .await
    .unwrap();
    assert_eq!(paused["revision"], 3);
    assert_eq!(paused["enabled"], false);
    assert!(f.cron().tick(FIRE).unwrap().is_empty());
    f.clock.0.store(FIRE, Ordering::SeqCst);
    let resumed = invoke(
        &tools,
        "schedule_set_enabled",
        &ctx,
        json!({"job_id":id,"expected_revision":3,"enabled":true}),
    )
    .await
    .unwrap();
    assert_eq!(resumed["revision"], 4);
    assert_eq!(resumed["next_fire"], FIRE + 60);
    let cron = f.cron();
    cron.tick(FIRE + 60).unwrap();
    assert_eq!(
        f.store
            .snapshot()
            .unwrap()
            .work
            .values()
            .filter(|w| matches!(w.source, WorkSource::Cron { .. }))
            .count(),
        1
    );
    assert!(invoke(
        &tools,
        "schedule_delete",
        &ctx,
        json!({"job_id":id,"expected_revision":3})
    )
    .await
    .is_err());
    invoke(
        &tools,
        "schedule_delete",
        &ctx,
        json!({"job_id":id,"expected_revision":4}),
    )
    .await
    .unwrap();
    assert!(invoke(&tools, "schedule_get", &ctx, json!({"job_id":id}))
        .await
        .is_err());
    assert!(cron.tick(FIRE + 120).unwrap().is_empty());
    // A deleted plan does not erase an occurrence already committed for execution.
    assert_eq!(
        f.store
            .snapshot()
            .unwrap()
            .work
            .values()
            .filter(|w| matches!(w.source, WorkSource::Cron { .. }))
            .count(),
        1
    );
    task.abort();
    let _ = task.await;
    drop(permit);
    assert!(cron.run_one().await.unwrap());
    assert_eq!(f.business.load(Ordering::SeqCst), 1);
    assert!(
        f.jobs
            .create(
                spec(),
                binding(),
                serde_json::to_string(&(&ctx.identity.run_id, &spec())).unwrap()
            )
            .is_err(),
        "deleted idempotency key cannot recreate a job"
    );
}

#[tokio::test]
async fn scheduling_tools_require_an_active_chat_and_isolate_other_conversations() {
    let f = Fixture::new();
    let mut channel = ChannelService::new(f.store.clone(), f.core.clone(), f.clock.clone());
    channel.register("bot-A", f.adapter.clone()).unwrap();
    channel.inbound("bot-A").unwrap().accept(event()).unwrap();
    let work = f
        .store
        .snapshot()
        .unwrap()
        .work
        .values()
        .next()
        .unwrap()
        .clone();
    let ctx = context(&f, work.identity);
    let tools = schedule_tools(f.jobs.clone());
    assert!(
        invoke(&tools, "schedule_list", &ctx, json!({}))
            .await
            .is_err(),
        "Pending is not an active tool caller"
    );
    let permit = f
        .core
        .capacity
        .clone()
        .unwrap()
        .acquire_owned()
        .await
        .unwrap();
    let task = tokio::spawn(async move { channel.run_one().await });
    eventually(|| {
        f.store
            .snapshot()
            .unwrap()
            .work
            .values()
            .any(|w| w.status == WorkStatus::Running)
    })
    .await;
    let mut other = binding();
    other.target.conversation_id = "another-chat".into();
    let job = f
        .jobs
        .create(spec(), other, "other-chat-key".into())
        .unwrap();
    let list = invoke(&tools, "schedule_list", &ctx, json!({}))
        .await
        .unwrap();
    assert!(list["jobs"].as_array().unwrap().is_empty());
    for (name, args) in [
        ("schedule_get", json!({"job_id":job.id})),
        (
            "schedule_update",
            json!({"job_id":job.id,"expected_revision":1,"schedule":spec().schedule,"prompt":"attack"}),
        ),
        (
            "schedule_set_enabled",
            json!({"job_id":job.id,"expected_revision":1,"enabled":false}),
        ),
        (
            "schedule_delete",
            json!({"job_id":job.id,"expected_revision":1}),
        ),
    ] {
        assert!(
            invoke(&tools, name, &ctx, args).await.is_err(),
            "{name} cannot reach another chat"
        );
    }
    let mut wrong = ctx.clone();
    wrong.identity.agent_id = "cron".into();
    assert!(invoke(&tools, "schedule_list", &wrong, json!({}))
        .await
        .is_err());
    task.abort();
    let _ = task.await;
    drop(permit);
}

struct SchedulingCronPolicy;
impl GatewayPolicy for SchedulingCronPolicy {
    fn check_binding(&self, _: &Binding) -> Result<()> {
        Ok(())
    }
    fn allowed_tools(&self, _: &Binding, _: RunKind) -> Result<BTreeSet<String>> {
        Ok(["schedule_delete".to_owned()].into())
    }
}
#[test]
fn cron_cannot_gain_scheduling_management_tools() {
    let f = Fixture::new();
    let mut core = f.core.clone();
    core.policy = Arc::new(SchedulingCronPolicy);
    assert!(core.validate_scheduled_policy(&binding()).is_err());
    let work = WorkItem {
        sequence: 1,
        id: "cron-run".into(),
        identity: runtime::RunIdentity {
            session_id: "cron-session".into(),
            run_id: "cron-run".into(),
            agent_id: "cron".into(),
            parent_run_id: None,
        },
        binding: binding(),
        source: WorkSource::Cron {
            job_id: "job".into(),
            revision: 1,
            planned_at: FIRE,
        },
        prompt: "attempt management".into(),
        created_at: FIRE,
        status: WorkStatus::Pending,
        result: None,
        error: None,
    };
    assert!(core
        .build_runtime(&work, &schedule_tools(f.jobs.clone()))
        .is_err());
}

#[test]
fn job_revision_exhaustion_and_invalid_updates_preserve_disk_state() {
    let f = Fixture::new();
    let job = f
        .jobs
        .create(spec(), binding(), "revision-check".into())
        .unwrap();
    let before = std::fs::read(f.store.path()).unwrap();
    let mut invalid = spec();
    invalid.schedule.expression = "* * * * * * * *".into();
    assert!(f.jobs.update(&job.id, "owner", 1, invalid).is_err());
    assert_eq!(before, std::fs::read(f.store.path()).unwrap());
    assert!(f.jobs.remove(&job.id, "other-owner", 1).is_err());
    assert!(f.jobs.remove(&job.id, "owner", 2).is_err());
    let mut state = f.store.snapshot().unwrap();
    state.jobs.get_mut(&job.id).unwrap().revision = u64::MAX;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cron_jobs.json");
    std::fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let store = Arc::new(FileGatewayStore::open_exclusive(path).unwrap());
    let jobs = JobService::new(
        store.clone(),
        f.channel.capabilities(),
        f.core.clone(),
        f.clock.clone(),
    );
    let before = std::fs::read(store.path()).unwrap();
    assert!(jobs.update(&job.id, "owner", u64::MAX, spec()).is_err());
    assert!(jobs.set_enabled(&job.id, "owner", u64::MAX, false).is_err());
    assert_eq!(before, std::fs::read(store.path()).unwrap());
}
