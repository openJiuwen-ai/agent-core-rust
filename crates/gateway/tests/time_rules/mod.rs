use super::*;

fn task(schedule: Schedule) -> JobSpec {
    JobSpec {
        schedule,
        prompt: "execute daily task".into(),
    }
}

#[test]
fn typed_rules_legacy_calendar_seconds_and_invalid_inputs() {
    let old: Schedule =
        serde_json::from_value(json!({"expression":"* * * * *","timezone":"UTC"})).unwrap();
    assert_eq!(old.next_after(120).unwrap(), 180);
    let seconds: Schedule = serde_json::from_value(
        json!({"kind":"cron","expression":"*/2 * * * * *","timezone":"UTC"}),
    )
    .unwrap();
    assert_eq!(seconds.next_after(120).unwrap(), 122);
    // Same weekday numbering with or without seconds.
    let mut six = spec().schedule;
    six.expression = format!("0 {}", six.expression);
    assert_eq!(six.next_after(FIRE - 60).unwrap(), FIRE);
    for rule in [
        Schedule::at(FIRE).unwrap(),
        Schedule::every(1).unwrap(),
        Schedule::after(600).unwrap(),
        old,
    ] {
        assert_eq!(
            serde_json::from_value::<Schedule>(serde_json::to_value(&rule).unwrap()).unwrap(),
            rule
        );
    }
    for bad in [
        json!({"kind":"every","every_seconds":0}),
        json!({"kind":"every","every_seconds":1.5}),
        json!({"kind":"at","at":"2026-10-30T09:00:00"}),
        json!({"kind":"at","at":"2026-10-30T09:00:00.001Z"}),
        json!({"kind":"at","at":"2026-10-30T09:00:00Z","delay_seconds":1}),
        json!({"kind":"at"}),
        json!({"kind":"cron","expression":"@every 1","timezone":"UTC"}),
        json!({"kind":"every","every_seconds":1,"owner":"evil"}),
    ] {
        assert!(
            serde_json::from_value::<Schedule>(bad.clone()).is_err(),
            "{bad}"
        );
    }
    assert!(Schedule::every(u64::MAX).is_err());
    assert!(Schedule::every(1).unwrap().next_after(i64::MAX).is_err());
    assert!(Schedule::at(FIRE).unwrap().next_after(FIRE).is_err());
}

#[tokio::test]
async fn at_runs_real_core_tool_once_and_delivery_does_not_rearm() {
    let f = Fixture::new();
    let job = f
        .jobs
        .create(task(Schedule::after(1).unwrap()), binding(), "once".into())
        .unwrap();
    let due = FIRE - 59;
    assert_eq!(job.next_fire, due);
    assert!(matches!(
        job.spec.schedule.rule().unwrap(),
        openjiuwen_gateway::schedule::ScheduleRule::At {
            at: Some(_),
            delay_seconds: None,
            ..
        }
    ));
    let cron = f.cron();
    assert!(cron.tick(due - 1).unwrap().is_empty());
    assert_eq!(cron.tick(due).unwrap().len(), 1);
    assert!(f.jobs.get(&job.id, "owner").unwrap().finished);
    assert!(cron.tick(due + 1).unwrap().is_empty());
    f.clock.0.store(due, Ordering::SeqCst);
    assert!(cron.run_one().await.unwrap());
    assert_eq!(f.business.load(Ordering::SeqCst), 1);
    assert!(cron.tick(due + 600).unwrap().is_empty());
    assert!(!cron.run_one().await.unwrap());
    assert!(f
        .jobs
        .set_enabled(&job.id, "owner", job.revision, true)
        .is_err());
    assert!(f
        .jobs
        .update(
            &job.id,
            "owner",
            job.revision,
            task(Schedule::after(10).unwrap())
        )
        .is_err());
    // Retry after the due time returns the original job, never a new delay.
    let retried = f
        .jobs
        .create(task(Schedule::after(1).unwrap()), binding(), "once".into())
        .unwrap();
    assert_eq!(retried.id, job.id);
    assert_eq!(retried.next_fire, due);
    assert_eq!(f.store.snapshot().unwrap().work.len(), 1);
}

#[test]
fn at_restart_between_acceptance_and_execution_never_creates_second_work() {
    let f = Fixture::new();
    let job = f
        .jobs
        .create(
            task(Schedule::at(FIRE).unwrap()),
            binding(),
            "restart".into(),
        )
        .unwrap();
    f.cron().tick(FIRE).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cron_jobs.json");
    std::fs::copy(f.dir.path().join("cron_jobs.json"), &path).unwrap();
    let store = Arc::new(FileGatewayStore::open_exclusive(&path).unwrap());
    let cron = CronService::new(
        store.clone(),
        f.core.clone(),
        f.channel.outbox(),
        f.clock.clone(),
        CronConfig::default(),
    )
    .unwrap();
    assert!(cron.tick(FIRE + 60).unwrap().is_empty());
    let state = store.snapshot().unwrap();
    assert!(state.jobs[&job.id].finished);
    assert_eq!(state.work.len(), 1);
    assert_eq!(
        state.work.values().next().unwrap().status,
        WorkStatus::Pending
    );
}

