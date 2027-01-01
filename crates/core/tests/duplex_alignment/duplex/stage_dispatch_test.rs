use super::*;
use std::{
    collections::HashSet,
    sync::atomic::{AtomicUsize, Ordering},
};
use tokio::sync::Notify;

#[derive(Default)]
struct Stages {
    seen: Mutex<Vec<(&'static str, Attributes, Live)>>,
    retired: Mutex<Vec<String>>,
    revoked: Mutex<Vec<u64>>,
    confirmed: Mutex<Vec<u64>>,
    projections: Mutex<Vec<u64>>,
    completions: Mutex<Vec<Completion>>,
    hook_binds: AtomicUsize,
    tool_binds: AtomicUsize,
    hold: Option<Notify>,
    fail: bool,
}
impl Stages {
    fn visit<P>(&self, name: &'static str, ctx: HookContext<P>) -> P {
        assert_eq!(ctx.scope, scope());
        assert_eq!(ctx.generation, 1);
        self.seen
            .lock()
            .unwrap()
            .push((name, ctx.metadata, ctx.live));
        ctx.payload
    }
    fn names(&self) -> Vec<&'static str> {
        self.seen.lock().unwrap().iter().map(|v| v.0).collect()
    }
}
struct Provider {
    core: Arc<RecordingPorts>,
    stages: Arc<Stages>,
    key: &'static str,
}

#[async_trait]
impl Hooks for Provider {
    fn stage_hooks(&self) -> Option<Arc<dyn StageHooks>> {
        self.stages.hook_binds.fetch_add(1, Ordering::SeqCst);
        Some(self.stages.clone())
    }
    fn metadata_keys(&self) -> HashSet<String> {
        HashSet::from([self.key.into()])
    }
    async fn before_round(&self, view: View, _: Duration, _: Live) -> PortResult<View> {
        self.core.invocations.lock().unwrap().push("legacy".into());
        Ok(view)
    }
}
#[async_trait]
impl Tools for Provider {
    fn stage_tools(&self) -> Option<Arc<dyn StageTools>> {
        self.stages.tool_binds.fetch_add(1, Ordering::SeqCst);
        Some(self.stages.clone())
    }
    async fn refresh(&self, t: &str, s: &str) -> PortResult<HashMap<String, Policy>> {
        self.core.refresh(t, s).await
    }
    fn execute(&self, e: Execution, c: BoundCall) -> Handle {
        self.core.execute(e, c)
    }
}
#[async_trait]
impl StageHooks for Stages {
    async fn before_invoke(&self, ctx: HookContext<Input>) -> PortResult<Input> {
        let mut i = self.visit("begin", ctx);
        i.attributes
            .insert("rail.request.updated".into(), "true".into());
        Ok(i)
    }
    async fn after_invoke(&self, ctx: HookContext<InvokeEnd>) {
        self.visit("end", ctx);
    }
    async fn before_round(&self, ctx: HookContext<RoundStart>) -> PortResult<View> {
        let p = self.visit("prepare", ctx);
        assert!(!p.budget.is_zero());
        if self.fail {
            return Err(PortError::Failure {
                reason: "no legacy retry".into(),
                retryable: true,
            });
        }
        Ok(p.view)
    }
    async fn before_model_call(&self, ctx: HookContext<RoundInput>) -> PortResult<RoundInput> {
        Ok(self.visit("model", ctx))
    }
    async fn after_model_call(&self, ctx: HookContext<ModelEnd>) -> PortResult<Answer> {
        Ok(self.visit("answer", ctx).answer)
    }
    async fn after_round(&self, ctx: HookContext<RoundEnd>) -> PortResult<Answer> {
        let p = self.visit("finish", ctx);
        self.completions.lock().unwrap().push(p.completion);
        Ok(p.answer)
    }
}
#[async_trait]
impl StageTools for Stages {
    async fn before_tool_call(&self, ctx: HookContext<ToolStart>) -> PortResult<PreparedCall> {
        Ok(PreparedCall::Execute(
            self.visit("tool", ctx).execution.call,
        ))
    }
    async fn after_tool_call(
        &self,
        ctx: HookContext<ToolEnd>,
    ) -> PortResult<(Report, ToolEffects)> {
        let p = self.visit("project", ctx);
        self.projections.lock().unwrap().push(p.projection_id);
        if let Some(held) = &self.hold {
            held.notified().await;
        }
        Ok((p.fact, ToolEffects::from([("one".into(), "value".into())])))
    }
    fn confirm(&self, ctx: HookContext<ToolConfirm>) -> PortResult<()> {
        assert!(ctx.live.active());
        let p = self.visit("confirm", ctx);
        assert_eq!(p.effects["one"], "value");
        self.confirmed.lock().unwrap().push(p.projection_id);
        Ok(())
    }
    fn revoke(&self, r: ToolRevocation) {
        self.revoked.lock().unwrap().push(r.projection_id);
    }
    fn release_group(&self, id: &str) {
        self.retired.lock().unwrap().push(id.into());
    }
}

async fn setup(stages: Stages) -> (Scenario, Arc<Stages>) {
    let stages = Arc::new(stages);
    let s = Scenario::custom(definition("{}"), |ports, b| {
        let p = Arc::new(Provider {
            core: ports.clone(),
            stages: stages.clone(),
            key: "business",
        });
        b.hooks = p.clone();
        b.executors.insert("local".into(), p.clone());
        b.executors.insert("alias".into(), p);
    })
    .await;
    (s, stages)
}
fn metadata() -> Attributes {
    [("rail.request.tag", "u1"), ("business", "yes")]
        .into_iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect()
}
fn tagged() -> Input {
    let mut i = input("u1");
    i.attributes = metadata();
    i.attributes.insert("sdk.secret".into(), "secret".into());
    i.attributes.insert("other".into(), "x".into());
    i
}

