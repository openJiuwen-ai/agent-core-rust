use super::*;
use openjiuwen_core::{
    common::exception::BaseError,
    foundation::llm::{
        chunk::AssistantMessageChunk,
        client::BaseModelClient,
        message::{AssistantMessage, BaseMessage},
        model::Model,
        model_request_config::ModelClientConfig,
    },
    foundation::tool::tool_info::ToolInfo,
    session::session::create_agent_session,
    single_agent::{
        agent_callback_manager::AgentCallback,
        rail::{AgentCallbackContext, AgentCallbackEvent, ModelCallInputs},
        react_agent::ReActAgent,
    },
};
use openjiuwen_harness::{rails::memory_recall::*, tools::memory::*};
use std::{sync::Mutex, time::Duration};

fn memory(root: &std::path::Path) -> Arc<CodingMemory> {
    Arc::new(
        CodingMemory::open(
            root,
            Arc::new(Embedding {
                fail: false,
                model: "fixture",
            }),
            32,
        )
        .unwrap(),
    )
}
fn memory_context(root: &std::path::Path) -> ToolExecutionContext {
    let mut ctx = context(root);
    ctx.allowed_tools = [
        "memory_write",
        "memory_edit",
        "memory_delete",
        "memory_read",
        "memory_recall",
        "memory_index_status",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    ctx
}
fn tool(tools: &[Arc<MemoryTool>], name: &str) -> Arc<MemoryTool> {
    tools.iter().find(|t| t.name() == name).unwrap().clone()
}
#[tokio::test]
async fn memory_tools_crud_versions_scope_and_schema() {
    let temp = Temp::new();
    let service = memory(&temp.0);
    let ctx = memory_context(&temp.0);
    let tools = MemoryTool::all(service.clone(), MemoryLimits::default()).unwrap();
    assert_eq!(tools.len(), 6);
    for t in &tools {
        assert_eq!(t.card().input_params["additionalProperties"], false);
        assert!(t.card().input_params["properties"].get("scope").is_none());
    }
    let write = tool(&tools, "memory_write");
    let doc = write
        .invoke(
            &ctx,
            serde_json::json!({"category":"lesson","content":"automobile engine repair"}),
        )
        .await
        .unwrap();
    let id = doc["id"].as_str().unwrap();
    assert_eq!(
        doc["scope"],
        serde_json::to_value(workspace_scope(&ctx.workspace)).unwrap()
    );
    let read = tool(&tools, "memory_read");
    assert_eq!(
        read.invoke(&ctx, serde_json::json!({"id":id}))
            .await
            .unwrap()["version"],
        1
    );
    for variant in 0..3 {
        let mut foreign = ctx.clone();
        match variant {
            0 => foreign.workspace.project_id = "other-project".into(),
            1 => foreign.workspace.branch = Some("other-branch".into()),
            _ => foreign.workspace.worktree_id = Some("other-worktree".into()),
        }
        assert_eq!(
            read.invoke(&foreign, serde_json::json!({"id":id}))
                .await
                .unwrap_err()
                .kind,
            ErrorKind::NotFound
        );
    }
    assert!(write
        .invoke(
            &ctx,
            serde_json::json!({"category":"x","content":"x","scope":{"project":"foreign"}})
        )
        .await
        .is_err());
    let edit = tool(&tools, "memory_edit");
    assert!(edit
        .invoke(
            &ctx,
            serde_json::json!({"id":id,"expected_version":0,"content":"new"})
        )
        .await
        .is_err());
    assert_eq!(
        edit.invoke(
            &ctx,
            serde_json::json!({"id":id,"expected_version":1,"content":"vehicle motor service"})
        )
        .await
        .unwrap()["version"],
        2
    );
    assert_eq!(
        edit.invoke(
            &ctx,
            serde_json::json!({"id":id,"expected_version":1,"content":"stale"})
        )
        .await
        .unwrap_err()
        .kind,
        ErrorKind::Conflict
    );
    let hits = tool(&tools, "memory_recall")
        .invoke(&ctx, serde_json::json!({"query":"car"}))
        .await
        .unwrap();
    assert_eq!(hits[0]["document_id"], id);
    assert_eq!(hits[0]["version"], 2);
    assert_eq!(
        tool(&tools, "memory_index_status")
            .invoke(&ctx, serde_json::json!({}))
            .await
            .unwrap()["ready"],
        1
    );
    let delete = tool(&tools, "memory_delete");
    delete
        .invoke(&ctx, serde_json::json!({"id":id,"expected_version":2}))
        .await
        .unwrap();
    assert_eq!(
        read.invoke(&ctx, serde_json::json!({"id":id}))
            .await
            .unwrap_err()
            .kind,
        ErrorKind::NotFound
    );
    assert_eq!(
        tool(&tools, "memory_index_status")
            .invoke(&ctx, serde_json::json!({}))
            .await
            .unwrap()["ready"],
        0
    );
}
#[tokio::test]
async fn memory_tools_gate_cancel_deadline_and_scope_injection_have_no_writes() {
    let temp = Temp::new();
    let service = memory(&temp.0);
    let mut ctx = memory_context(&temp.0);
    let tools = MemoryTool::all(service.clone(), MemoryLimits::default()).unwrap();
    let runtime_tools: Vec<Arc<dyn ContextualTool>> = tools
        .iter()
        .cloned()
        .map(|t| t as Arc<dyn ContextualTool>)
        .collect();
    let ex = DurableToolExecutor::new(
        Arc::new(InMemorySessionStore::default()),
        Arc::new(Gate),
        runtime_tools,
    )
    .unwrap();
    let result = ex
        .start(
            &ctx,
            vec![ToolCall::new(
                "deny",
                "memory_write",
                r#"{"category":"x","content":"secret"}"#,
            )],
        )
        .await
        .unwrap();
    assert!(matches!(
        result.completed[0].outcome,
        ToolOutcome::Denied { .. }
    ));
    let write = tool(&tools, "memory_write");
    let arguments = serde_json::json!({"category":"x","content":"secret"});
    ctx.cancel.cancel();
    assert_eq!(
        write
            .invoke(&ctx, arguments.clone())
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Cancelled
    );
    assert_eq!(
        service
            .write(
                workspace_scope(&ctx.workspace),
                "x".into(),
                "secret".into(),
                &ctx.cancel
            )
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Cancelled
    );
    ctx.cancel = Cancellation::default();
    ctx.deadline = Some(tokio::time::Instant::now());
    assert_eq!(
        write
            .invoke(&ctx, arguments.clone())
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Deadline
    );
    ctx.deadline = None;
    ctx.allowed_tools.clear();
    assert!(write.invoke(&ctx, arguments).await.is_err());
    assert!(service
        .list(&workspace_scope(&ctx.workspace), "", 100)
        .unwrap()
        .is_empty());
    assert!(std::fs::read_dir(&temp.0).unwrap().all(|e| e
        .unwrap()
        .path()
        .extension()
        .is_none_or(|ext| ext != "md")));
}

fn invoke_callback_context(session: &str, query: &str) -> AgentCallbackContext<'static> {
    let mut ctx = AgentCallbackContext::new();
    ctx.event = Some(AgentCallbackEvent::BeforeInvoke);
    ctx.inputs = serde_json::json!({"query":query,"conversation_id":session,"result":null});
    ctx
}
fn messages(text: &str) -> Vec<BaseMessage> {
    serde_json::from_value(serde_json::json!([
        {"role":"system","content":"project rule: never delete source"},
        {"role":"user","content":text}
    ]))
    .unwrap()
}
fn set_model_inputs(ctx: &mut AgentCallbackContext<'_>, messages: Vec<BaseMessage>) {
    ctx.event = Some(AgentCallbackEvent::BeforeModelCall);
    ctx.inputs = serde_json::to_value(ModelCallInputs {
        messages: messages
            .into_iter()
            .map(|m| serde_json::to_value(m).unwrap())
            .collect(),
        tools: Some(vec![serde_json::json!({"tool":"kept"})]),
        model_context: None,
        response: None,
    })
    .unwrap();
}
#[tokio::test]
async fn recall_attachment_budget_dedup_rules_and_one_invocation_only() {
    let temp = Temp::new();
    let service = memory(&temp.0);
    let runtime = memory_context(&temp.0);
    service
        .write(
            workspace_scope(&runtime.workspace),
            "lesson".into(),
            "车辆\"\n维修经验".repeat(200),
            &runtime.cancel,
        )
        .await
        .unwrap();
    let callback = MemoryRecallCallback::new(
        service,
        runtime.clone(),
        MemoryLimits {
            max_chars: 700,
            ..MemoryLimits::default()
        },
        -2.0,
    )
    .unwrap();
    let mut ctx = invoke_callback_context("s", "car");
    callback.fire_mut(&mut ctx).await;
    assert!(!ctx.has_force_finish_request());
    let report: RecallReport =
        serde_json::from_value(ctx.extra[RECALL_REPORT_KEY].clone()).unwrap();
    assert!(matches!(report.status, RecallStatus::Ready));
    let attachment = report.attachment.unwrap();
    assert_eq!(attachment.role, "user");
    assert!(attachment.content_str().chars().count() <= 700);
    assert!(attachment.content_str().contains("document_id"));
    assert_eq!(
        attachment.metadata.as_ref().unwrap()["coding_memory_attachment"]["run_id"],
        "r"
    );
    set_model_inputs(&mut ctx, messages("car"));
    callback.fire_mut(&mut ctx).await;
    callback.fire_mut(&mut ctx).await; // Model retry must not multiply attachments.
    let inputs: ModelCallInputs = serde_json::from_value(ctx.inputs.clone()).unwrap();
    assert_eq!(inputs.messages.len(), 3);
    assert_eq!(
        inputs.messages[0]["content"],
        "project rule: never delete source"
    );
    assert_eq!(inputs.messages[2]["content"], "car");
    assert!(inputs.tools.is_some());
    let mut next = invoke_callback_context("s", "different run");
    callback.fire_mut(&mut next).await;
    assert!(next.has_force_finish_request());
    assert!(next.extra.get(RECALL_REPORT_KEY).is_none());
}