#[test]
fn at_misfire_ends_with_skipped_history_and_other_jobs_continue() {
    let f = Fixture::new();
    let once = f
        .jobs
        .create(task(Schedule::at(FIRE).unwrap()), binding(), "late".into())
        .unwrap();
    let every = f
        .jobs
        .create(
            task(Schedule::every(1).unwrap()),
            binding(),
            "repeat".into(),
        )
        .unwrap();
    let cron = f.cron();
    assert_eq!(cron.tick(FIRE + 61).unwrap().len(), 2);
    let state = f.store.snapshot().unwrap();
    assert!(state.jobs[&once.id].finished);
    assert_eq!(state.jobs[&every.id].next_fire, FIRE + 62);
    assert!(state.work.values().all(|w| w.status == WorkStatus::Skipped));
    assert_eq!(cron.tick(FIRE + 62).unwrap().len(), 1);
}

#[test]
fn every_preserves_phase_skips_overlap_and_resumes_from_now() {
    let f = Fixture::new();
    let job = f
        .jobs
        .create(
            task(Schedule::every(10).unwrap()),
            binding(),
            "every".into(),
        )
        .unwrap();
    assert_eq!(job.next_fire, FIRE - 50);
    let cron = f.cron();
    assert_eq!(cron.tick(FIRE - 47).unwrap().len(), 1);
    assert_eq!(f.jobs.get(&job.id, "owner").unwrap().next_fire, FIRE - 40);
    cron.tick(FIRE - 39).unwrap();
    assert!(f
        .store
        .snapshot()
        .unwrap()
        .work
        .values()
        .any(|w| w.error.as_deref() == Some("overlap")));
    let paused = f.jobs.set_enabled(&job.id, "owner", 1, false).unwrap();
    assert!(cron.tick(FIRE).unwrap().is_empty());
    f.clock.0.store(FIRE + 1, Ordering::SeqCst);
    let resumed = f
        .jobs
        .set_enabled(&job.id, "owner", paused.revision, true)
        .unwrap();
    assert_eq!(resumed.next_fire, FIRE + 11);
    assert!(!resumed.finished);
}

#[test]
fn past_at_can_be_paused_but_not_resumed_and_legacy_jobs_default_unfinished() {
    let f = Fixture::new();
    let job = f
        .jobs
        .create(task(Schedule::at(FIRE).unwrap()), binding(), "pause".into())
        .unwrap();
    f.clock.0.store(FIRE + 10, Ordering::SeqCst);
    let paused = f.jobs.set_enabled(&job.id, "owner", 1, false).unwrap();
    assert!(!paused.finished);
    assert!(f
        .jobs
        .set_enabled(&job.id, "owner", paused.revision, true)
        .is_err());
    let mut old = serde_json::to_value(job).unwrap();
    old.as_object_mut().unwrap().remove("finished");
    old["spec"]["schedule"] = json!({"expression":"* * * * *","timezone":"UTC"});
    assert!(!serde_json::from_value::<Job>(old).unwrap().finished);
}

#[tokio::test]
async fn chat_model_native_tool_calls_create_all_three_rules() {
    for schedule in [
        Schedule::after(1).unwrap(),
        Schedule::every(1).unwrap(),
        Schedule {
            expression: "* * * * * *".into(),
            timezone: "UTC".into(),
        },
    ] {
        let once = schedule.is_once();
        let f = Fixture::with_schedule(task(schedule));
        f.channel.inbound("bot-A").unwrap().accept(event()).unwrap();
        assert!(f.channel.run_one().await.unwrap());
        let jobs = f.jobs.list("owner").unwrap();
        assert_eq!(jobs.len(), 1);
        let job = &jobs[0];
        assert_eq!(job.next_fire, FIRE - 59);
        assert_eq!(job.spec.schedule.is_once(), once);
        let cron = f.cron();
        cron.tick(job.next_fire).unwrap();
        f.clock.0.store(job.next_fire, Ordering::SeqCst);
        assert!(cron.run_one().await.unwrap());
        assert_eq!(f.business.load(Ordering::SeqCst), 1);
        assert_eq!(
            cron.tick(job.next_fire + 1).unwrap().len(),
            if once { 0 } else { 1 }
        );
        assert_eq!(f.jobs.get(&job.id, "owner").unwrap().finished, once);
    }
}
