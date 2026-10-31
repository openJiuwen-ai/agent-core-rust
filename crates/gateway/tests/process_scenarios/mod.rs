//! Real subprocess termination at durable boundaries (not edited-state fixtures).
use super::*;
use openjiuwen_core::agents::runtime::{
    lease::WorkerLease, store::SessionStore, store_sqlite::SqliteSessionStore, ExecutionSnapshot,
};
use std::{
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

fn append(path: &Path, line: &str) {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    writeln!(file, "{line}").unwrap();
    file.sync_all().unwrap();
}
fn killpoint(root: &Path, stage: &str) {
    if std::env::var("JIUWEN_PROCESS_STAGE").ok().as_deref() == Some(stage) {
        std::fs::write(root.join("ready"), stage).unwrap();
        loop {
            std::thread::park_timeout(Duration::from_secs(1));
        }
    }
}
struct BusinessJournal(PathBuf);
#[async_trait]
impl ContextualTool for BusinessJournal {
    fn name(&self) -> &str {
        "daily_task"
    }
    async fn invoke(&self, _: &ToolExecutionContext, _: Value) -> runtime::Result<Value> {
        append(&self.0.join("business.journal"), "business-side-effect");
        killpoint(&self.0, "tool-effect");
        Ok(json!({"daily":"done"}))
    }
}
struct DeliveryJournal(PathBuf);
#[async_trait]
impl ChannelAdapter for DeliveryJournal {
    fn capabilities(&self) -> ChannelCapabilities {
        ChannelCapabilities {
            proactive_text: true,
            idempotent_send: false,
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
    async fn send(&self, _: &Delivery) -> std::result::Result<String, SendFailure> {
        append(&self.0.join("send.journal"), "platform-side-effect");
        killpoint(&self.0, "send-effect");
        Ok("journal-receipt".into())
    }
}
struct CommitBoundary {
    inner: SqliteSessionStore,
    root: PathBuf,
}
impl SessionStore for CommitBoundary {
    fn load(&self, s: &str) -> runtime::Result<Option<ExecutionSnapshot>> {
        self.inner.load(s)
    }
    fn load_run(&self, id: &runtime::RunIdentity) -> runtime::Result<Option<ExecutionSnapshot>> {
        self.inner.load_run(id)
    }
    fn commit(&self, s: &ExecutionSnapshot, expected: u64) -> runtime::Result<()> {
        self.inner.commit(s, expected)
    }
    fn acquire_lease(&self, s: &str, w: &str, now: u64, ttl: u64) -> runtime::Result<WorkerLease> {
        self.inner.acquire_lease(s, w, now, ttl)
    }
    fn renew_lease(&self, t: &WorkerLease, now: u64, ttl: u64) -> runtime::Result<WorkerLease> {
        self.inner.renew_lease(t, now, ttl)
    }
    fn release_lease(&self, t: &WorkerLease) -> runtime::Result<()> {
        self.inner.release_lease(t)
    }
    fn commit_with_lease(
        &self,
        s: &ExecutionSnapshot,
        expected: u64,
        t: &WorkerLease,
        now: u64,
    ) -> runtime::Result<()> {
        self.inner.commit_with_lease(s, expected, t, now)?;
        if s.state == runtime::RunState::Completed {
            killpoint(&self.root, "core-completed");
        }
        Ok(())
    }
}

// Executed only by the parent tests in a separate OS process, with a unique directory.
#[test]
fn process_child() {
    let Some(root) = std::env::var_os("JIUWEN_PROCESS_ROOT").map(PathBuf::from) else {
        return;
    };
    tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap().block_on(async {
        let f=Fixture::new();
        let store=Arc::new(FileGatewayStore::open_exclusive(root.join("cron_jobs.json")).unwrap());
        let mut core=f.core.clone();
        core.workspace.root=root.clone();core.workspace.cwd=root.clone();core.workspace.data_dir=root.clone();core.workspace.temp_dir=root.clone();
        core.store=Arc::new(CommitBoundary{inner:SqliteSessionStore::open(root.join("core.db")).unwrap(),root:root.clone()});
        core.tools[0].tool=Arc::new(BusinessJournal(root.clone()));
        let mut channel=ChannelService::new(store.clone(),core.clone(),f.clock.clone());
        channel.register("bot-A",Arc::new(DeliveryJournal(root.clone()))).unwrap();
        let jobs=JobService::new(store.clone(),channel.capabilities(),core.clone(),f.clock.clone());
        let cron=CronService::new(store.clone(),core,channel.outbox(),f.clock.clone(),CronConfig::default()).unwrap();
        channel.reconcile().unwrap();cron.reconcile().unwrap();
        if store.snapshot().unwrap().jobs.is_empty() {
            jobs.create(spec(),binding(),"process-plan".into()).unwrap();
        }
        killpoint(&root,"planned");
        cron.tick(FIRE).unwrap();
        killpoint(&root,"pending");
        while cron.run_one().await.unwrap() {}
        while channel.outbox().send_one(FIRE+3600).await.unwrap() {}
        let state=store.snapshot().unwrap();
        let report=json!({"jobs":state.jobs.len(),"work":state.work.values().map(|w|format!("{:?}",w.status)).collect::<Vec<_>>(),
            "deliveries":state.deliveries.values().map(|d|format!("{:?}",d.status)).collect::<Vec<_>>(),
            "business_effects":lines(&root.join("business.journal")),"send_effects":lines(&root.join("send.journal"))});
        std::fs::write(root.join("report.json"),serde_json::to_vec_pretty(&report).unwrap()).unwrap();
    });
}
fn lines(path: &Path) -> usize {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .count()
}
fn spawn(root: &Path, stage: Option<&str>) -> Child {
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args(["--exact", "process_scenarios::process_child", "--nocapture"])
        .env("JIUWEN_PROCESS_ROOT", root)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(stage) = stage {
        cmd.env("JIUWEN_PROCESS_STAGE", stage);
    } else {
        cmd.env_remove("JIUWEN_PROCESS_STAGE");
    }
    cmd.spawn().unwrap()
}
fn wait_ready(child: &mut Child, root: &Path) {
    let start = std::time::Instant::now();
    while !root.join("ready").exists() {
        assert!(
            child.try_wait().unwrap().is_none(),
            "child exited before kill point"
        );
        if start.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            panic!("child never reached kill point");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
fn recover(root: &Path) -> Value {
    let mut child = spawn(root, None);
    let start = std::time::Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "recovery child failed");
            break;
        }
        if start.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            panic!("recovery child stuck");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    serde_json::from_slice(&std::fs::read(root.join("report.json")).unwrap()).unwrap()
}
fn crash_recover(stage: &str) -> (tempfile::TempDir, Value) {
    let dir = tempfile::tempdir().unwrap();
    let mut child = spawn(dir.path(), Some(stage));
    wait_ready(&mut child, dir.path());
    child.kill().unwrap();
    let exit = child.wait().unwrap();
    let report = recover(dir.path());
    if let Some(path) = std::env::var_os("JIUWEN_VALIDATION_EVIDENCE_DIR") {
        let path = PathBuf::from(path);
        std::fs::create_dir_all(&path).unwrap();
        let evidence = json!({"stage":stage,"actual_subprocess_terminated":true,
            "abnormal_exit":!exit.success(),"recovered":report});
        std::fs::write(
            path.join(format!("process-{stage}.json")),
            serde_json::to_vec_pretty(&evidence).unwrap(),
        )
        .unwrap();
    }
    (dir, report)
}
#[test]
fn process_restart_preserves_plan_and_pending_occurrence_without_duplicates() {
    for stage in ["planned", "pending"] {
        let (dir, report) = crash_recover(stage);
        assert_eq!(report["jobs"], 1);
        assert_eq!(report["work"], json!(["Completed"]));
        assert_eq!(report["business_effects"], 1);
        assert_eq!(report["send_effects"], 1);
        let again = recover(dir.path());
        assert_eq!(again, report, "second restart must not rerun or resend");
    }
}
#[test]
fn process_crash_after_core_commit_repairs_result_without_reexecuting_tool() {
    let (dir, report) = crash_recover("core-completed");
    assert_eq!(report["work"], json!(["Completed"]));
    assert_eq!(report["deliveries"], json!(["Delivered"]));
    assert_eq!(report["business_effects"], 1);
    assert_eq!(report["send_effects"], 1);
    assert_eq!(recover(dir.path()), report);
}
#[test]
fn process_crash_after_tool_effect_requires_review_without_reexecution() {
    let (dir, report) = crash_recover("tool-effect");
    assert_eq!(report["work"], json!(["NeedsReview"]));
    assert_eq!(report["deliveries"], json!([]));
    assert_eq!(report["business_effects"], 1);
    assert_eq!(report["send_effects"], 0);
    assert_eq!(recover(dir.path()), report);
}
#[test]
fn process_crash_after_send_effect_requires_receipt_review_without_resending() {
    let (dir, report) = crash_recover("send-effect");
    assert_eq!(report["work"], json!(["Completed"]));
    assert_eq!(report["deliveries"], json!(["NeedsReview"]));
    assert_eq!(report["business_effects"], 1);
    assert_eq!(report["send_effects"], 1);
    assert_eq!(recover(dir.path()), report);
}