struct CaptureModel(Arc<Mutex<Vec<Vec<BaseMessage>>>>);
#[async_trait]
impl BaseModelClient for CaptureModel {
    async fn invoke(
        &self,
        _: &str,
        messages: &[BaseMessage],
        _: Option<&[ToolInfo]>,
    ) -> std::result::Result<AssistantMessage, BaseError> {
        self.0.lock().unwrap().push(messages.to_vec());
        Ok(AssistantMessage::new("done"))
    }
    fn stream(
        &self,
        _: &str,
        messages: &[BaseMessage],
        _: Option<&[ToolInfo]>,
    ) -> std::pin::Pin<
        Box<
            dyn futures::Stream<Item = std::result::Result<AssistantMessageChunk, BaseError>>
                + Send,
        >,
    > {
        self.0.lock().unwrap().push(messages.to_vec());
        let mut chunk = AssistantMessageChunk::empty();
        chunk.content = Some("done".into());
        Box::pin(futures::stream::iter(vec![Ok(chunk)]))
    }
}
#[tokio::test]
async fn ordinary_react_invoke_and_stream_receive_run_local_memory() {
    use openjiuwen_core::single_agent::agent_card::AgentCard;
    for (streaming, cancelled) in [(false, false), (true, false), (false, true), (true, true)] {
        let temp = Temp::new();
        let service = memory(&temp.0);
        let runtime = memory_context(&temp.0);
        service
            .write(
                workspace_scope(&runtime.workspace),
                "lesson".into(),
                "car engine knowledge".into(),
                &runtime.cancel,
            )
            .await
            .unwrap();
        let seen = Arc::new(Mutex::new(vec![]));
        let mut agent = ReActAgent::new(AgentCard::new("a", "a", ""));
        agent.set_llm(Some(Model::with_client(
            Box::new(CaptureModel(seen.clone())),
            ModelClientConfig::new("OpenAI", "fixture", "http://localhost"),
            None,
        )));
        if cancelled {
            runtime.cancel.cancel();
        }
        Arc::new(
            MemoryRecallCallback::new(service, runtime, MemoryLimits::default(), -2.0).unwrap(),
        )
        .install(&mut agent)
        .unwrap();
        let mut session = create_agent_session(Some("s"), Some("a"));
        let result = if streaming {
            agent.react_loop_stream(&mut session, "car").await
        } else {
            agent.react_loop_invoke(&mut session, "car").await
        }
        .unwrap();
        let requests = seen.lock().unwrap();
        if cancelled {
            assert_eq!(result["error"]["kind"], "Cancelled");
            assert!(requests.is_empty());
            continue;
        }
        assert_eq!(result["output"], "done");
        assert_eq!(requests.len(), 1);
        assert_eq!(
            requests[0]
                .iter()
                .filter(|m| m.content_str().contains("car engine knowledge"))
                .count(),
            1
        );
    }
}

