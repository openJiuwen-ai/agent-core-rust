use async_trait::async_trait;
use openjiuwen_core::models::ToolCall;
use openjiuwen_core::agents::runtime::store_sqlite::SqliteSessionStore;
use openjiuwen_harness::runtime::{executor::DurableToolExecutor, store::*};
use openjiuwen_harness::{runtime::*, services::memory::*, subagents::*};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("person-a-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn context(path: &std::path::Path) -> ToolExecutionContext {
    ToolExecutionContext {
        identity: RunIdentity {
            session_id: "s".into(),
            run_id: "r".into(),
            agent_id: "a".into(),
            parent_run_id: None,
        },
        workspace: WorkspaceBinding {
            backend: ExecutionBackend::LocalControlled,
            project_id: "p".into(),
            repo_id: Some("repo".into()),
            worktree_id: None,
            root: path.into(),
            cwd: path.into(),
            data_dir: path.join("data"),
            temp_dir: path.join("temp"),
            branch: None,
        },
        allowed_tools: BTreeSet::from(["write".into()]),
        deadline: None,
        cancel: Cancellation::default(),
        events: None,
    }
}
struct Writer(Arc<AtomicUsize>);
#[async_trait]
impl ContextualTool for Writer {
    fn name(&self) -> &str {
        "write"
    }
    async fn invoke(&self, ctx: &ToolExecutionContext, args: Value) -> Result<Value> {
        self.0.fetch_add(1, Ordering::SeqCst);
        std::fs::write(
            ctx.workspace.cwd.join("result"),
            args["text"].as_str().unwrap_or("empty"),
        )
        .unwrap();
        Ok(args)
    }
}
struct Gate;
#[async_trait]
impl ToolGate for Gate {
    async fn decide(&self, _: &ToolExecutionContext, call: &ToolCall) -> Result<ToolDecision> {
        Ok(match call.id.as_deref().unwrap() {
            "pause" => ToolDecision::Suspend {
                prompt: "approve write".into(),
            },
            "deny" => ToolDecision::Deny {
                reason: "read-only".into(),
            },
            "rewrite" => ToolDecision::Replace {
                call: ToolCall::new("rewrite", "write", r#"{"text":"rewritten"}"#),
            },
            _ => ToolDecision::Allow,
        })
    }
}

struct InputGate;
#[async_trait]
impl ToolGate for InputGate {
    async fn decide(&self, _: &ToolExecutionContext, _: &ToolCall) -> Result<ToolDecision> {
        Ok(ToolDecision::RequestInput {
            request: InteractionRequest {
                kind: "ask_user".into(),
                prompt: "choose".into(),
                input_schema: serde_json::json!({"type":"string"}),
                presentation: serde_json::json!({"questions":[{"id":"q","question":"Choose"}]}),
                action: InteractionAction::ResolveTool,
            },
        })
    }
}
fn executor(store: Arc<dyn SessionStore>, count: &Arc<AtomicUsize>) -> DurableToolExecutor {
    DurableToolExecutor::new(store, Arc::new(Gate), vec![Arc::new(Writer(count.clone()))]).unwrap()
}
#[tokio::test]
async fn restart_second_call_duplicate_approval_and_ownership() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let count = Arc::new(AtomicUsize::new(0));
    let db = temp.0.join("session.db");
    let first = executor(Arc::new(SqliteSessionStore::open(&db).unwrap()), &count);
    let waiting = first
        .start(
            &ctx,
            vec![
                ToolCall::new("one", "write", "{}"),
                ToolCall::new("pause", "write", "{}"),
            ],
        )
        .await
        .unwrap();
    assert_eq!(waiting.state, RunState::WaitingInput);
    assert_eq!(count.load(Ordering::SeqCst), 1);
    let interrupt = waiting.pending.unwrap().id;
    drop(first);
    let resumed = executor(Arc::new(SqliteSessionStore::open(&db).unwrap()), &count);
    let mut wrong = ctx.clone();
    wrong.identity.agent_id = "intruder".into();
    assert!(resumed
        .resume(&wrong, &interrupt, "request", true)
        .await
        .is_err());
    let mut broader = ctx.clone();
    broader.allowed_tools.insert("extra".into());
    assert!(resumed
        .resume(&broader, &interrupt, "request", true)
        .await
        .is_err());
    assert_eq!(
        resumed
            .resume(&ctx, &interrupt, "request", true)
            .await
            .unwrap()
            .state,
        RunState::Completed
    );
    assert_eq!(count.load(Ordering::SeqCst), 2);
    assert_eq!(
        resumed
            .resume(&ctx, &interrupt, "request", true)
            .await
            .unwrap()
            .state,
        RunState::Completed
    );
    assert_eq!(count.load(Ordering::SeqCst), 2);
    assert!(resumed
        .resume(&ctx, &interrupt, "request", false)
        .await
        .is_err());
    assert!(resumed
        .resume(&ctx, &interrupt, "new-request", true)
        .await
        .is_err());
}

