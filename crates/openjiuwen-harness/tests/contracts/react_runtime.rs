use super::*;
use openjiuwen_core::{
    foundation::{
        llm::{
            message::{AssistantMessage, BaseMessage},
            model::Model,
            model_request_config::ModelClientConfig,
        },
        tool::tool_info::ToolInfo,
    },
    single_agent::{agent_card::AgentCard, react_agent::ReActAgent},
};
use openjiuwen_harness::{
    factory::ReactHarnessFactory,
    rails::MemoryRecallRailFactory,
    testing::ScriptedModel,
    tools::memory::{MemoryLimits, MemoryTool},
    HarnessBindOptions, HarnessBuilder,
};

fn factory(script: ScriptedModel) -> Arc<dyn ReactAgentFactory> {
    Arc::new(move |ctx: &ToolExecutionContext| {
        let mut agent = ReActAgent::new(AgentCard::new(&ctx.identity.agent_id, "test", ""));
        agent.set_llm(Some(Model::with_client(
            Box::new(script.clone()),
            ModelClientConfig::new("OpenAI", "fixture", "http://localhost"),
            None,
        )));
        Ok(agent)
    })
}
fn assembly(
    store: Arc<dyn SessionStore>,
    script: ScriptedModel,
    count: Arc<AtomicUsize>,
    streaming: bool,
) -> ReactHarnessFactory {
    let tool = Arc::new(Writer(count));
    HarnessBuilder::new(
        store,
        factory(script),
        Arc::new(Gate),
        ReactRuntimeConfig {
            streaming,
            ..Default::default()
        },
    )
    .tool(
        tool,
        ToolInfo::new("write", "write", serde_json::json!({"type":"object"})),
    )
    .unwrap()
    .build()
    .unwrap()
}
#[tokio::test]
async fn full_react_sqlite_restart_approval_and_stream_parity() {
    let mut histories = vec![];
    for streaming in [false, true] {
        let temp = Temp::new();
        let ctx = context(&temp.0);
        let path = temp.0.join("runtime.db");
        let script = ScriptedModel::new(vec![
            AssistantMessage::with_tool_calls(
                "writing",
                vec![
                    ToolCall::new("first", "write", r#"{"text":"first"}"#),
                    ToolCall::new("pause", "write", r#"{"text":"second"}"#),
                ],
            ),
            AssistantMessage::new("done"),
        ]);
        let count = Arc::new(AtomicUsize::new(0));
        let a = assembly(
            Arc::new(SqliteSessionStore::open(&path).unwrap()),
            script.clone(),
            count.clone(),
            streaming,
        );
        let runtime = a
            .bind_runtime(ctx.clone(), HarnessBindOptions::default())
            .unwrap();
        let pending = runtime
            .start(ctx.identity.clone(), "task".into())
            .await
            .unwrap();
        assert_eq!(pending.state, RunState::WaitingInput);
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert_eq!(pending.messages.len(), 2);
        let interrupt = pending.pending.unwrap().id;
        drop(runtime);
        drop(a);
        let a = assembly(
            Arc::new(SqliteSessionStore::open(&path).unwrap()),
            script.clone(),
            count.clone(),
            streaming,
        );
        let runtime = a
            .bind_runtime(ctx.clone(), HarnessBindOptions::default())
            .unwrap();
        runtime
            .input(&ctx.identity, "steer", "keep tests".into())
            .await
            .unwrap();
        runtime
            .input(&ctx.identity, "steer", "keep tests".into())
            .await
            .unwrap();
        assert!(runtime
            .input(&ctx.identity, "steer", "changed".into())
            .await
            .is_err());
        let done = runtime
            .resume(&ctx.identity, &interrupt, "approve", true)
            .await
            .unwrap();
        assert_eq!(done.state, RunState::Completed, "{:?}", done.react);
        assert_eq!(count.load(Ordering::SeqCst), 2);
        assert_eq!(script.requests.lock().unwrap().len(), 2);
        assert_eq!(done.messages.iter().filter(|m| m.role == "tool").count(), 2);
        assert_eq!(
            done.messages
                .iter()
                .filter(|m| m.content == "keep tests")
                .count(),
            1
        );
        assert_eq!(
            runtime
                .resume(&ctx.identity, &interrupt, "approve", true)
                .await
                .unwrap()
                .revision,
            done.revision
        );
        let events = runtime.stream(&ctx.identity, 0).await.unwrap();
        let deltas: String = events
            .iter()
            .filter(|e| e.kind == "model_delta")
            .filter_map(|e| e.payload["text"].as_str())
            .collect();
        if streaming {
            assert!(deltas.contains("done"), "durable stream text: {deltas}");
            let reopened = SqliteSessionStore::open(&path).unwrap();
            let restored = reopened.load_run(&ctx.identity).unwrap().unwrap();
            assert_eq!(
                restored
                    .outbox
                    .iter()
                    .filter(|e| e.kind == "model_delta")
                    .count(),
                events.iter().filter(|e| e.kind == "model_delta").count()
            );
        } else {
            assert!(deltas.is_empty());
        }
        assert!(events.iter().any(|e| e.kind == "tool_started"));
        assert!(events.iter().any(|e| e.kind == "tool_finished"));
        assert!(runtime
            .stream(&ctx.identity, done.revision)
            .await
            .unwrap()
            .is_empty());
        histories.push(
            done.messages
                .into_iter()
                .map(|mut message| {
                    message.metadata = None;
                    message
                })
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(histories[0], histories[1]);
}
#[tokio::test]
async fn complete_request_compaction_preserves_pairs_and_state_and_continues() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let count = Arc::new(AtomicUsize::new(0));
    let script = ScriptedModel::new(vec![
        AssistantMessage::with_tool_calls(
            "x",
            vec![ToolCall::new(
                "one",
                "write",
                &serde_json::json!({"text":"a".repeat(2000)}).to_string(),
            )],
        ),
        AssistantMessage::with_tool_calls(
            "x",
            vec![ToolCall::new(
                "two",
                "write",
                &serde_json::json!({"text":"b".repeat(1500)}).to_string(),
            )],
        ),
        AssistantMessage::new("done"),
    ]);
    struct State;
    impl ContextStateProvider for State {
        fn snapshot(&self, _: &RunIdentity) -> Result<std::collections::HashMap<String, Value>> {
            Ok(std::collections::HashMap::from([
                ("rules".into(), "never delete".into()),
                ("todo".into(), serde_json::json!(["test"])),
            ]))
        }
    }
    let mut a = assembly(
        Arc::new(InMemorySessionStore::default()),
        script.clone(),
        count.clone(),
        false,
    );
    // Two older exchanges exceed budget; latest exchange and state fit.
    a.config.budget.context_tokens = 7000;
    a.config.budget.output_tokens = 128;
    a.state_provider = Some(Arc::new(State));
    let done = a
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap()
        .start(ctx.identity.clone(), "task".into())
        .await
        .unwrap();
    assert_eq!(done.state, RunState::Completed, "{:?}", done.react);
    for (messages, tools) in script.requests.lock().unwrap().iter() {
        assert!(a.config.budget.measure(messages, tools, "") <= 7000);
        assert!(messages
            .iter()
            .any(|m| m.content_str().contains("never delete")));
        for m in messages.iter().filter(|m| m.role == "tool") {
            assert!(messages.iter().any(|a| a
                .tool_calls
                .as_ref()
                .is_some_and(|calls| calls.iter().any(|c| c.id == m.tool_call_id))));
        }
    }
    assert_eq!(count.load(Ordering::SeqCst), 2);
    let archives = done.compression["archives"]
        .as_object()
        .expect("oversized results must be archived before fitting the request");
    assert!(!archives.is_empty());
    let archived = serde_json::to_string(archives).unwrap();
    assert!(archived.contains(&"a".repeat(2000)));
    assert!(archived.contains(&"b".repeat(1500)));
}
#[tokio::test]
async fn oversized_schema_fails_before_provider() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let script = ScriptedModel::new(vec![AssistantMessage::new("done")]);
    let mut a = assembly(
        Arc::new(InMemorySessionStore::default()),
        script.clone(),
        Arc::new(AtomicUsize::new(0)),
        false,
    );
    a.schemas_mut()[0].description = "schema".repeat(1000);
    a.config.budget.context_tokens = 1000;
    a.config.budget.output_tokens = 100;
    let done = a
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap()
        .start(ctx.identity, "task".into())
        .await
        .unwrap();
    assert_eq!(done.state, RunState::Failed);
    assert!(script.requests.lock().unwrap().is_empty());
}
#[tokio::test]
async fn model_cancellation_waits_and_session_fences_other_worker() {
    use openjiuwen_core::{
        common::exception::BaseError,
        foundation::llm::{chunk::AssistantMessageChunk, client::BaseModelClient},
    };
    struct Pending(Arc<tokio::sync::Notify>);
    #[async_trait]
    impl BaseModelClient for Pending {
        async fn invoke(
            &self,
            _: &str,
            _: &[BaseMessage],
            _: Option<&[ToolInfo]>,
        ) -> std::result::Result<AssistantMessage, BaseError> {
            self.0.notify_one();
            std::future::pending().await
        }
        fn stream(
            &self,
            _: &str,
            _: &[BaseMessage],
            _: Option<&[ToolInfo]>,
        ) -> std::pin::Pin<
            Box<
                dyn futures::Stream<Item = std::result::Result<AssistantMessageChunk, BaseError>>
                    + Send,
            >,
        > {
            Box::pin(futures::stream::pending())
        }
    }
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let notify = Arc::new(tokio::sync::Notify::new());
    let mut a = assembly(
        Arc::new(InMemorySessionStore::default()),
        ScriptedModel::new(vec![]),
        Arc::new(AtomicUsize::new(0)),
        false,
    );
    let n = notify.clone();
    a.agent_factory = Arc::new(move |ctx: &ToolExecutionContext| {
        let mut agent = ReActAgent::new(AgentCard::new(&ctx.identity.agent_id, "test", ""));
        agent.set_llm(Some(Model::with_client(
            Box::new(Pending(n.clone())),
            ModelClientConfig::new("OpenAI", "fixture", "http://localhost"),
            None,
        )));
        Ok(agent)
    });
    let runtime = a
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap();
    let r = runtime.clone();
    let id = ctx.identity.clone();
    let task = tokio::spawn(async move { r.start(id, "task".into()).await });
    notify.notified().await;
    let other = a
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap();
    assert!(other
        .start(ctx.identity.clone(), "compete".into())
        .await
        .is_err());
    runtime
        .input(&ctx.identity, "live-input", "queued".into())
        .await
        .unwrap();
    tokio::time::timeout(
        std::time::Duration::from_secs(1),
        runtime.cancel(&ctx.identity),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(task.await.unwrap().unwrap().state, RunState::Cancelled);
    let saved = runtime.snapshot(&ctx.identity).await.unwrap();
    assert_eq!(saved.react.unwrap().input_requests.len(), 1);
}

#[tokio::test]
async fn production_child_factory_resumes_gate_shares_budget_and_publishes_answer() {
    use std::time::Duration;
    struct Resources;
    #[async_trait]
    impl ChildResources for Resources {
        async fn retain(&self, _: &ChildSnapshot) -> Result<()> {
            Ok(())
        }
        async fn release(&self, _: &ChildSnapshot) -> Result<()> {
            Ok(())
        }
    }
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let count = Arc::new(AtomicUsize::new(0));
    let registry = Arc::new(SubagentRegistry::open(temp.0.join("children.db"), 1, 3).unwrap());
    let budget = ModelCallBudget::open(registry.clone(), ctx.identity.clone(), 3).unwrap();
    let script = ScriptedModel::new(vec![
        AssistantMessage::with_tool_calls("", vec![ToolCall::new("pause", "write", "{}")]),
        AssistantMessage::new("child answer"),
        AssistantMessage::new("parent answer"),
    ]);
    let a = assembly(
        Arc::new(SqliteSessionStore::open(temp.0.join("sessions.db")).unwrap()),
        script,
        count.clone(),
        false,
    );
    let scheduler = SubagentScheduler::new(
        registry.clone(),
        Arc::new(a.clone()),
        Arc::new(Resources),
        budget.clone(),
    )
    .unwrap();
    scheduler
        .spawn(&ctx, child(&ctx, "child"), "child task".into())
        .await
        .unwrap();
    let paused = scheduler
        .wait(&ctx.identity, "child", Duration::from_secs(2))
        .await
        .unwrap();
    assert_eq!(paused.state, RunState::WaitingInput);
    assert_eq!(count.load(Ordering::SeqCst), 0);
    let done = scheduler
        .resume(
            &ctx.identity,
            "child",
            &paused.pending.unwrap().id,
            "yes",
            true,
        )
        .await
        .unwrap();
    assert_eq!(done.state, RunState::Completed);
    assert_eq!(done.result, Some("child answer".into()));
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert_eq!(
        registry.take_result(&ctx.identity, "child").unwrap(),
        Some("child answer".into())
    );
    assert_eq!(registry.take_result(&ctx.identity, "child").unwrap(), None);
    let parent = a
        .bind_runtime(
            ctx.clone(),
            HarnessBindOptions::default().with_model_budget(budget.clone()),
        )
        .unwrap()
        .start(ctx.identity.clone(), "parent".into())
        .await
        .unwrap();
    assert_eq!(parent.state, RunState::Completed);
    assert!(budget.charge(&ctx.identity, "over-limit", 1).is_err());
    scheduler.finish_parent(&ctx.identity).await.unwrap();
}

#[tokio::test]
async fn durable_tool_drop_requires_reconciliation_and_never_replays_effect() {
    struct Block {
        count: Arc<AtomicUsize>,
        started: Arc<tokio::sync::Notify>,
    }
    #[async_trait]
    impl ContextualTool for Block {
        fn name(&self) -> &str {
            "write"
        }
        async fn invoke(&self, _: &ToolExecutionContext, _: Value) -> Result<Value> {
            self.count.fetch_add(1, Ordering::SeqCst);
            self.started.notify_one();
            std::future::pending().await
        }
    }
    let temp = Temp::new();
    let mut ctx = context(&temp.0);
    let count = Arc::new(AtomicUsize::new(0));
    let started = Arc::new(tokio::sync::Notify::new());
    let script = ScriptedModel::new(vec![
        AssistantMessage::with_tool_calls("", vec![ToolCall::new("one", "write", "{}")]),
        AssistantMessage::new("reconciled"),
    ]);
    let mut a = assembly(
        Arc::new(SqliteSessionStore::open(temp.0.join("sessions.db")).unwrap()),
        script.clone(),
        count.clone(),
        false,
    );
    a.replace_tools(vec![Arc::new(Block {
        count: count.clone(),
        started: started.clone(),
    })])
    .unwrap();
    let runtime = a
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap();
    let r = runtime.clone();
    let id = ctx.identity.clone();
    let task = tokio::spawn(async move { r.start(id, "task".into()).await });
    started.notified().await;
    runtime
        .input(&ctx.identity, "during-tool", "new constraint".into())
        .await
        .unwrap();
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    drop(runtime);
    ctx.cancel = Cancellation::default();
    let runtime = a
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap();
    let uncertain = runtime.continue_run().await.unwrap();
    assert_eq!(uncertain.state, RunState::RecoveryRequired);
    runtime
        .resolve_recovery(RecoveryRequest {
            request_id: "verified".into(),
            expected_revision: uncertain.revision,
            call_id: "one".into(),
            evidence_reference: "host-stopped-and-checked".into(),
            resolution: RecoveryResolution::VerifiedSuccess(Value::Null),
        })
        .unwrap();
    let done = runtime.continue_run().await.unwrap();
    assert_eq!(done.state, RunState::Completed);
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert_eq!(script.requests.lock().unwrap().len(), 2);
    assert!(done.messages.iter().any(|m| m.content == "new constraint"));
}

#[tokio::test]
#[ignore = "requires JIUWEN_MODEL_API_KEY, JIUWEN_MODEL_URL, JIUWEN_MODEL_NAME and network"]
async fn live_native_model_runtime_smoke() {
    use openjiuwen_core::single_agent::react_agent_config::ReActAgentConfig;
    let key = std::env::var("JIUWEN_MODEL_API_KEY").expect("JIUWEN_MODEL_API_KEY");
    let url = std::env::var("JIUWEN_MODEL_URL").expect("JIUWEN_MODEL_URL");
    let name = std::env::var("JIUWEN_MODEL_NAME").expect("JIUWEN_MODEL_NAME");
    for streaming in [false, true] {
        let temp = Temp::new();
        let mut ctx = context(&temp.0);
        ctx.deadline = Some(tokio::time::Instant::now() + std::time::Duration::from_secs(90));
        let count = Arc::new(AtomicUsize::new(0));
        let mut a = assembly(
            Arc::new(InMemorySessionStore::default()),
            ScriptedModel::new(vec![]),
            count.clone(),
            streaming,
        );
        let (key, url, name) = (key.clone(), url.clone(), name.clone());
        a.agent_factory = Arc::new(move |ctx: &ToolExecutionContext| {
            let config = ReActAgentConfig {
                model_name: name.clone(),
                model_client_config: Some(ModelClientConfig::new("OpenAI", &key, &url)),
                ..Default::default()
            };
            Ok(ReActAgent::with_config(
                AgentCard::new(&ctx.identity.agent_id, "smoke", ""),
                config,
            ))
        });
        a.schemas_mut()[0].parameters = serde_json::json!({"type":"object","properties":{"text":{"type":"string"}},"required":["text"]});
        let done=a.bind_runtime(ctx.clone(),HarnessBindOptions::default()).unwrap().start(ctx.identity,"Call the write tool exactly once with text smoke-ok. After its result, answer smoke-ok. This writes only a temporary test file.".into()).await.unwrap();
        assert_eq!(done.state, RunState::Completed);
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert_eq!(
            std::fs::read_to_string(temp.0.join("result")).unwrap(),
            "smoke-ok"
        );
        eprintln!("live native model: streaming={streaming}, iterations={}, messages={}, usage_present={}",done.react.unwrap().iteration,done.messages.len(),done.messages.iter().any(|m|m.metadata.as_ref().is_some_and(|v|v.get("usage").is_some())));
    }
}

#[tokio::test]
async fn incomplete_model_responses_continue_without_executing_partial_tools() {
    for streaming in [false, true] {
        let temp = Temp::new();
        let ctx = context(&temp.0);
        let count = Arc::new(AtomicUsize::new(0));
        let mut truncated = AssistantMessage::with_tool_calls(
            "partial",
            vec![ToolCall::new("partial", "write", "{}")],
        );
        truncated.finish_reason = Some("length".into());
        let script = ScriptedModel::new(vec![
            AssistantMessage::with_tool_calls("", vec![ToolCall::new("first", "write", "{}")]),
            AssistantMessage::new(""),
            truncated,
            AssistantMessage::with_tool_calls("", vec![ToolCall::new("second", "write", "{}")]),
            AssistantMessage::new("done"),
        ]);
        let a = assembly(
            Arc::new(InMemorySessionStore::default()),
            script,
            count.clone(),
            streaming,
        );
        let done = a
            .bind_runtime(ctx.clone(), HarnessBindOptions::default())
            .unwrap()
            .start(ctx.identity, "task".into())
            .await
            .unwrap();
        assert_eq!(done.state, RunState::Completed);
        assert_eq!(count.load(Ordering::SeqCst), 2);
        assert_eq!(done.react.unwrap().output, Some(serde_json::json!("done")));
        assert_eq!(
            done.outbox
                .iter()
                .filter(|event| event.kind == "model_retry_queued")
                .count(),
            2
        );
    }
}

#[tokio::test]
async fn incomplete_model_responses_never_complete_when_empty_retries_exhaust() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let count = Arc::new(AtomicUsize::new(0));
    let a = assembly(
        Arc::new(InMemorySessionStore::default()),
        ScriptedModel::new(vec![AssistantMessage::new(""); 3]),
        count.clone(),
        false,
    );
    let done = a
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap()
        .start(ctx.identity, "task".into())
        .await
        .unwrap();
    assert_eq!(done.state, RunState::Failed);
    assert_eq!(count.load(Ordering::SeqCst), 0);
    assert!(done
        .react
        .unwrap()
        .output
        .unwrap()
        .to_string()
        .contains("empty response"));
}

#[tokio::test]
async fn incomplete_model_responses_obey_product_completion_feedback() {
    struct State(AtomicUsize);
    impl ContextStateProvider for State {
        fn snapshot(&self, _: &RunIdentity) -> Result<std::collections::HashMap<String, Value>> {
            Ok(Default::default())
        }
        fn completion_feedback(&self, _: &RunIdentity) -> Result<Option<String>> {
            Ok((self.0.fetch_add(1, Ordering::SeqCst) == 0)
                .then(|| "Implementation milestone remains unfinished".into()))
        }
    }
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let count = Arc::new(AtomicUsize::new(0));
    let mut a = assembly(
        Arc::new(InMemorySessionStore::default()),
        ScriptedModel::new(vec![
            AssistantMessage::new("Here is the design"),
            AssistantMessage::with_tool_calls(
                "",
                vec![ToolCall::new("implementation", "write", "{}")],
            ),
            AssistantMessage::new("Implementation checked"),
        ]),
        count.clone(),
        false,
    );
    a.state_provider = Some(Arc::new(State(AtomicUsize::new(0))));
    let done = a
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap()
        .start(ctx.identity, "task".into())
        .await
        .unwrap();
    assert_eq!(done.state, RunState::Completed);
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert!(!done
        .messages
        .iter()
        .any(|m| m.content_str() == "Here is the design"));
}

#[tokio::test]
async fn invalid_model_tool_batches_repair_without_executing_or_repeating_tools() {
    for streaming in [false, true] {
        for invalid in [
            vec![ToolCall::new("bad", "write", "{\"text\":\"truncated")],
            vec![ToolCall::new("bad", "write", "[]")],
            vec![ToolCall::new("", "write", "{}")],
            vec![ToolCall::new("bad", "", "{}")],
            vec![
                ToolCall::new("duplicate", "write", "{}"),
                ToolCall::new("duplicate", "write", "{}"),
            ],
        ] {
            let temp = Temp::new();
            let ctx = context(&temp.0);
            let count = Arc::new(AtomicUsize::new(0));
            let script = ScriptedModel::new(vec![
                AssistantMessage::with_tool_calls(
                    "",
                    vec![ToolCall::new("completed", "write", "{}")],
                ),
                AssistantMessage::with_tool_calls("", invalid),
                AssistantMessage::with_tool_calls(
                    "",
                    vec![ToolCall::new("repaired", "write", "{}")],
                ),
                AssistantMessage::new("done"),
            ]);
            let a = assembly(
                Arc::new(InMemorySessionStore::default()),
                script,
                count.clone(),
                streaming,
            );
            let done = a
                .bind_runtime(ctx.clone(), HarnessBindOptions::default())
                .unwrap()
                .start(ctx.identity, "task".into())
                .await
                .unwrap();
            assert_eq!(done.state, RunState::Completed);
            assert_eq!(count.load(Ordering::SeqCst), 2);
            assert!(done
                .outbox
                .iter()
                .any(|event| event.kind == "model_retry_queued"));
            assert!(done.messages.iter().any(|m| m.role == "system"
                && m.content.to_string().contains("rejected before execution")));
            assert!(!serde_json::to_string(&done).unwrap().contains("truncated"));
        }
    }
}

#[tokio::test]
async fn invalid_model_tool_batches_stop_after_bounded_repair_attempts() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let count = Arc::new(AtomicUsize::new(0));
    let invalid = AssistantMessage::with_tool_calls("", vec![ToolCall::new("bad", "write", "{")]);
    let a = assembly(
        Arc::new(InMemorySessionStore::default()),
        ScriptedModel::new(vec![invalid.clone(), invalid.clone(), invalid]),
        count.clone(),
        false,
    );
    let done = a
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap()
        .start(ctx.identity, "task".into())
        .await
        .unwrap();
    assert_eq!(done.state, RunState::Failed);
    assert_eq!(count.load(Ordering::SeqCst), 0);
    assert!(done
        .react
        .unwrap()
        .output
        .unwrap()
        .to_string()
        .contains("repair retries exhausted"));
    assert_eq!(
        done.outbox
            .iter()
            .filter(|event| event.kind == "model_retry_queued")
            .count(),
        2
    );
}

#[tokio::test]
async fn model_transient_retry_does_not_reexecute_completed_tools() {
    use openjiuwen_core::{
        common::exception::{build_error_with_params, BaseError, StatusCode},
        foundation::llm::{chunk::AssistantMessageChunk, client::BaseModelClient},
    };
    #[derive(Clone)]
    struct Retry(Arc<AtomicUsize>);
    impl Retry {
        fn response(&self) -> std::result::Result<AssistantMessage, BaseError> {
            match self.0.fetch_add(1, Ordering::SeqCst) {
                0 => Ok(AssistantMessage::with_tool_calls(
                    "",
                    vec![ToolCall::new("first", "write", "{}")],
                )),
                1 => Err(build_error_with_params(
                    StatusCode::ModelCallFailed,
                    "do not persist sensitive provider body",
                    std::collections::HashMap::from([("retriable".into(), true.into())]),
                )),
                _ => Ok(AssistantMessage::new("done")),
            }
        }
    }
    #[async_trait]
    impl BaseModelClient for Retry {
        async fn invoke(
            &self,
            _: &str,
            _: &[BaseMessage],
            _: Option<&[ToolInfo]>,
        ) -> std::result::Result<AssistantMessage, BaseError> {
            self.response()
        }
        fn stream(
            &self,
            _: &str,
            _: &[BaseMessage],
            _: Option<&[ToolInfo]>,
        ) -> std::pin::Pin<
            Box<
                dyn futures::Stream<Item = std::result::Result<AssistantMessageChunk, BaseError>>
                    + Send,
            >,
        > {
            Box::pin(futures::stream::iter(vec![self.response().map(|m| {
                let mut c = AssistantMessageChunk::empty();
                c.content = Some(m.content_str());
                c.tool_calls = m.tool_calls;
                c
            })]))
        }
    }
    for streaming in [false, true] {
        let temp = Temp::new();
        let ctx = context(&temp.0);
        let count = Arc::new(AtomicUsize::new(0));
        let attempts = Arc::new(AtomicUsize::new(0));
        let mut a = assembly(
            Arc::new(InMemorySessionStore::default()),
            ScriptedModel::new(vec![]),
            count.clone(),
            streaming,
        );
        let n = attempts.clone();
        a.agent_factory = Arc::new(move |ctx: &ToolExecutionContext| {
            let mut agent = ReActAgent::new(AgentCard::new(&ctx.identity.agent_id, "retry", ""));
            agent.set_llm(Some(Model::with_client(
                Box::new(Retry(n.clone())),
                ModelClientConfig::new("OpenAI", "fixture", "http://localhost"),
                None,
            )));
            Ok(agent)
        });
        let done = a
            .bind_runtime(ctx.clone(), HarnessBindOptions::default())
            .unwrap()
            .start(ctx.identity, "task".into())
            .await
            .unwrap();
        assert_eq!(done.state, RunState::Completed);
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert_eq!(attempts.load(Ordering::SeqCst), 3);
        assert!(done.outbox.iter().any(|e| e.kind == "model_retry_queued"));
        assert!(!serde_json::to_string(&done)
            .unwrap()
            .contains("sensitive provider body"));
    }
}

#[tokio::test]
async fn full_runtime_result_commit_failure_requires_host_verification() {
    let temp = Temp::new();
    let mut ctx = context(&temp.0);
    let count = Arc::new(AtomicUsize::new(0));
    let script = ScriptedModel::new(vec![
        AssistantMessage::with_tool_calls("", vec![ToolCall::new("effect", "write", "{}")]),
        AssistantMessage::new("done"),
    ]);
    let base = Arc::new(SqliteSessionStore::open(temp.0.join("fault.db")).unwrap());
    let store = Arc::new(openjiuwen_harness::testing::FaultInjectingStore::new(
        base,
        "tool_finished",
    ));
    let a = assembly(store, script.clone(), count.clone(), false);
    let runtime = a
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap();
    assert_eq!(
        runtime
            .start(ctx.identity.clone(), "task".into())
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Storage
    );
    assert_eq!(count.load(Ordering::SeqCst), 1);
    let snapshot = runtime.snapshot(&ctx.identity).await.unwrap();
    assert!(snapshot.in_flight.is_some());
    assert!(!snapshot.outbox.iter().any(|e| e.kind == "completed"));
    drop(runtime);
    ctx.cancel = Cancellation::default();
    let runtime = a
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap();
    let uncertain = runtime.continue_run().await.unwrap();
    assert_eq!(uncertain.state, RunState::RecoveryRequired);
    runtime
        .resolve_recovery(RecoveryRequest {
            request_id: "verify".into(),
            expected_revision: uncertain.revision,
            call_id: "effect".into(),
            evidence_reference: "verified-temp-file".into(),
            resolution: RecoveryResolution::VerifiedSuccess(Value::Null),
        })
        .unwrap();
    let done = runtime.continue_run().await.unwrap();
    assert_eq!(done.state, RunState::Completed);
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert_eq!(script.requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn production_assembly_registers_memory_tools_and_recall_with_token_budget() {
    let temp = Temp::new();
    let mut ctx = context(&temp.0);
    ctx.allowed_tools.insert("memory_write".into());
    let memory = Arc::new(
        CodingMemory::open(
            temp.0.join("mem"),
            Arc::new(Embedding {
                fail: false,
                model: "fixture",
            }),
            32,
        )
        .unwrap(),
    );
    memory
        .write(
            openjiuwen_harness::tools::memory::workspace_scope(&ctx.workspace),
            "fact".into(),
            "rust memory knowledge".into(),
            &ctx.cancel,
        )
        .await
        .unwrap();
    let script = ScriptedModel::new(vec![
        AssistantMessage::with_tool_calls(
            "",
            vec![ToolCall::new(
                "memory-write",
                "memory_write",
                r#"{"category":"fact","content":"new rust fact"}"#,
            )],
        ),
        AssistantMessage::new("done"),
    ]);
    let mut builder = HarnessBuilder::new(
        Arc::new(InMemorySessionStore::default()),
        factory(script.clone()),
        Arc::new(Gate),
        ReactRuntimeConfig::default(),
    )
    .rail(Arc::new(MemoryRecallRailFactory::new(
        memory.clone(),
        MemoryLimits::default(),
        0.0,
    )));
    for tool in MemoryTool::all(memory.clone(), MemoryLimits::default()).unwrap() {
        builder = builder.tool(tool.clone(), tool.card().tool_info()).unwrap();
    }
    let a = builder.build().unwrap();
    let done = a
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap()
        .start(ctx.identity, "rust".into())
        .await
        .unwrap();
    assert_eq!(done.state, RunState::Completed, "{:?}", done.react);
    let requests = script.requests.lock().unwrap();
    assert!(requests[0].1.iter().any(|t| t.name == "memory_write"));
    assert!(!requests[0].1.iter().any(|t| t.name == "memory_delete"));
    assert!(requests[0]
        .0
        .iter()
        .any(|m| m.content_str().contains("rust memory knowledge")));
    assert_eq!(
        memory
            .list(
                &openjiuwen_harness::tools::memory::workspace_scope(&ctx.workspace),
                "",
                10
            )
            .unwrap()
            .len(),
        2
    );
    for (messages, tools) in requests.iter() {
        assert!(
            a.config.budget.measure(messages, tools, "") <= a.config.budget.context_tokens as u64
        );
    }
}

#[tokio::test]
async fn sequential_runs_keep_history_and_previous_outbox_across_restart() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let path = temp.0.join("history.db");
    let script = ScriptedModel::new(vec![
        AssistantMessage::new("first answer"),
        AssistantMessage::new("second answer"),
    ]);
    let a = assembly(
        Arc::new(SqliteSessionStore::open(&path).unwrap()),
        script.clone(),
        Arc::new(AtomicUsize::new(0)),
        false,
    );
    let first = a
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap();
    let done1 = first
        .start(ctx.identity.clone(), "first question".into())
        .await
        .unwrap();
    let mut next = ctx.clone();
    next.identity.run_id = "next-run".into();
    let second = a
        .bind_runtime(next.clone(), HarnessBindOptions::default())
        .unwrap();
    let done2 = second
        .start(next.identity.clone(), "second question".into())
        .await
        .unwrap();
    assert_eq!(done2.state, RunState::Completed);
    assert_eq!(done2.messages.len(), 4);
    assert_eq!(script.requests.lock().unwrap()[1].0.len(), 3);
    assert_eq!(
        first.snapshot(&ctx.identity).await.unwrap().revision,
        done1.revision
    );
    drop(first);
    drop(second);
    drop(a);
    let store = SqliteSessionStore::open(path).unwrap();
    assert_eq!(
        store.load_run(&ctx.identity).unwrap().unwrap().outbox.len(),
        done1.outbox.len()
    );
    assert_eq!(
        store
            .load(&ctx.identity.session_id)
            .unwrap()
            .unwrap()
            .identity,
        next.identity
    );
}

#[tokio::test]
async fn cancel_waits_for_tool_termination_ack_but_keeps_uncertain_effect() {
    struct Tool {
        started: Arc<tokio::sync::Notify>,
        stopping: Arc<tokio::sync::Notify>,
        release: Arc<tokio::sync::Notify>,
        stops: Arc<AtomicUsize>,
    }
    #[async_trait]
    impl ContextualTool for Tool {
        fn name(&self) -> &str {
            "write"
        }
        async fn invoke(&self, _: &ToolExecutionContext, _: Value) -> Result<Value> {
            self.started.notify_one();
            std::future::pending().await
        }
        async fn cancel_and_wait(&self, _: &ToolExecutionContext, _: &str) -> Result<()> {
            self.stops.fetch_add(1, Ordering::SeqCst);
            self.stopping.notify_one();
            self.release.notified().await;
            Ok(())
        }
    }
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let started = Arc::new(tokio::sync::Notify::new());
    let stopping = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let stops = Arc::new(AtomicUsize::new(0));
    let script = ScriptedModel::new(vec![AssistantMessage::with_tool_calls(
        "",
        vec![
            ToolCall::new("one", "write", "{}"),
            ToolCall::new("two", "write", "{}"),
        ],
    )]);
    let mut a = assembly(
        Arc::new(InMemorySessionStore::default()),
        script,
        Arc::new(AtomicUsize::new(0)),
        false,
    );
    a.replace_tools(vec![Arc::new(Tool {
        started: started.clone(),
        stopping: stopping.clone(),
        release: release.clone(),
        stops: stops.clone(),
    })])
    .unwrap();
    let runtime = a
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap();
    let r = runtime.clone();
    let id = ctx.identity.clone();
    let running = tokio::spawn(async move { r.start(id, "task".into()).await });
    started.notified().await;
    let r = runtime.clone();
    let id = ctx.identity.clone();
    let cancel = tokio::spawn(async move { r.cancel(&id).await });
    stopping.notified().await;
    assert!(!cancel.is_finished());
    release.notify_one();
    cancel.await.unwrap().unwrap();
    let saved = running.await.unwrap().unwrap();
    assert_eq!(saved.state, RunState::RecoveryRequired);
    assert_eq!(saved.next_call, 0);
    assert_eq!(stops.load(Ordering::SeqCst), 1);
    assert!(saved.outbox.iter().any(|e| e.kind == "tool_stopped"));
}

#[tokio::test]
async fn durable_orchestration_cancel_finishes_without_host_recovery() {
    struct DurableTool {
        started: Arc<tokio::sync::Notify>,
        stopped: Arc<AtomicUsize>,
    }
    #[async_trait]
    impl ContextualTool for DurableTool {
        fn name(&self) -> &str {
            "write"
        }
        fn cancellation_is_durable(&self) -> bool {
            true
        }
        async fn invoke(&self, _: &ToolExecutionContext, _: Value) -> Result<Value> {
            self.started.notify_one();
            std::future::pending().await
        }
        async fn cancel_and_wait(&self, _: &ToolExecutionContext, _: &str) -> Result<()> {
            self.stopped.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let started = Arc::new(tokio::sync::Notify::new());
    let stopped = Arc::new(AtomicUsize::new(0));
    let script = ScriptedModel::new(vec![AssistantMessage::with_tool_calls(
        "",
        vec![ToolCall::new("child", "write", "{}")],
    )]);
    let mut a = assembly(
        Arc::new(InMemorySessionStore::default()),
        script,
        Arc::new(AtomicUsize::new(0)),
        false,
    );
    a.replace_tools(vec![Arc::new(DurableTool {
        started: started.clone(),
        stopped: stopped.clone(),
    })])
    .unwrap();
    let runtime = a
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap();
    let running = {
        let runtime = runtime.clone();
        let identity = ctx.identity.clone();
        tokio::spawn(async move { runtime.start(identity, "task".into()).await })
    };
    started.notified().await;
    runtime.cancel(&ctx.identity).await.unwrap();
    let saved = running.await.unwrap().unwrap();
    assert_eq!(saved.state, RunState::Cancelled);
    assert_eq!(saved.next_call, 1);
    assert!(saved.in_flight.is_none());
    assert_eq!(stopped.load(Ordering::SeqCst), 1);
    assert!(matches!(
        saved.completed[0].outcome,
        ToolOutcome::Failure { ref code, retriable: true } if code == "Cancelled"
    ));
    assert!(saved.outbox.iter().any(|e| e.kind == "tool_stopped"));
    assert!(!saved.outbox.iter().any(|e| e.kind == "recovery_required"));
}

#[tokio::test]
async fn queued_input_during_final_model_is_applied_before_completed_event() {
    use openjiuwen_core::{
        common::exception::BaseError,
        foundation::llm::{chunk::AssistantMessageChunk, client::BaseModelClient},
    };
    struct Delayed {
        started: Arc<tokio::sync::Notify>,
        release: Arc<tokio::sync::Notify>,
        calls: Arc<AtomicUsize>,
    }
    #[async_trait]
    impl BaseModelClient for Delayed {
        async fn invoke(
            &self,
            _: &str,
            messages: &[BaseMessage],
            _: Option<&[ToolInfo]>,
        ) -> std::result::Result<AssistantMessage, BaseError> {
            if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
                self.started.notify_one();
                self.release.notified().await;
                Ok(AssistantMessage::new("first answer"))
            } else {
                assert!(messages.iter().any(|m| m.content == "followup"));
                Ok(AssistantMessage::new("followup answer"))
            }
        }
        fn stream(
            &self,
            _: &str,
            _: &[BaseMessage],
            _: Option<&[ToolInfo]>,
        ) -> std::pin::Pin<
            Box<
                dyn futures::Stream<Item = std::result::Result<AssistantMessageChunk, BaseError>>
                    + Send,
            >,
        > {
            Box::pin(futures::stream::empty())
        }
    }
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let started = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let calls = Arc::new(AtomicUsize::new(0));
    let mut a = assembly(
        Arc::new(InMemorySessionStore::default()),
        ScriptedModel::new(vec![]),
        Arc::new(AtomicUsize::new(0)),
        false,
    );
    let (sn, rn, cn) = (started.clone(), release.clone(), calls.clone());
    a.agent_factory = Arc::new(move |ctx: &ToolExecutionContext| {
        let mut agent = ReActAgent::new(AgentCard::new(&ctx.identity.agent_id, "delayed", ""));
        agent.set_llm(Some(Model::with_client(
            Box::new(Delayed {
                started: sn.clone(),
                release: rn.clone(),
                calls: cn.clone(),
            }),
            ModelClientConfig::new("OpenAI", "fixture", "http://localhost"),
            None,
        )));
        Ok(agent)
    });
    let runtime = a
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap();
    let r = runtime.clone();
    let id = ctx.identity.clone();
    let running = tokio::spawn(async move { r.start(id, "task".into()).await });
    started.notified().await;
    runtime
        .input(&ctx.identity, "followup-id", "followup".into())
        .await
        .unwrap();
    release.notify_one();
    let saved = running.await.unwrap().unwrap();
    assert_eq!(saved.state, RunState::Completed);
    assert_eq!(saved.react.unwrap().output, Some("followup answer".into()));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        saved
            .outbox
            .iter()
            .filter(|e| e.kind == "completed")
            .count(),
        1
    );
    assert!(saved.outbox.iter().any(|e| e.kind == "input_pending"));
}

#[tokio::test]
async fn native_runtime_uses_bpe_tokens_instead_of_character_limit() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let script = ScriptedModel::new(vec![AssistantMessage::new("done")]);
    let mut a = assembly(
        Arc::new(InMemorySessionStore::default()),
        script.clone(),
        Arc::new(AtomicUsize::new(0)),
        false,
    );
    a.config = ReactRuntimeConfig::for_model("gpt-4", 512, 100).unwrap();
    let query = "hello ".repeat(200);
    assert!(query.len() > 512);
    let done = a
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap()
        .start(ctx.identity, query.into())
        .await
        .unwrap();
    assert_eq!(done.state, RunState::Completed);
    assert_eq!(script.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn cancellation_ack_is_bound_to_current_tool_attempt() {
    struct Ack(Arc<AtomicUsize>);
    #[async_trait]
    impl ContextualTool for Ack {
        fn name(&self) -> &str {
            "write"
        }
        async fn invoke(&self, _: &ToolExecutionContext, _: Value) -> Result<Value> {
            unreachable!()
        }
        async fn cancel_and_wait(&self, _: &ToolExecutionContext, _: &str) -> Result<()> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let store = Arc::new(InMemorySessionStore::default());
    let count = Arc::new(AtomicUsize::new(0));
    let mut saved = ExecutionSnapshot::new(&ctx, vec![ToolCall::new("reused", "write", "{}")]);
    saved.react = Some(ReactPosition::default());
    saved.state = RunState::Running;
    saved.in_flight = Some("reused".into());
    for kind in ["tool_started", "tool_stopped", "tool_started"] {
        let revision = saved.revision;
        saved.revision += 1;
        saved.outbox.push(RuntimeEvent {
            sequence: saved.revision,
            identity: ctx.identity.clone(),
            kind: kind.into(),
            call_id: Some("reused".into()),
            payload: serde_json::Value::Null,
        });
        store.commit(&saved, revision).unwrap();
    }
    let mut a = assembly(store, ScriptedModel::new(vec![]), count.clone(), false);
    a.replace_tools(vec![Arc::new(Ack(count.clone()))]).unwrap();
    a.bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap()
        .cancel(&ctx.identity)
        .await
        .unwrap();
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn multimodal_input_reaches_the_model_without_stringification() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let store = Arc::new(SqliteSessionStore::open(temp.0.join("images.db")).unwrap());
    let script = ScriptedModel::new(vec![AssistantMessage::new("image inspected")]);
    let runtime = assembly(store, script.clone(), Arc::new(AtomicUsize::new(0)), false)
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap();
    let parts = serde_json::json!([{"type":"text","text":"Inspect"},{"type":"image_url","image_url":{"url":"data:image/png;base64,aGVsbG8="}}]);
    runtime
        .start(
            ctx.identity,
            serde_json::json!({"query":"Inspect","content":parts}),
        )
        .await
        .unwrap();
    let requests = script.requests.lock().unwrap();
    assert_eq!(requests[0].0.last().unwrap().content, parts);
}

struct PausedState(Arc<std::sync::atomic::AtomicBool>);
impl ContextStateProvider for PausedState {
    fn snapshot(&self, _: &RunIdentity) -> Result<std::collections::HashMap<String, Value>> {
        Ok(Default::default())
    }
    fn can_advance(&self, _: &RunIdentity) -> Result<bool> {
        Ok(!self.0.load(Ordering::SeqCst))
    }
}
#[tokio::test]
async fn model_boundary_pause_survives_restart_without_calling_the_model() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let path = temp.0.join("pause.db");
    let script = ScriptedModel::new(vec![AssistantMessage::new("done")]);
    let pause = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let mut a = assembly(
        Arc::new(SqliteSessionStore::open(&path).unwrap()),
        script.clone(),
        Arc::new(AtomicUsize::new(0)),
        false,
    );
    a.state_provider = Some(Arc::new(PausedState(pause.clone())));
    let runtime = a
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap();
    assert_eq!(
        runtime
            .start(ctx.identity.clone(), "task".into())
            .await
            .unwrap()
            .state,
        RunState::Queued
    );
    assert!(script.requests.lock().unwrap().is_empty());
    drop(runtime);
    pause.store(false, Ordering::SeqCst);
    let runtime = a.bind_runtime(ctx, HarnessBindOptions::default()).unwrap();
    assert_eq!(
        runtime.continue_run().await.unwrap().state,
        RunState::Completed
    );
    assert_eq!(script.requests.lock().unwrap().len(), 1);
}

struct BatchPauseGate(Arc<std::sync::atomic::AtomicBool>);
#[async_trait]
impl ToolGate for BatchPauseGate {
    fn should_pause(&self, _: &ToolExecutionContext) -> Result<bool> {
        Ok(self.0.load(Ordering::SeqCst))
    }
    async fn decide(&self, _: &ToolExecutionContext, _: &ToolCall) -> Result<ToolDecision> {
        Ok(ToolDecision::Allow)
    }
}
struct BatchPauseWriter {
    pause: Arc<std::sync::atomic::AtomicBool>,
    count: Arc<AtomicUsize>,
}
#[async_trait]
impl ContextualTool for BatchPauseWriter {
    fn name(&self) -> &str {
        "write"
    }
    async fn invoke(&self, _: &ToolExecutionContext, _: Value) -> Result<Value> {
        let count = self.count.fetch_add(1, Ordering::SeqCst);
        if count == 0 {
            self.pause.store(true, Ordering::SeqCst);
        }
        Ok(Value::Null)
    }
}
#[tokio::test]
async fn tool_batch_pause_preserves_unexecuted_calls_and_closed_results_on_resume() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let path = temp.0.join("batch-pause.db");
    let pause = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let count = Arc::new(AtomicUsize::new(0));
    let script = ScriptedModel::new(vec![
        AssistantMessage::with_tool_calls(
            "working",
            vec![
                ToolCall::new("one", "write", "{}"),
                ToolCall::new("two", "write", "{}"),
            ],
        ),
        AssistantMessage::new("done"),
    ]);
    let mut a = assembly(
        Arc::new(SqliteSessionStore::open(&path).unwrap()),
        script.clone(),
        count.clone(),
        false,
    );
    a.gate = Arc::new(BatchPauseGate(pause.clone()));
    a.replace_tools(vec![Arc::new(BatchPauseWriter {
        pause: pause.clone(),
        count: count.clone(),
    })])
    .unwrap();
    let runtime = a
        .bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap();
    let saved = runtime
        .start(ctx.identity.clone(), "task".into())
        .await
        .unwrap();
    assert_eq!(saved.state, RunState::Queued);
    assert_eq!(saved.next_call, 1);
    assert_eq!(saved.completed.len(), 1);
    assert!(saved.react.unwrap().batch_pending);
    drop(runtime);
    pause.store(false, Ordering::SeqCst);
    let runtime = a.bind_runtime(ctx, HarnessBindOptions::default()).unwrap();
    let done = runtime.continue_run().await.unwrap();
    assert_eq!(done.state, RunState::Completed);
    assert_eq!(count.load(Ordering::SeqCst), 2);
    assert_eq!(done.messages.iter().filter(|m| m.role == "tool").count(), 2);
}

struct SchemaSelection(AtomicUsize);
impl ContextStateProvider for SchemaSelection {
    fn snapshot(&self, _: &RunIdentity) -> Result<std::collections::HashMap<String, Value>> {
        Ok(Default::default())
    }
    fn tool_schemas(&self, _: &RunIdentity, mut schemas: Vec<ToolInfo>) -> Result<Vec<ToolInfo>> {
        if self.0.fetch_add(1, Ordering::SeqCst) == 0 {
            schemas.clear();
        }
        schemas.push(ToolInfo::new(
            "outside",
            "unauthorized tool",
            serde_json::json!({"type":"object"}),
        ));
        Ok(schemas)
    }
}
#[tokio::test]
async fn progressive_schema_selection_updates_at_boundaries_without_expanding_authority() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let script = ScriptedModel::new(vec![
        AssistantMessage::with_tool_calls("working", vec![ToolCall::new("first", "write", "{}")]),
        AssistantMessage::new("done"),
    ]);
    let count = Arc::new(AtomicUsize::new(0));
    let mut a = assembly(
        Arc::new(SqliteSessionStore::open(temp.0.join("schemas.db")).unwrap()),
        script.clone(),
        count,
        false,
    );
    a.state_provider = Some(Arc::new(SchemaSelection(AtomicUsize::new(0))));
    a.bind_runtime(ctx.clone(), HarnessBindOptions::default())
        .unwrap()
        .start(ctx.identity, "task".into())
        .await
        .unwrap();
    let requests = script.requests.lock().unwrap();
    assert!(requests[0].1.is_empty());
    assert_eq!(
        requests[1]
            .1
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>(),
        vec!["write"]
    );
}

#[tokio::test]
async fn context_pipeline_archives_history_and_preserves_active_tool_pairs_after_restart() {
    use openjiuwen_core::{
        context_engine::processor::compressor::full_compact::FullCompactProcessorConfig,
        single_agent::runtime::{
            budget::{ByteTokenCounter, RequestBudget},
            context_pipeline,
        },
    };
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let mut snapshot = ExecutionSnapshot::new(&ctx, vec![]);
    let msg = |role: &str, content: String| -> BaseMessage {
        serde_json::from_value(serde_json::json!({"role":role,"content":content})).unwrap()
    };
    snapshot
        .messages
        .push(msg("system", "Keep project rules and todo".into()));
    for i in 0..40 {
        snapshot.messages.push(msg(
            "user",
            format!("Question {i}: {}", "historical detail ".repeat(30)),
        ));
        snapshot
            .messages
            .push(msg("assistant", format!("Answer {i}: durable tool fact")));
    }
    snapshot
        .messages
        .push(msg("user", "Continue coding".into()));
    let mut call = msg("assistant", "".into());
    call.tool_calls = Some(vec![ToolCall::new("pending-1", "write", "{}")]);
    snapshot.messages.push(call);
    let tail = serde_json::to_value(&snapshot.messages[81..]).unwrap();
    let budget = RequestBudget {
        context_tokens: 8000,
        output_tokens: 1000,
        counter: Arc::new(ByteTokenCounter),
    };
    assert!(context_pipeline::prepare(
        &mut snapshot,
        &[],
        &budget,
        "",
        FullCompactProcessorConfig::default()
    )
    .await
    .unwrap());
    assert_eq!(
        snapshot.messages[0].content_str(),
        "Keep project rules and todo"
    );
    let restored: ExecutionSnapshot =
        serde_json::from_value(serde_json::to_value(&snapshot).unwrap()).unwrap();
    let handle = restored.compression["latest_archive"].as_str().unwrap();
    let archive = context_pipeline::reload_archive(&restored, handle).unwrap();
    assert!(archive[0].content_str().contains("Question 0"));
    assert_eq!(archive.len(), 80);
    let n = restored.messages.len();
    assert_eq!(
        serde_json::to_value(&restored.messages[n - 2..]).unwrap(),
        tail
    );
    assert!(context_pipeline::reload_archive(&restored, "missing").is_err());
}

#[tokio::test]
async fn durable_large_tool_offload_preserves_pair_and_original_handle() {
    use openjiuwen_core::{
        context_engine::processor::compressor::full_compact::FullCompactProcessorConfig,
        single_agent::runtime::{
            budget::{ByteTokenCounter, RequestBudget},
            context_pipeline,
        },
    };
    let temp = Temp::new();
    let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
    let msg = |value| -> BaseMessage { serde_json::from_value(value).unwrap() };
    snapshot.messages = vec![
        msg(serde_json::json!({"role":"user","content":"Run tests"})),
        msg(
            serde_json::json!({"role":"assistant","content":"","tool_calls":[{"id":"shell-1","name":"shell","arguments":"{}","type":"function"}]}),
        ),
        msg(
            serde_json::json!({"role":"tool","tool_call_id":"shell-1","content":"test facts ".repeat(3000)}),
        ),
    ];
    let budget = RequestBudget {
        context_tokens: 8000,
        output_tokens: 1000,
        counter: Arc::new(ByteTokenCounter),
    };
    assert!(context_pipeline::prepare(
        &mut snapshot,
        &[],
        &budget,
        "",
        FullCompactProcessorConfig::default()
    )
    .await
    .unwrap());
    assert_eq!(
        snapshot.messages[1].tool_calls.as_ref().unwrap()[0]
            .id
            .as_deref(),
        Some("shell-1")
    );
    assert_eq!(
        snapshot.messages[2].tool_call_id.as_deref(),
        Some("shell-1")
    );
    let archives = snapshot.compression["archives"].as_object().unwrap();
    assert_eq!(archives.len(), 1);
    let original =
        context_pipeline::reload_archive(&snapshot, archives.keys().next().unwrap()).unwrap();
    assert_eq!(original[0].content_str(), "test facts ".repeat(3000));
}