struct BlockEmbedding(Arc<tokio::sync::Notify>);
#[async_trait]
impl EmbeddingProvider for BlockEmbedding {
    fn identity(&self) -> EmbeddingIdentity {
        Embedding {
            fail: false,
            model: "fixture",
        }
        .identity()
    }
    async fn embed(&self, _: &[String], _: &Cancellation) -> Result<Vec<Vec<f32>>> {
        self.0.notify_one();
        std::future::pending().await // Deliberately ignores cancellation.
    }
}
#[tokio::test]
async fn cancelled_recall_has_no_attachment_and_cannot_contaminate_next_run() {
    let temp = Temp::new();
    let runtime = memory_context(&temp.0);
    let entered = Arc::new(tokio::sync::Notify::new());
    let blocked = Arc::new(
        CodingMemory::open(&temp.0, Arc::new(BlockEmbedding(entered.clone())), 32).unwrap(),
    );
    let callback =
        MemoryRecallCallback::new(blocked, runtime.clone(), MemoryLimits::default(), -2.0).unwrap();
    let job = tokio::spawn(async move {
        let mut ctx = invoke_callback_context("s", "car");
        callback.fire_mut(&mut ctx).await;
        ctx
    });
    tokio::time::timeout(Duration::from_secs(2), entered.notified())
        .await
        .unwrap();
    runtime.cancel.cancel();
    let ctx = tokio::time::timeout(Duration::from_secs(2), job)
        .await
        .unwrap()
        .unwrap();
    let report: RecallReport =
        serde_json::from_value(ctx.extra[RECALL_REPORT_KEY].clone()).unwrap();
    assert!(matches!(
        report.status,
        RecallStatus::Failed {
            kind: ErrorKind::Cancelled,
            ..
        }
    ));
    assert!(report.attachment.is_none());
    assert!(ctx.has_force_finish_request());
    let mut next_runtime = runtime;
    next_runtime.identity.run_id = "next".into();
    next_runtime.cancel = Cancellation::default();
    let callback =
        MemoryRecallCallback::new(memory(&temp.0), next_runtime, MemoryLimits::default(), -2.0)
            .unwrap();
    let mut next = invoke_callback_context("s", "next query");
    callback.fire_mut(&mut next).await;
    let report: RecallReport =
        serde_json::from_value(next.extra[RECALL_REPORT_KEY].clone()).unwrap();
    assert_eq!(report.identity.run_id, "next");
    assert!(matches!(report.status, RecallStatus::Empty));
    assert!(report.attachment.is_none());
    assert!(!next.has_force_finish_request());
}
#[tokio::test]
async fn recall_failure_timeout_and_wrong_session_are_observable_without_memory() {
    let temp = Temp::new();
    let runtime = memory_context(&temp.0);
    for blocked in [false, true] {
        let provider: Arc<dyn EmbeddingProvider> = if blocked {
            Arc::new(BlockEmbedding(Arc::new(tokio::sync::Notify::new())))
        } else {
            Arc::new(Embedding {
                fail: true,
                model: "fixture",
            })
        };
        let service = Arc::new(CodingMemory::open(&temp.0, provider, 32).unwrap());
        let callback = MemoryRecallCallback::new(
            service,
            runtime.clone(),
            MemoryLimits {
                timeout: Duration::from_millis(10),
                ..MemoryLimits::default()
            },
            -2.0,
        )
        .unwrap();
        let mut ctx = invoke_callback_context("s", "car");
        callback.fire_mut(&mut ctx).await;
        let report: RecallReport =
            serde_json::from_value(ctx.extra[RECALL_REPORT_KEY].clone()).unwrap();
        match report.status {
            RecallStatus::Failed { kind, .. } => assert_eq!(
                kind,
                if blocked {
                    ErrorKind::Deadline
                } else {
                    ErrorKind::Provider
                }
            ),
            _ => panic!("failure must be observable"),
        }
        assert!(report.attachment.is_none());
        assert!(!ctx.has_force_finish_request()); // Optional recall failure doesn't abort a healthy run.
        set_model_inputs(&mut ctx, messages("car"));
        callback.fire_mut(&mut ctx).await;
        assert_eq!(ctx.inputs["messages"].as_array().unwrap().len(), 2);
    }
    let callback =
        MemoryRecallCallback::new(memory(&temp.0), runtime, MemoryLimits::default(), -2.0).unwrap();
    let mut wrong = invoke_callback_context("another-session", "car");
    callback.fire_mut(&mut wrong).await;
    assert!(wrong.has_force_finish_request());
    assert!(!wrong.extra.contains_key(RECALL_REPORT_KEY));
}
#[tokio::test]
async fn concurrent_parent_child_recall_scopes_and_attachments_stay_independent() {
    let temp = Temp::new();
    let service = memory(&temp.0);
    let parent = memory_context(&temp.0);
    let mut child = parent.clone();
    child.identity.session_id = "child-session".into();
    child.identity.run_id = "child-run".into();
    child.identity.agent_id = "child-agent".into();
    child.identity.parent_run_id = Some("r".into());
    child.workspace.worktree_id = Some("child-worktree".into());
    child.cancel = Cancellation::default();
    service
        .write(
            workspace_scope(&parent.workspace),
            "lesson".into(),
            "parent private memory".into(),
            &parent.cancel,
        )
        .await
        .unwrap();
    service
        .write(
            workspace_scope(&child.workspace),
            "lesson".into(),
            "child private memory".into(),
            &child.cancel,
        )
        .await
        .unwrap();
    let parent_callback =
        MemoryRecallCallback::new(service.clone(), parent, MemoryLimits::default(), -2.0).unwrap();
    let child_callback =
        MemoryRecallCallback::new(service, child, MemoryLimits::default(), -2.0).unwrap();
    let mut parent_ctx = invoke_callback_context("s", "query");
    let mut child_ctx = invoke_callback_context("child-session", "query");
    tokio::join!(
        parent_callback.fire_mut(&mut parent_ctx),
        child_callback.fire_mut(&mut child_ctx)
    );
    let p: RecallReport =
        serde_json::from_value(parent_ctx.extra[RECALL_REPORT_KEY].clone()).unwrap();
    let c: RecallReport =
        serde_json::from_value(child_ctx.extra[RECALL_REPORT_KEY].clone()).unwrap();
    assert!(p
        .attachment
        .unwrap()
        .content_str()
        .contains("parent private memory"));
    assert!(!parent_ctx.extra[RECALL_REPORT_KEY]
        .to_string()
        .contains("child private memory"));
    assert!(c
        .attachment
        .unwrap()
        .content_str()
        .contains("child private memory"));
    assert!(!child_ctx.extra[RECALL_REPORT_KEY]
        .to_string()
        .contains("parent private memory"));
    // A copied context report cannot be applied by a callback from another run.
    child_ctx.extra = parent_ctx.extra.clone();
    set_model_inputs(&mut child_ctx, messages("query"));
    child_callback.fire_mut(&mut child_ctx).await;
    assert!(child_ctx.has_force_finish_request());
}