#[tokio::test(start_paused = true)]
async fn bind_once_and_freeze_authorized_metadata_across_following_inputs() {
    let (s, p) = setup(Stages::default()).await;
    s.session.submit(tagged());
    pump().await;
    s.finish("", vec![call("one")]).await;
    assert_eq!(
        p.names(),
        ["begin", "prepare", "model", "answer", "finish", "end", "tool"]
    );
    let mut expected = metadata();
    expected.insert("rail.request.updated".into(), "true".into());
    {
        let seen = p.seen.lock().unwrap();
        assert_eq!(seen[0].1, metadata());
        assert!(!seen[0].2.active());
        for (name, m, _) in &seen[1..] {
            assert_eq!(m, &expected, "{name}");
        }
    }
    s.user("u2").await;
    s.finish("second", vec![]).await;
    let from = p.names().len();
    s.tool(0, "done").await;
    s.tool(0, "done").await;
    s.finish("answer", vec![]).await;
    for (name, m, _) in &p.seen.lock().unwrap()[from..] {
        assert_eq!(m, &expected, "{name}");
    }
    assert_eq!(&*p.projections.lock().unwrap(), &[1]);
    assert_eq!(&*p.confirmed.lock().unwrap(), &[1]);
    assert_eq!(p.hook_binds.load(Ordering::SeqCst), 1);
    assert_eq!(p.tool_binds.load(Ordering::SeqCst), 1);
    assert!(s.invocations.lock().unwrap().is_empty());
    assert!(p.completions.lock().unwrap()[0].commit.is_empty());
}

#[tokio::test(start_paused = true)]
async fn evaluate_only_uses_model_stages_and_the_original_definition() {
    let (s, p) = setup(Stages::default()).await;
    assert_eq!(s.agent.reload_definition(definition("{}")).version, 2);
    for request in [tagged(), input("u2")] {
        let session = s.session.clone();
        let decision = tokio::spawn(async move { session.evaluate(request).await });
        pump().await;
        assert_eq!(s.last().view.definition_version, 1);
        assert!(!s.last().view.environment.contains_key("sdk.secret"));
        assert!(!s.last().view.environment.contains_key("other"));
        s.finish("yes", vec![]).await;
        assert_eq!(decision.await.unwrap().unwrap().text, "yes");
    }
    assert_eq!(p.names(), ["model", "answer", "model", "answer"]);
    let seen = p.seen.lock().unwrap();
    assert_eq!(seen[0].1, metadata());
    assert!(seen[3].1.is_empty());
    assert!(s.writes.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn release_group_once_after_consumption_and_physical_stop() {
    let (s, p) = setup(Stages::default()).await;
    s.turn("u", vec![call("c")]).await;
    let group = s.calls.lock().unwrap()[0].group_id.clone();
    s.tool(0, "done").await;
    s.finish("answer", vec![]).await;
    assert!(p.retired.lock().unwrap().is_empty());
    s.stop(1, "STOPPED");
    pump().await;
    s.tool(0, "done").await;
    assert_eq!(&*p.retired.lock().unwrap(), &[group]);
    assert_eq!(&*p.confirmed.lock().unwrap(), &[1]);
}

#[tokio::test(start_paused = true)]
async fn cancel_revokes_inflight_projection_without_confirm() {
    let (s, p) = setup(Stages {
        hold: Some(Notify::new()),
        ..Default::default()
    })
    .await;
    s.turn("u", vec![call("c")]).await;
    s.tool(0, "delayed").await;
    let live = p.seen.lock().unwrap().last().unwrap().2.clone();
    assert!(live.active());
    s.session.cancel(Target::Call("c".into()), "cancel").await;
    p.hold.as_ref().unwrap().notify_one();
    pump().await;
    assert!(!live.active());
    assert_eq!(&*p.revoked.lock().unwrap(), &[1]);
    assert!(p.confirmed.lock().unwrap().is_empty());
    assert_eq!(s.history(), "UA");
}

#[tokio::test(start_paused = true)]
async fn interrupted_notification_references_the_only_committed_segment() {
    let (s, p) = setup(Stages::default()).await;
    s.user("one").await;
    s.chunk(1, "partial", false).await;
    s.session
        .cancel(Target::Input("one".into()), "cancel")
        .await;
    pump().await;
    let ends = p.completions.lock().unwrap();
    let writes = s.writes.lock().unwrap();
    assert_eq!(ends.len(), 1);
    assert_eq!(writes.len(), 1);
    assert_eq!(ends[0].kind, "INTERRUPTED");
    assert_eq!(ends[0].commit, writes[0].commit_id);
    assert_eq!(ends[0].revision, writes[0].revision);
    assert_eq!(ends[0].prefix, writes[0].segment[1].content);
    assert_eq!(&*s.said.lock().unwrap(), &["partial"]);
}

#[tokio::test(start_paused = true)]
async fn stage_failure_never_falls_through_to_legacy() {
    let (s, p) = setup(Stages {
        fail: true,
        ..Default::default()
    })
    .await;
    let r = s.user("a").await;
    advance(101).await;
    assert_eq!(r.completed().await.status, "FAILED");
    assert!(s.invocations.lock().unwrap().is_empty());
    assert_eq!(s.count(), 0);
    assert_eq!(p.names(), ["begin", "prepare", "prepare", "end"]);
}

#[tokio::test]
async fn reject_reserved_business_metadata_during_assembly() {
    let core = Arc::new(RecordingPorts::default());
    let mut b = core.bindings();
    b.hooks = Arc::new(Provider {
        core,
        stages: Arc::default(),
        key: "sdk.secret",
    });
    assert!(SessionEngine::start(definition("{}"), b).is_err());
}