#[tokio::test]
async fn request_input_resolves_call_without_invoking_tool_and_is_idempotent() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let count = Arc::new(AtomicUsize::new(0));
    let ex = DurableToolExecutor::new(
        Arc::new(InMemorySessionStore::default()),
        Arc::new(InputGate),
        vec![Arc::new(Writer(count.clone()))],
    )
    .unwrap();
    let waiting = ex
        .start(&ctx, vec![ToolCall::new("input", "write", "{}")])
        .await
        .unwrap();
    let pending = waiting.pending.unwrap();
    assert_eq!(pending.action, InteractionAction::ResolveTool);
    let reply = InteractionReply {
        request_id: "answer-1".into(),
        interrupt_id: pending.id,
        tool_call_id: pending.call_id,
        decision: InteractionDecision::Resolve {
            input: serde_json::json!({"answers":{"q":"A"}}),
            tool_result: serde_json::json!("q: A"),
        },
    };
    let completed = ex.reply(&ctx, reply.clone()).await.unwrap();
    assert_eq!(completed.state, RunState::Completed);
    assert_eq!(count.load(Ordering::SeqCst), 0);
    assert!(matches!(
        &completed.completed[0].outcome,
        ToolOutcome::Success(value) if value == "q: A"
    ));
    assert_eq!(
        ex.reply(&ctx, reply.clone()).await.unwrap().revision,
        completed.revision
    );
    let mut conflict = reply;
    conflict.decision = InteractionDecision::Resolve {
        input: serde_json::json!({"answers":{"q":"B"}}),
        tool_result: serde_json::json!("q: B"),
    };
    assert_eq!(ex.reply(&ctx, conflict).await.unwrap_err().kind, ErrorKind::Conflict);
}
#[tokio::test]
async fn gate_deny_suspend_and_rewrite_have_real_effects() {
    for (id, expected_count) in [("deny", 0), ("pause", 0), ("rewrite", 1)] {
        let temp = Temp::new();
        let ctx = context(&temp.0);
        let count = Arc::new(AtomicUsize::new(0));
        let ex = executor(Arc::new(InMemorySessionStore::default()), &count);
        let snapshot = ex
            .start(&ctx, vec![ToolCall::new(id, "write", "{}")])
            .await
            .unwrap();
        assert_eq!(count.load(Ordering::SeqCst), expected_count);
        assert_eq!(temp.0.join("result").exists(), expected_count > 0);
        if id == "rewrite" {
            assert_eq!(
                std::fs::read_to_string(temp.0.join("result")).unwrap(),
                "rewritten"
            );
        }
        if id == "deny" {
            assert!(matches!(
                snapshot.completed[0].outcome,
                ToolOutcome::Denied { .. }
            ));
        }
    }
}
struct FaultStore {
    base: InMemorySessionStore,
    fail_at: u64,
}
impl SessionStore for FaultStore {
    fn load(&self, s: &str) -> Result<Option<ExecutionSnapshot>> {
        self.base.load(s)
    }
    fn commit(&self, s: &ExecutionSnapshot, expected: u64) -> Result<()> {
        if s.revision == self.fail_at {
            return Err(RuntimeError::new(ErrorKind::Storage, "injected failure"));
        }
        self.base.commit(s, expected)
    }
}
#[tokio::test]
async fn crash_after_effect_does_not_replay() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let count = Arc::new(AtomicUsize::new(0));
    let store = Arc::new(FaultStore {
        base: InMemorySessionStore::default(),
        fail_at: 3,
    });
    let ex = executor(store.clone(), &count);
    assert!(ex
        .start(&ctx, vec![ToolCall::new("one", "write", "{}")])
        .await
        .is_err());
    let stored = store.load("s").unwrap().unwrap();
    assert_eq!(stored.in_flight.as_deref(), Some("one"));
    assert_eq!(count.load(Ordering::SeqCst), 1);
    // Transfer the last durable snapshot to a healthy store (simulated restart).
    let healthy = Arc::new(InMemorySessionStore::default());
    let mut saved = stored;
    saved.revision = 1;
    healthy.commit(&saved, 0).unwrap();
    let ex = executor(healthy, &count);
    assert_eq!(ex.recover(&ctx).unwrap().state, RunState::RecoveryRequired);
    assert!(ex
        .start(&ctx, vec![ToolCall::new("one", "write", "{}")])
        .await
        .is_err());
    assert_eq!(count.load(Ordering::SeqCst), 1);
}
#[tokio::test]
async fn failed_intent_commit_never_invokes_tool() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let count = Arc::new(AtomicUsize::new(0));
    let ex = executor(
        Arc::new(FaultStore {
            base: InMemorySessionStore::default(),
            fail_at: 2,
        }),
        &count,
    );
    assert!(ex
        .start(&ctx, vec![ToolCall::new("one", "write", "{}")])
        .await
        .is_err());
    assert_eq!(count.load(Ordering::SeqCst), 0);
}
#[tokio::test]
async fn policy_cancel_and_session_conflicts() {
    let temp = Temp::new();
    let mut ctx = context(&temp.0);
    let count = Arc::new(AtomicUsize::new(0));
    let ex = executor(Arc::new(InMemorySessionStore::default()), &count);
    ctx.allowed_tools.clear();
    let s = ex
        .start(&ctx, vec![ToolCall::new("one", "write", "{}")])
        .await
        .unwrap();
    assert!(matches!(s.completed[0].outcome, ToolOutcome::Denied { .. }));
    ctx.identity.run_id = "second".into();
    ctx.cancel.cancel();
    assert_eq!(
        ex.start(&ctx, vec![ToolCall::new("one", "write", "{}")])
            .await
            .unwrap()
            .state,
        RunState::Cancelled
    );
    assert_eq!(count.load(Ordering::SeqCst), 0);
}
struct Embedding {
    fail: bool,
    model: &'static str,
}
#[async_trait]
impl EmbeddingProvider for Embedding {
    fn identity(&self) -> EmbeddingIdentity {
        EmbeddingIdentity {
            provider: "fixture".into(),
            model: self.model.into(),
            dimension: 2,
        }
    }
    async fn embed(&self, text: &[String], _: &Cancellation) -> Result<Vec<Vec<f32>>> {
        if self.fail {
            return Err(RuntimeError::new(
                ErrorKind::Provider,
                "injected embedding failure",
            ));
        }
        Ok(text
            .iter()
            .map(|s| {
                if s.contains("rust") {
                    vec![1.0, 0.0]
                } else {
                    vec![0.0, 1.0]
                }
            })
            .collect())
    }
}
fn scope() -> MemoryScope {
    MemoryScope {
        project: "p".into(),
        repo: Some("repo".into()),
        branch: None,
        worktree: None,
    }
}
fn memory(path: &std::path::Path, fail: bool, model: &'static str) -> CodingMemory {
    CodingMemory::open(path, Arc::new(Embedding { fail, model }), 100).unwrap()
}
fn recall_request(scope: MemoryScope) -> RecallRequest {
    RecallRequest {
        scope,
        query: "rust".into(),
        top_k: 5,
        max_chars: 1000,
        deadline: tokio::time::Instant::now() + std::time::Duration::from_secs(5),
        cancel: Cancellation::default(),
    }
}
#[tokio::test]
async fn memory_versions_scope_restart_delete_and_model_change() {
    let temp = Temp::new();
    let mem = memory(&temp.0, false, "m1");
    let cancel = Cancellation::default();
    let doc = mem
        .write(scope(), "fact".into(), "rust ownership".into(), &cancel)
        .await
        .unwrap();
    assert_eq!(
        mem.recall(recall_request(scope())).await.unwrap()[0].document_id,
        doc.id
    );
    let mut foreign = scope();
    foreign.project = "other".into();
    assert!(mem
        .recall(recall_request(foreign.clone()))
        .await
        .unwrap()
        .is_empty());
    assert!(mem.read(&foreign, &doc.id).is_err());
    let edited = mem
        .edit(&scope(), &doc.id, 1, "rust borrowing".into(), &cancel)
        .await
        .unwrap();
    assert_eq!(edited.version, 2);
    assert!(mem
        .edit(&scope(), &doc.id, 1, "stale".into(), &cancel)
        .await
        .is_err());
    drop(mem);
    let mem = memory(&temp.0, false, "m2");
    assert_eq!(mem.index_status(&scope()).unwrap().rebuild_required, 1);
    assert!(mem
        .recall(recall_request(scope()))
        .await
        .unwrap()
        .is_empty());
    mem.rebuild(&scope(), &doc.id, &cancel).await.unwrap();
    assert_eq!(
        mem.recall(recall_request(scope())).await.unwrap()[0].version,
        2
    );
    mem.delete(&scope(), &doc.id, 2).unwrap();
    assert!(mem
        .recall(recall_request(scope()))
        .await
        .unwrap()
        .is_empty());
}
#[tokio::test]
async fn failed_reindex_excludes_old_version_and_can_rebuild() {
    let temp = Temp::new();
    let cancel = Cancellation::default();
    let mem = memory(&temp.0, false, "m1");
    let doc = mem
        .write(scope(), "fact".into(), "rust old".into(), &cancel)
        .await
        .unwrap();
    drop(mem);
    let failing = memory(&temp.0, true, "m1");
    assert!(failing
        .edit(&scope(), &doc.id, 1, "rust new".into(), &cancel)
        .await
        .is_err());
    assert_eq!(failing.index_status(&scope()).unwrap().pending, 1);
    drop(failing);
    let mem = memory(&temp.0, false, "m1");
    assert!(mem
        .recall(recall_request(scope()))
        .await
        .unwrap()
        .is_empty());
    mem.rebuild(&scope(), &doc.id, &cancel).await.unwrap();
    assert_eq!(
        mem.recall(recall_request(scope())).await.unwrap()[0].text,
        "rust new"
    );
    let request = recall_request(scope());
    request.cancel.cancel();
    assert_eq!(
        mem.recall(request).await.unwrap_err().kind,
        ErrorKind::Cancelled
    );
}
fn child(ctx: &ToolExecutionContext, id: &str) -> ChildSnapshot {
    ChildSnapshot {
        identity: RunIdentity {
            session_id: format!("s-{id}"),
            run_id: id.into(),
            agent_id: id.into(),
            parent_run_id: Some(ctx.identity.run_id.clone()),
        },
        parent: ctx.identity.clone(),
        workspace: ctx.workspace.clone(),
        lease_id: None,
        allowed_tools: BTreeSet::from(["write".into(), "forbidden".into()]),
        depth: 999,
        state: RunState::Completed,
        result: None,
        result_consumed: false,
        pending: None,
    }
}
#[tokio::test]
async fn children_limit_permissions_wait_and_once_only_results() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let db = temp.0.join("children.db");
    let registry = SubagentRegistry::open(&db, 1, 1).unwrap();
    let c = registry.spawn(&ctx, child(&ctx, "c")).unwrap();
    assert_eq!(c.depth, 1);
    assert!(!c.allowed_tools.contains("forbidden"));
    assert!(registry.spawn(&ctx, child(&ctx, "d")).is_err());
    assert_eq!(
        registry
            .wait(&ctx.identity, "c", std::time::Duration::from_millis(5))
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Deadline
    );
    let mut cctx = ctx.clone();
    cctx.identity = c.identity.clone();
    assert!(registry.spawn(&cctx, child(&cctx, "grandchild")).is_err());
    let mut s = ExecutionSnapshot::new(&cctx, vec![]);
    s.state = RunState::Completed;
    registry.update(&s).unwrap();
    drop(registry);
    let registry = SubagentRegistry::open(&db, 1, 1).unwrap();
    assert!(registry.take_result(&ctx.identity, "c").unwrap().is_some());
    assert!(registry.take_result(&ctx.identity, "c").unwrap().is_none());
}