#[tokio::test]
async fn deleted_or_edited_memory_is_removed_before_next_model_call() {
    for variant in 0..4 {
        let temp = Temp::new();
        let service = memory(&temp.0);
        let runtime = memory_context(&temp.0);
        let scope = workspace_scope(&runtime.workspace);
        let doc = service
            .write(
                scope.clone(),
                "lesson".into(),
                "old car memory".into(),
                &runtime.cancel,
            )
            .await
            .unwrap();
        let callback =
            MemoryRecallCallback::new(service.clone(), runtime, MemoryLimits::default(), -2.0)
                .unwrap();
        let mut ctx = invoke_callback_context("s", "car");
        callback.fire_mut(&mut ctx).await;
        set_model_inputs(&mut ctx, messages("car"));
        callback.fire_mut(&mut ctx).await;
        assert_eq!(ctx.inputs["messages"].as_array().unwrap().len(), 3);
        if variant == 2 {
            std::fs::write(temp.0.join(format!("{}-1.md", doc.id)), "external edit").unwrap();
        } else if variant == 3 {
            std::fs::remove_file(temp.0.join(format!("{}-1.md", doc.id))).unwrap();
        } else if variant == 1 {
            service.delete(&scope, &doc.id, 1).unwrap();
        } else {
            service
                .edit(
                    &scope,
                    &doc.id,
                    1,
                    "new memory".into(),
                    &Cancellation::default(),
                )
                .await
                .unwrap();
        }
        callback.fire_mut(&mut ctx).await;
        assert_eq!(ctx.inputs["messages"].as_array().unwrap().len(), 2);
        let report: RecallReport =
            serde_json::from_value(ctx.extra[RECALL_REPORT_KEY].clone()).unwrap();
        assert!(matches!(report.status, RecallStatus::Stale));
        assert!(report.attachment.is_none());
    }
}