#[tokio::test]
#[ignore = "requires explicit live embedding configuration and network"]
async fn live_embedding_semantic_recall() {
    let temp = Temp::new();
    let provider = HttpEmbeddingProvider::new(
        std::env::var("JIUWEN_EMBEDDING_URL").expect("JIUWEN_EMBEDDING_URL"),
        std::env::var("JIUWEN_EMBEDDING_API_KEY").expect("JIUWEN_EMBEDDING_API_KEY"),
        EmbeddingIdentity {
            provider: "live".into(),
            model: std::env::var("JIUWEN_EMBEDDING_MODEL").expect("JIUWEN_EMBEDDING_MODEL"),
            dimension: std::env::var("JIUWEN_EMBEDDING_DIMENSION")
                .expect("JIUWEN_EMBEDDING_DIMENSION")
                .parse()
                .unwrap(),
        },
    )
    .unwrap();
    let mem = CodingMemory::open(&temp.0, Arc::new(provider), 100).unwrap();
    let cancel = Cancellation::default();
    let target=mem.write(scope(),"experience".into(),"When an operation times out after submitting a payment, check its receipt before attempting it again to avoid duplicate charges.".into(),&cancel).await.unwrap();
    mem.write(
        scope(),
        "unrelated".into(),
        "The website uses a blue background and rounded buttons.".into(),
        &cancel,
    )
    .await
    .unwrap();
    let mut req = recall_request(scope());
    req.query = "How should uncertain side effects be handled during crash recovery?".into();
    req.top_k = 1;
    req.deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
    let hits = mem.recall(req).await.unwrap();
    assert_eq!(hits[0].document_id, target.id);
    eprintln!(
        "live semantic recall: source={}, score={}, version={}",
        hits[0].source, hits[0].score, hits[0].version
    );
}

#[tokio::test]
async fn approved_reply_survives_crash_before_tool_intent() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let count = Arc::new(AtomicUsize::new(0));
    let store = Arc::new(FaultStore {
        base: InMemorySessionStore::default(),
        fail_at: 4,
    });
    let ex = executor(store.clone(), &count);
    let waiting = ex
        .start(&ctx, vec![ToolCall::new("pause", "write", "{}")])
        .await
        .unwrap();
    let interrupt = waiting.pending.unwrap().id;
    assert!(ex.resume(&ctx, &interrupt, "approve", true).await.is_err());
    assert_eq!(count.load(Ordering::SeqCst), 0);
    let mut saved = store.load("s").unwrap().unwrap();
    assert_eq!(saved.authorized_call.as_deref(), Some("pause"));
    saved.revision = 1;
    let healthy = Arc::new(InMemorySessionStore::default());
    healthy.commit(&saved, 0).unwrap();
    let ex = executor(healthy, &count);
    assert_eq!(
        ex.continue_queued(&ctx).await.unwrap().state,
        RunState::Completed
    );
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

// Faults wrap the real SQLite commit path, so restart tests use durable state.
struct EventFaultStore {
    base: Arc<dyn SessionStore>,
    event: &'static str,
}
impl SessionStore for EventFaultStore {
    fn load(&self, session: &str) -> Result<Option<ExecutionSnapshot>> {
        self.base.load(session)
    }
    fn commit(&self, snapshot: &ExecutionSnapshot, expected: u64) -> Result<()> {
        if snapshot.outbox.last().is_some_and(|e| e.kind == self.event) {
            return Err(RuntimeError::new(
                ErrorKind::Storage,
                "injected event failure",
            ));
        }
        self.base.commit(snapshot, expected)
    }
}
fn recovery_request(
    snapshot: &ExecutionSnapshot,
    resolution: RecoveryResolution,
) -> RecoveryRequest {
    RecoveryRequest {
        request_id: "reconcile-1".into(),
        expected_revision: snapshot.revision,
        call_id: snapshot.in_flight.clone().unwrap(),
        evidence_reference: "artifact:verified-process-and-file".into(),
        resolution,
    }
}
async fn uncertain_batch(
    ctx: &ToolExecutionContext,
    store: Arc<dyn SessionStore>,
    count: &Arc<AtomicUsize>,
) -> ExecutionSnapshot {
    let failing = executor(
        Arc::new(EventFaultStore {
            base: store.clone(),
            event: "tool_finished",
        }),
        count,
    );
    assert_eq!(
        failing
            .start(
                ctx,
                vec![
                    ToolCall::new("one", "write", "{}"),
                    ToolCall::new("two", "write", "{}")
                ]
            )
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Storage
    );
    executor(store, count).recover(ctx).unwrap()
}