#[tokio::test]
async fn memory_write_batch_approval_restart_never_repeats_first_write() {
    let temp = Temp::new();
    let service = memory(&temp.0);
    let ctx = memory_context(&temp.0);
    let tools = MemoryTool::all(service.clone(), MemoryLimits::default()).unwrap();
    let build = || {
        DurableToolExecutor::new(
            Arc::new(SqliteSessionStore::open(temp.0.join("runs.sqlite")).unwrap()),
            Arc::new(Gate),
            tools
                .iter()
                .cloned()
                .map(|t| t as Arc<dyn ContextualTool>)
                .collect(),
        )
        .unwrap()
    };
    let ex = build();
    let waiting = ex
        .start(
            &ctx,
            vec![
                ToolCall::new(
                    "first",
                    "memory_write",
                    r#"{"category":"lesson","content":"first memory"}"#,
                ),
                ToolCall::new(
                    "pause",
                    "memory_write",
                    r#"{"category":"lesson","content":"second memory"}"#,
                ),
            ],
        )
        .await
        .unwrap();
    assert_eq!(waiting.state, RunState::WaitingInput);
    assert_eq!(
        service
            .list(&workspace_scope(&ctx.workspace), "", 100)
            .unwrap()
            .len(),
        1
    );
    drop(ex);
    let ex = build();
    let interrupt = waiting.pending.unwrap().id;
    let done = ex
        .resume(&ctx, &interrupt, "approve-memory", true)
        .await
        .unwrap();
    assert_eq!(done.state, RunState::Completed);
    assert_eq!(done.completed.len(), 2);
    assert_eq!(
        service
            .list(&workspace_scope(&ctx.workspace), "", 100)
            .unwrap()
            .len(),
        2
    );
    ex.resume(&ctx, &interrupt, "approve-memory", true)
        .await
        .unwrap();
    assert_eq!(
        service
            .list(&workspace_scope(&ctx.workspace), "", 100)
            .unwrap()
            .len(),
        2
    );
}