#[tokio::test]
async fn recovery_verified_result_survives_restart_without_replaying_effect() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let count = Arc::new(AtomicUsize::new(0));
    let db = temp.0.join("recovery.db");
    let store = Arc::new(SqliteSessionStore::open(&db).unwrap());
    let uncertain = uncertain_batch(&ctx, store.clone(), &count).await;
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert!(temp.0.join("result").exists());
    let request = recovery_request(
        &uncertain,
        RecoveryResolution::VerifiedSuccess(serde_json::json!({"verified": true})),
    );
    let ex = executor(store.clone(), &count);
    // Observation/reclassification cannot invalidate the operator's revision.
    assert_eq!(ex.recover(&ctx).unwrap().revision, uncertain.revision);
    let resolved = ex.resolve_recovery(&ctx, request.clone()).unwrap();
    assert_eq!(resolved.state, RunState::Queued);
    assert_eq!(resolved.next_call, 1);
    assert_eq!(resolved.completed.len(), 1);
    assert_eq!(count.load(Ordering::SeqCst), 1);
    drop(ex);
    drop(store);
    let ex = executor(Arc::new(SqliteSessionStore::open(&db).unwrap()), &count);
    assert_eq!(
        ex.resolve_recovery(&ctx, request.clone()).unwrap().revision,
        resolved.revision
    );
    let done = ex.continue_queued(&ctx).await.unwrap();
    assert_eq!(done.state, RunState::Completed);
    assert_eq!(done.completed.len(), 2);
    assert_eq!(count.load(Ordering::SeqCst), 2);
    assert_eq!(
        ex.resolve_recovery(&ctx, request.clone()).unwrap().revision,
        done.revision
    );
    let mut conflicting = request;
    conflicting.resolution = RecoveryResolution::VerifiedNotExecuted;
    assert_eq!(
        ex.resolve_recovery(&ctx, conflicting).unwrap_err().kind,
        ErrorKind::Conflict
    );
    assert_eq!(count.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn recovery_validates_ownership_attempt_and_evidence() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let count = Arc::new(AtomicUsize::new(0));
    let store = Arc::new(InMemorySessionStore::default());
    let uncertain = uncertain_batch(&ctx, store.clone(), &count).await;
    let ex = executor(store, &count);
    let request = recovery_request(&uncertain, RecoveryResolution::Abort);
    for field in 0..4 {
        let mut wrong = ctx.clone();
        match field {
            0 => wrong.identity.parent_run_id = Some("other-parent".into()),
            1 => wrong.identity.run_id = "other-run".into(),
            2 => wrong.workspace.cwd = temp.0.join("other-worktree"),
            _ => {
                wrong.allowed_tools.insert("extra".into());
            }
        }
        assert_eq!(
            ex.resolve_recovery(&wrong, request.clone())
                .unwrap_err()
                .kind,
            ErrorKind::InvalidInput
        );
    }
    for field in 0..4 {
        let mut invalid = request.clone();
        match field {
            0 => invalid.call_id = "two".into(),
            1 => invalid.evidence_reference = " ".into(),
            2 => invalid.request_id.clear(),
            _ => invalid.expected_revision -= 1,
        }
        assert!(ex.resolve_recovery(&ctx, invalid).is_err());
    }
    assert_eq!(ex.snapshot(&ctx).unwrap().revision, uncertain.revision);
    let aborted = ex.resolve_recovery(&ctx, request).unwrap();
    assert_eq!(aborted.state, RunState::Failed);
    assert!(aborted.in_flight.is_none());
    assert!(aborted.completed.is_empty()); // No fabricated success/rollback.
    assert_eq!(ex.recover(&ctx).unwrap().revision, aborted.revision);
    assert!(ex.continue_queued(&ctx).await.is_err());
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn recovery_not_executed_requires_fresh_gate_and_distinct_approval_key() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let count = Arc::new(AtomicUsize::new(0));
    let store = Arc::new(InMemorySessionStore::default());
    // Crash after persisted intent but before invoke: safe to verify no effect.
    let mut intent = ExecutionSnapshot::new(&ctx, vec![ToolCall::new("pause", "write", "{}")]);
    intent.revision = 1;
    intent.state = RunState::Running;
    intent.in_flight = Some("pause".into());
    intent.authorized_call = Some("pause".into());
    intent
        .consumed_requests
        .insert(serde_json::to_string(&("old-approval", "old-interrupt", true)).unwrap());
    store.commit(&intent, 0).unwrap();
    let ex = executor(store, &count);
    let uncertain = ex.recover(&ctx).unwrap();
    let request = recovery_request(&uncertain, RecoveryResolution::VerifiedNotExecuted);
    let mut reused = request.clone();
    reused.request_id = "old-approval".into();
    assert_eq!(
        ex.resolve_recovery(&ctx, reused).unwrap_err().kind,
        ErrorKind::Conflict
    );
    let queued = ex.resolve_recovery(&ctx, request.clone()).unwrap();
    assert!(queued.authorized_call.is_none());
    assert_eq!(queued.next_call, 0);
    let waiting = ex.continue_queued(&ctx).await.unwrap();
    assert_eq!(waiting.state, RunState::WaitingInput);
    assert_eq!(count.load(Ordering::SeqCst), 0);
    assert!(!temp.0.join("result").exists());
    let interrupt = waiting.pending.unwrap().id;
    assert_eq!(
        ex.resume(&ctx, &interrupt, &request.request_id, true)
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Conflict
    );
    assert_eq!(
        ex.resume(&ctx, &interrupt, "fresh-approval", true)
            .await
            .unwrap()
            .state,
        RunState::Completed
    );
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[derive(Default)]
struct RecordedEvents(std::sync::Mutex<Vec<String>>);
impl EventSink for RecordedEvents {
    fn emit(&self, event: &RuntimeEvent) {
        self.0.lock().unwrap().push(event.kind.clone());
    }
}
#[tokio::test]
async fn recovery_save_failure_never_publishes_or_advances() {
    let temp = Temp::new();
    let mut ctx = context(&temp.0);
    let count = Arc::new(AtomicUsize::new(0));
    let store = Arc::new(SqliteSessionStore::open(temp.0.join("failure.db")).unwrap());
    let uncertain = uncertain_batch(&ctx, store.clone(), &count).await;
    let events = Arc::new(RecordedEvents::default());
    ctx.events = Some(events.clone());
    let request = recovery_request(
        &uncertain,
        RecoveryResolution::VerifiedFailure {
            code: "verified-exit-1".into(),
            retriable: false,
        },
    );
    let ex = executor(
        Arc::new(EventFaultStore {
            base: store.clone(),
            event: "recovery_resolved",
        }),
        &count,
    );
    assert_eq!(
        ex.resolve_recovery(&ctx, request.clone()).unwrap_err().kind,
        ErrorKind::Storage
    );
    assert!(events.0.lock().unwrap().is_empty());
    let saved = ex.snapshot(&ctx).unwrap();
    assert_eq!(saved.revision, uncertain.revision);
    assert_eq!(saved.state, RunState::RecoveryRequired);
    assert!(saved.recovery_resolutions.is_empty());
    assert!(ex.continue_queued(&ctx).await.is_err());
    let ex = executor(store, &count);
    let resolved = ex.resolve_recovery(&ctx, request).unwrap();
    assert!(
        matches!(&resolved.completed[0].outcome, ToolOutcome::Failure { code, retriable: false, .. } if code == "verified-exit-1")
    );
    assert_eq!(*events.0.lock().unwrap(), vec!["recovery_resolved"]);
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[test]
fn recovery_snapshot_accepts_existing_v1_without_resolution_field() {
    let temp = Temp::new();
    let mut json = serde_json::to_value(ExecutionSnapshot::new(&context(&temp.0), vec![])).unwrap();
    json.as_object_mut().unwrap().remove("recovery_resolutions");
    json["schema_version"] = serde_json::json!(1);
    let old: ExecutionSnapshot = serde_json::from_value(json).unwrap();
    assert_eq!(old.schema_version, 1);
    assert!(old.recovery_resolutions.is_empty());
}

struct SynchronizedLoadStore {
    base: SqliteSessionStore,
    barrier: Arc<std::sync::Barrier>,
}
impl SessionStore for SynchronizedLoadStore {
    fn load(&self, session: &str) -> Result<Option<ExecutionSnapshot>> {
        let snapshot = self.base.load(session)?;
        self.barrier.wait();
        Ok(snapshot)
    }
    fn commit(&self, snapshot: &ExecutionSnapshot, expected: u64) -> Result<()> {
        self.base.commit(snapshot, expected)
    }
}
#[tokio::test]
async fn recovery_competing_sqlite_resolvers_commit_only_one_decision() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let count = Arc::new(AtomicUsize::new(0));
    let db = temp.0.join("race.db");
    let store = Arc::new(SqliteSessionStore::open(&db).unwrap());
    let uncertain = uncertain_batch(&ctx, store.clone(), &count).await;
    let barrier = Arc::new(std::sync::Barrier::new(2));
    let resolvers: Vec<_> = (0..2)
        .map(|_| {
            executor(
                Arc::new(SynchronizedLoadStore {
                    base: SqliteSessionStore::open(&db).unwrap(),
                    barrier: barrier.clone(),
                }),
                &count,
            )
        })
        .collect();
    let outcomes = std::thread::scope(|scope| {
        let handles: Vec<_> = resolvers
            .into_iter()
            .enumerate()
            .map(|(i, ex)| {
                let ctx = &ctx;
                let mut request = recovery_request(
                    &uncertain,
                    RecoveryResolution::VerifiedSuccess(Value::from(i)),
                );
                request.request_id = format!("resolver-{i}");
                scope.spawn(move || ex.resolve_recovery(ctx, request))
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(outcomes.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(
        outcomes
            .iter()
            .filter(|r| r.as_ref().is_err_and(|e| e.kind == ErrorKind::Conflict))
            .count(),
        1
    );
    let saved = store.load("s").unwrap().unwrap();
    assert_eq!(saved.revision, uncertain.revision + 1);
    assert_eq!(saved.recovery_resolutions.len(), 1);
    assert_eq!(saved.completed.len(), 1);
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn recovery_old_decision_cannot_resolve_a_later_attempt_of_same_call() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let count = Arc::new(AtomicUsize::new(0));
    let store = Arc::new(InMemorySessionStore::default());
    let mut intent = ExecutionSnapshot::new(&ctx, vec![ToolCall::new("one", "write", "{}")]);
    intent.state = RunState::Running;
    intent.in_flight = Some("one".into());
    intent.revision = 1;
    store.commit(&intent, 0).unwrap();
    let ex = executor(store.clone(), &count);
    let first = ex.recover(&ctx).unwrap();
    let old = recovery_request(&first, RecoveryResolution::VerifiedNotExecuted);
    ex.resolve_recovery(&ctx, old.clone()).unwrap();
    let faulty = executor(
        Arc::new(EventFaultStore {
            base: store,
            event: "tool_finished",
        }),
        &count,
    );
    assert!(faulty.continue_queued(&ctx).await.is_err());
    let second = ex.recover(&ctx).unwrap();
    assert_eq!(second.state, RunState::RecoveryRequired);
    // A duplicate only observes the current state. It cannot authorize a retry.
    assert_eq!(
        ex.resolve_recovery(&ctx, old.clone()).unwrap().revision,
        second.revision
    );
    let mut stale = old;
    stale.request_id = "new-key-stale-attempt".into();
    assert_eq!(
        ex.resolve_recovery(&ctx, stale).unwrap_err().kind,
        ErrorKind::Conflict
    );
    assert!(ex.continue_queued(&ctx).await.is_err());
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[path = "contracts/worker_leases.rs"]
mod worker_leases;

#[path = "contracts/memory_integration.rs"]
mod memory_integration;
#[path = "contracts/memory_sources.rs"]
mod memory_sources;

#[path = "contracts/subagent_lifecycle.rs"]
mod subagent_lifecycle;

#[path = "contracts/react_runtime.rs"]
mod react_runtime;

#[path = "contracts/assembly.rs"]
mod assembly;
