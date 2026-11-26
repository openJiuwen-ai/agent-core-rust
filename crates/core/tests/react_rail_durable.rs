//! Generic rails must survive durable ReAct continuation and worker recovery.

#![cfg(feature = "react_agent")]

use std::{
    collections::{BTreeSet, HashMap},
    pin::Pin,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
};

use async_trait::async_trait;
use futures::Stream;
use openjiuwen_core::{
    agents::{
        rail::{AgentCallbackContext, AgentCallbackEvent, AgentRail},
        runtime::{
            self,
            react::{ReactAgentFactory, ReactRuntime, ReactRuntimeConfig},
            store::{InMemorySessionStore, SessionStore},
            AgentRuntime, Cancellation, ExecutionBackend, ExecutionSnapshot, ReactPosition,
            RunIdentity, RunState, ToolDecision, ToolExecutionContext, ToolGate, WorkspaceBinding,
        },
        AgentCard, BaseAgent, ReActAgent,
    },
    common::exception::{build_error, build_error_with_params, BaseError, StatusCode},
    models::{
        AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
        ModelClientConfig, ToolCall,
    },
    tools::ToolInfo,
};
use serde_json::{json, Value};
use tokio::sync::Notify;

const EXTENSION_KEY: &str = "durable-test:steps";

#[derive(Default)]
struct ModelState {
    seen: Mutex<Vec<Vec<BaseMessage>>>,
    block_first: bool,
    reasoning_chunks: usize,
    entered: Notify,
    release: Notify,
}

impl ModelState {
    async fn reply(&self, messages: Vec<BaseMessage>) -> AssistantMessage {
        let call = {
            let mut seen = self.seen.lock().unwrap();
            seen.push(messages);
            seen.len()
        };
        if call == 1 && self.block_first {
            self.entered.notify_one();
            self.release.notified().await;
        }
        AssistantMessage::new(if call == 1 { "candidate" } else { "final" })
    }
}

struct TestModel(Arc<ModelState>);

#[async_trait]
impl BaseModelClient for TestModel {
    async fn invoke(
        &self,
        _: &str,
        messages: &[BaseMessage],
        _: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        Ok(self.0.reply(messages.to_vec()).await)
    }

    fn stream(
        &self,
        _: &str,
        messages: &[BaseMessage],
        _: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        let state = self.0.clone();
        let messages = messages.to_vec();
        use futures::StreamExt;
        let reasoning = futures::stream::iter((0..state.reasoning_chunks).map(|_| {
            let mut chunk = AssistantMessageChunk::empty();
            chunk.reasoning_content = Some("x".into());
            Ok(chunk)
        }));
        Box::pin(reasoning.chain(futures::stream::once(async move {
            let response = state.reply(messages).await;
            let mut chunk = AssistantMessageChunk::empty();
            chunk.content = response.content.as_str().map(str::to_owned);
            Ok(chunk)
        })))
    }
}

#[derive(Default)]
struct Observations {
    started: Mutex<Vec<Value>>,
    steps: Mutex<Vec<usize>>,
    completed: Mutex<Vec<Value>>,
    completed_states: Mutex<Vec<RunState>>,
    continue_once: AtomicBool,
    fail_event: Option<AgentCallbackEvent>,
}

#[derive(Clone)]
struct ProbeRail {
    observations: Arc<Observations>,
    store: Arc<InMemorySessionStore>,
}

#[async_trait]
impl AgentRail for ProbeRail {
    async fn fire_mut(
        &self,
        event: AgentCallbackEvent,
        ctx: &mut AgentCallbackContext<'_>,
    ) -> Result<(), BaseError> {
        if self.observations.fail_event == Some(event) {
            return Err(build_error(
                StatusCode::AgentControllerExecutionCallFailed,
                "durable test rail failed",
            ));
        }
        match event {
            AgentCallbackEvent::BeforeInvoke => {
                self.observations.started.lock().unwrap().push(json!({
                    "query": ctx.invocation.query,
                    "conversation_id": ctx.invocation.conversation_id,
                    "query_payload": ctx.invocation.query_payload,
                }));
                ctx.invocation
                    .insert(EXTENSION_KEY, Arc::new(AtomicUsize::new(0)));
            }
            AgentCallbackEvent::BeforeModelCall => {
                let count = ctx
                    .invocation
                    .get::<AtomicUsize>(EXTENSION_KEY)
                    .expect("BeforeInvoke rebuilds the process-local extension");
                self.observations
                    .steps
                    .lock()
                    .unwrap()
                    .push(count.fetch_add(1, Ordering::SeqCst) + 1);
                ctx.inputs["messages"].as_array_mut().unwrap().insert(
                    0,
                    json!({
                        "role": "system",
                        "content": "request-only attachment",
                        "metadata": {"rail_transient": true},
                    }),
                );
            }
            AgentCallbackEvent::AfterInvoke => {
                if self
                    .observations
                    .continue_once
                    .swap(false, Ordering::SeqCst)
                {
                    ctx.request_force_finish(json!("finish remaining work"));
                }
            }
            AgentCallbackEvent::InvokeCompleted => {
                self.observations
                    .completed
                    .lock()
                    .unwrap()
                    .push(ctx.inputs["result"].clone());
                let session = ctx.invocation.conversation_id.as_deref().unwrap();
                self.observations
                    .completed_states
                    .lock()
                    .unwrap()
                    .push(self.store.load(session).unwrap().unwrap().state);
                ctx.extra.insert("test.completed".into(), json!(true));
            }
            _ => {}
        }
        Ok(())
    }
}

struct AllowGate;

#[async_trait]
impl ToolGate for AllowGate {
    async fn decide(
        &self,
        _: &ToolExecutionContext,
        _: &ToolCall,
    ) -> runtime::Result<ToolDecision> {
        Ok(ToolDecision::Allow)
    }
}

fn context() -> ToolExecutionContext {
    let root = std::env::temp_dir();
    ToolExecutionContext {
        identity: RunIdentity {
            session_id: "rail-durable-session".into(),
            run_id: "rail-durable-run".into(),
            agent_id: "rail-durable-agent".into(),
            parent_run_id: None,
        },
        workspace: WorkspaceBinding {
            backend: ExecutionBackend::LocalControlled,
            project_id: "rail-durable-project".into(),
            repo_id: None,
            worktree_id: None,
            root: root.clone(),
            cwd: root.clone(),
            data_dir: root.clone(),
            temp_dir: root,
            branch: None,
        },
        allowed_tools: BTreeSet::new(),
        deadline: None,
        cancel: Cancellation::default(),
        events: None,
    }
}

fn runtime(
    context: ToolExecutionContext,
    store: Arc<InMemorySessionStore>,
    model: Arc<ModelState>,
    observations: Arc<Observations>,
    streaming: bool,
) -> Arc<ReactRuntime> {
    runtime_with(
        context,
        store,
        model,
        observations,
        ReactRuntimeConfig {
            streaming,
            context_processing: false,
            ..Default::default()
        },
        None,
    )
}

fn runtime_with(
    context: ToolExecutionContext,
    store: Arc<InMemorySessionStore>,
    model: Arc<ModelState>,
    observations: Arc<Observations>,
    config: ReactRuntimeConfig,
    state_provider: Option<Arc<dyn runtime::ContextStateProvider>>,
) -> Arc<ReactRuntime> {
    let rail_store = store.clone();
    let factory: Arc<dyn ReactAgentFactory> = Arc::new(move |ctx: &ToolExecutionContext| {
        let mut agent = ReActAgent::new(AgentCard::new(&ctx.identity.agent_id, "test", ""));
        agent.set_llm(Some(Model::with_client(
            Box::new(TestModel(model.clone())),
            ModelClientConfig::new("OpenAI", "unused", "https://unused.invalid/v1"),
            None,
        )));
        agent
            .agent_callback_manager_mut()
            .register_rail(Box::new(ProbeRail {
                observations: observations.clone(),
                store: rail_store.clone(),
            }));
        Ok(agent)
    });
    let mut built = ReactRuntime::new(
        context,
        store,
        factory,
        Arc::new(AllowGate),
        vec![],
        vec![],
        config,
    )
    .unwrap();
    if let Some(provider) = state_provider {
        built = built.with_state_provider(provider);
    }
    Arc::new(built)
}

fn assert_transient_messages_are_request_only(model: &ModelState, snapshot: &ExecutionSnapshot) {
    for messages in model.seen.lock().unwrap().iter() {
        assert_eq!(
            messages
                .iter()
                .filter(|message| message.content_str() == "request-only attachment")
                .count(),
            1
        );
    }
    assert!(snapshot.messages.iter().all(|message| {
        message.content_str() != "request-only attachment"
            && message
                .metadata
                .as_ref()
                .and_then(|metadata| metadata.get("rail_transient"))
                != Some(&json!(true))
    }));
}

#[tokio::test]
async fn long_durable_stream_delivers_text_after_reasoning() {
    let context = context();
    let runtime = runtime(
        context.clone(),
        Arc::new(InMemorySessionStore::default()),
        Arc::new(ModelState {
            reasoning_chunks: 1_100,
            ..Default::default()
        }),
        Arc::new(Observations::default()),
        true,
    );
    let snapshot = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        runtime.start(context.identity, json!({"query":"original"})),
    )
    .await
    .expect("reasoning frames must not block the durable stream")
    .unwrap();
    assert_eq!(snapshot.state, RunState::Completed);
    assert!(snapshot.outbox.iter().any(|event| {
        event.kind == "model_delta" && event.payload["text"] == "candidate"
    }));
}

#[tokio::test]
async fn durable_continuation_only_completes_the_final_result_in_both_modes() {
    for streaming in [false, true] {
        let context = context();
        let store = Arc::new(InMemorySessionStore::default());
        let model = Arc::new(ModelState::default());
        let observations = Arc::new(Observations {
            continue_once: AtomicBool::new(true),
            ..Default::default()
        });
        let runtime = runtime(
            context.clone(),
            store,
            model.clone(),
            observations.clone(),
            streaming,
        );
        let snapshot = runtime
            .start(
                context.identity,
                json!({"query":"original","user_id":"alice"}),
            )
            .await
            .unwrap();

        assert_eq!(snapshot.state, RunState::Completed);
        assert_eq!(
            snapshot.react.as_ref().unwrap().output,
            Some(json!("final"))
        );
        assert_eq!(
            *observations.completed.lock().unwrap(),
            vec![json!("final")]
        );
        assert_eq!(
            *observations.completed_states.lock().unwrap(),
            vec![RunState::Completed]
        );
        assert_eq!(*observations.steps.lock().unwrap(), vec![1, 2]);
        assert_eq!(observations.started.lock().unwrap().len(), 1);
        assert_eq!(
            snapshot.react.as_ref().unwrap().callback_state["test.completed"],
            true
        );
        assert_transient_messages_are_request_only(&model, &snapshot);
    }
}

#[tokio::test]
async fn recovered_worker_uses_original_request_metadata_and_fresh_extensions() {
    for streaming in [false, true] {
        let context = context();
        let store = Arc::new(InMemorySessionStore::default());
        let original = json!({"query":"original request","user_id":"alice","tag":"keep"});
        let mut snapshot = ExecutionSnapshot::new(&context, vec![]);
        snapshot.revision = 1;
        snapshot.state = RunState::Running;
        snapshot.react = Some(ReactPosition {
            query: Some("original request".into()),
            query_payload: Some(original.clone()),
            model_in_flight: true,
            ..Default::default()
        });
        snapshot.messages = vec![
            serde_json::from_value(json!({"role":"user","content":"original request"})).unwrap(),
            serde_json::from_value(json!({"role":"user","content":"latest steering"})).unwrap(),
        ];
        store.commit(&snapshot, 0).unwrap();
        let model = Arc::new(ModelState::default());
        let observations = Arc::new(Observations::default());
        let runtime = runtime(
            context.clone(),
            store,
            model.clone(),
            observations.clone(),
            streaming,
        );

        let snapshot = runtime.continue_run().await.unwrap();

        assert_eq!(snapshot.state, RunState::Completed);
        assert_eq!(
            *observations.started.lock().unwrap(),
            vec![json!({
                "query":"original request",
                "conversation_id":context.identity.session_id,
                "query_payload":original,
            })]
        );
        assert_eq!(*observations.steps.lock().unwrap(), vec![1]);
        assert!(model.seen.lock().unwrap()[0]
            .iter()
            .any(|message| message.content_str() == "latest steering"));
        assert_transient_messages_are_request_only(&model, &snapshot);
    }
}

#[tokio::test]
async fn queued_input_prevents_completion_of_the_intermediate_model_result() {
    for streaming in [false, true] {
        let context = context();
        let store = Arc::new(InMemorySessionStore::default());
        let model = Arc::new(ModelState {
            block_first: true,
            ..Default::default()
        });
        let observations = Arc::new(Observations::default());
        let runtime = runtime(
            context.clone(),
            store,
            model.clone(),
            observations.clone(),
            streaming,
        );
        let driving = runtime.clone();
        let identity = context.identity.clone();
        let worker = tokio::spawn(async move {
            driving
                .start(identity, json!({"query":"original","user_id":"alice"}))
                .await
        });
        tokio::time::timeout(std::time::Duration::from_secs(5), model.entered.notified())
            .await
            .expect("first model call starts");
        runtime
            .input(&context.identity, "steering-1", json!("new steering"))
            .await
            .unwrap();
        model.release.notify_one();
        let snapshot = tokio::time::timeout(std::time::Duration::from_secs(5), worker)
            .await
            .expect("durable worker finishes")
            .unwrap()
            .unwrap();

        assert_eq!(snapshot.state, RunState::Completed);
        assert_eq!(
            *observations.completed.lock().unwrap(),
            vec![json!("final")]
        );
        assert_eq!(*observations.steps.lock().unwrap(), vec![1, 2]);
        assert_eq!(observations.started.lock().unwrap().len(), 1);
        assert!(snapshot
            .outbox
            .iter()
            .any(|event| event.kind == "input_pending"));
        assert!(model.seen.lock().unwrap()[1]
            .iter()
            .any(|message| message.content_str() == "new steering"));
        assert_transient_messages_are_request_only(&model, &snapshot);
    }
}

#[tokio::test]
async fn durable_hook_errors_are_saved_as_failures() {
    for event in [
        AgentCallbackEvent::BeforeInvoke,
        AgentCallbackEvent::AfterInvoke,
        AgentCallbackEvent::InvokeCompleted,
    ] {
        let context = context();
        let model = Arc::new(ModelState::default());
        let observations = Arc::new(Observations {
            fail_event: Some(event),
            ..Default::default()
        });
        let runtime = runtime(
            context.clone(),
            Arc::new(InMemorySessionStore::default()),
            model.clone(),
            observations.clone(),
            false,
        );
        let snapshot = runtime
            .start(context.identity, json!("original"))
            .await
            .unwrap();
        assert_eq!(snapshot.state, RunState::Failed, "{event:?}");
        assert!(snapshot
            .react
            .as_ref()
            .unwrap()
            .output
            .as_ref()
            .unwrap()
            .get("error")
            .is_some());
        assert!(observations.completed.lock().unwrap().is_empty());
        assert_eq!(
            model.seen.lock().unwrap().len(),
            usize::from(event != AgentCallbackEvent::BeforeInvoke)
        );
        if event == AgentCallbackEvent::InvokeCompleted {
            assert_eq!(
                snapshot.outbox.last().unwrap().kind,
                "completion_hook_failed"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// A0002-04 payload & state-message batch (C8 / C7)
// ---------------------------------------------------------------------------

/// Fixed product state — exercises the unchanged-content reuse path.
struct StaticState;
impl runtime::ContextStateProvider for StaticState {
    fn snapshot(
        &self,
        _: &RunIdentity,
    ) -> runtime::Result<std::collections::HashMap<String, Value>> {
        Ok(std::collections::HashMap::from([(
            "project_rules".to_string(),
            json!("keep the repo tidy"),
        )]))
    }
}

/// Product state whose content changes every snapshot — exercises the
/// changed-content strip-and-reappend path.
#[derive(Default)]
struct CountingState(std::sync::atomic::AtomicUsize);
impl runtime::ContextStateProvider for CountingState {
    fn snapshot(
        &self,
        _: &RunIdentity,
    ) -> runtime::Result<std::collections::HashMap<String, Value>> {
        let turn = self
            .0
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        Ok(std::collections::HashMap::from([(
            "turn".to_string(),
            json!(turn),
        )]))
    }
}

fn state_message_indexes(snapshot: &ExecutionSnapshot) -> Vec<usize> {
    snapshot
        .messages
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            m.metadata
                .as_ref()
                .is_some_and(|v| v.get("coding_context_state") == Some(&json!(true)))
        })
        .map(|(index, _)| index)
        .collect()
}

/// C8 (W1-4a2 / v2-R3-03): the iteration-limit Failed path must carry the
/// same error payload shape as the other Failed exits. `continue_once` drives
/// one blocked-completion cycle; with `max_iterations: 1` the second pass
/// trips the limit.
#[tokio::test]
async fn iteration_limit_failure_carries_output_payload() {
    let context = context();
    let model = Arc::new(ModelState::default());
    let observations = Arc::new(Observations {
        continue_once: AtomicBool::new(true),
        ..Default::default()
    });
    let runtime = runtime_with(
        context.clone(),
        Arc::new(InMemorySessionStore::default()),
        model.clone(),
        observations.clone(),
        ReactRuntimeConfig {
            streaming: false,
            context_processing: false,
            max_iterations: 1,
            ..Default::default()
        },
        None,
    );
    let snapshot = runtime
        .start(context.identity, json!("original"))
        .await
        .unwrap();
    assert_eq!(snapshot.state, RunState::Failed);
    assert_eq!(
        snapshot.react.as_ref().unwrap().output,
        Some(json!({"error":{
            "kind":"InvalidInput",
            "message":"iteration limit 1 reached",
            "retriable":false
        }}))
    );
}

/// C7 (W3b ③) switch OFF (default): the state message is rebuilt at position
/// 0 every pass — byte-identical to the pre-switch behavior.
#[tokio::test]
async fn state_message_tail_off_keeps_head_position() {
    let context = context();
    let model = Arc::new(ModelState::default());
    let observations = Arc::new(Observations {
        continue_once: AtomicBool::new(true),
        ..Default::default()
    });
    let runtime = runtime_with(
        context.clone(),
        Arc::new(InMemorySessionStore::default()),
        model.clone(),
        observations.clone(),
        ReactRuntimeConfig {
            streaming: false,
            context_processing: false,
            state_message_tail: false,
            ..Default::default()
        },
        Some(Arc::new(CountingState::default())),
    );
    let snapshot = runtime
        .start(context.identity, json!("original"))
        .await
        .unwrap();
    assert_eq!(snapshot.state, RunState::Completed);
    let indexes = state_message_indexes(&snapshot);
    assert_eq!(indexes, vec![0]);
}

/// C7 switch ON, unchanged content: the persisted state message is reused in
/// place — exactly one instance, never rebuilt at the head nor re-appended.
#[tokio::test]
async fn state_message_tail_on_reuses_unchanged_content_in_place() {
    let context = context();
    let model = Arc::new(ModelState::default());
    let observations = Arc::new(Observations {
        continue_once: AtomicBool::new(true),
        ..Default::default()
    });
    let runtime = runtime_with(
        context.clone(),
        Arc::new(InMemorySessionStore::default()),
        model.clone(),
        observations.clone(),
        ReactRuntimeConfig {
            streaming: false,
            context_processing: false,
            state_message_tail: true,
            ..Default::default()
        },
        Some(Arc::new(StaticState)),
    );
    let snapshot = runtime
        .start(context.identity, json!("original"))
        .await
        .unwrap();
    assert_eq!(snapshot.state, RunState::Completed);
    let indexes = state_message_indexes(&snapshot);
    // Pass 1 appended the state message after the opening user message;
    // pass 2 saw identical content and reused it in place.
    assert_eq!(indexes, vec![1]);
}

/// C7 switch ON, changed content: the stale state message is stripped and the
/// fresh one appended at the tail — one instance, last in the list.
#[tokio::test]
async fn state_message_tail_on_replaces_changed_content_at_tail() {
    let context = context();
    let model = Arc::new(ModelState::default());
    let observations = Arc::new(Observations {
        continue_once: AtomicBool::new(true),
        ..Default::default()
    });
    let runtime = runtime_with(
        context.clone(),
        Arc::new(InMemorySessionStore::default()),
        model.clone(),
        observations.clone(),
        ReactRuntimeConfig {
            streaming: false,
            context_processing: false,
            state_message_tail: true,
            ..Default::default()
        },
        Some(Arc::new(CountingState::default())),
    );
    let snapshot = runtime
        .start(context.identity, json!("original"))
        .await
        .unwrap();
    assert_eq!(snapshot.state, RunState::Completed);
    let indexes = state_message_indexes(&snapshot);
    assert_eq!(indexes.len(), 1);
    let state_index = indexes[0];
    assert!(state_index > 0, "tail mode never inserts at the head");
    // Tail semantics: the pass-2 state message lands AFTER every message that
    // existed when it was appended — the pass-1 feedback message included
    // (only the terminal assistant answer may follow it).
    let feedback_index = snapshot
        .messages
        .iter()
        .position(|m| m.content_str().contains("Completion hook requires further work"))
        .expect("pass-1 blocked-completion feedback present");
    assert!(state_index > feedback_index);
    let state = &snapshot.messages[state_index];
    assert!(
        state.content_str().contains("\"turn\":2"),
        "state message should carry the pass-2 content: {}",
        state.content_str()
    );
}

// ── C9（W7 v1-R1-03 / v2-R3-07）：计数器分账与快照 retry 字段 ──

#[derive(Clone, Copy, Debug, PartialEq)]
enum ScriptStep {
    Transport,
    Empty,
    Invalid,
    Done,
}

#[derive(Clone)]
struct ScriptModel {
    calls: Arc<AtomicUsize>,
    plan: Arc<Vec<ScriptStep>>,
}

impl ScriptModel {
    fn response(&self) -> Result<AssistantMessage, BaseError> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        match self.plan.get(n).copied().unwrap_or(ScriptStep::Done) {
            ScriptStep::Transport => Err(build_error_with_params(
                StatusCode::ModelCallFailed,
                "transient",
                HashMap::from([("retriable".into(), true.into())]),
            )),
            ScriptStep::Empty => Ok(AssistantMessage::new("")),
            ScriptStep::Invalid => Ok(AssistantMessage::with_tool_calls(
                "",
                vec![ToolCall::new("bad", "write", "{")],
            )),
            ScriptStep::Done => Ok(AssistantMessage::new("done")),
        }
    }
}

#[async_trait]
impl BaseModelClient for ScriptModel {
    async fn invoke(
        &self,
        _: &str,
        _: &[BaseMessage],
        _: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        self.response()
    }
    fn stream(
        &self,
        _: &str,
        _: &[BaseMessage],
        _: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        Box::pin(futures::stream::iter(vec![self.response().map(|m| {
            let mut chunk = AssistantMessageChunk::empty();
            chunk.content = Some(m.content_str());
            chunk.tool_calls = m.tool_calls;
            chunk
        })]))
    }
}

async fn run_script(plan: Vec<ScriptStep>, streaming: bool) -> (ExecutionSnapshot, usize) {
    let context = context();
    let store = Arc::new(InMemorySessionStore::default());
    let calls = Arc::new(AtomicUsize::new(0));
    let plan = Arc::new(plan);
    let script_calls = calls.clone();
    let factory: Arc<dyn ReactAgentFactory> = Arc::new(move |ctx: &ToolExecutionContext| {
        let mut agent = ReActAgent::new(AgentCard::new(&ctx.identity.agent_id, "script", ""));
        agent.set_llm(Some(Model::with_client(
            Box::new(ScriptModel {
                calls: script_calls.clone(),
                plan: plan.clone(),
            }),
            ModelClientConfig::new("OpenAI", "unused", "https://unused.invalid/v1"),
            None,
        )));
        Ok(agent)
    });
    let runtime = ReactRuntime::new(
        context.clone(),
        store,
        factory,
        Arc::new(AllowGate),
        vec![],
        vec![],
        ReactRuntimeConfig {
            streaming,
            context_processing: false,
            ..Default::default()
        },
    )
    .unwrap();
    let snapshot = runtime
        .start(context.identity, json!("task"))
        .await
        .unwrap();
    (snapshot, calls.load(Ordering::SeqCst))
}

use ScriptStep::{Done, Empty, Invalid, Transport};

/// 三本账各自预算，互不挤占：2 次传输错误＋2 次空响应＋最终答案，
/// 共享单计数器（旧行为，预算 2）会在第 3 次调用即失败。
#[tokio::test]
async fn split_retry_budgets_do_not_cannibalize_each_other() {
    for streaming in [false, true] {
        let (snapshot, calls) = run_script(
            vec![Transport, Transport, Empty, Empty, Done],
            streaming,
        )
        .await;
        assert_eq!(snapshot.state, RunState::Completed, "{:?}", snapshot.react);
        assert_eq!(calls, 5);
        assert_eq!(
            snapshot
                .outbox
                .iter()
                .filter(|event| event.kind == "model_retry_queued")
                .count(),
            4
        );
    }
}

/// 耗尽终态在快照中保留各账本计数（旧快照缺字段按 0 兼容由单测覆盖）。
#[tokio::test]
async fn retry_buckets_are_observable_in_snapshot_at_exhaustion() {
    let (transport, calls) = run_script(vec![Transport; 3], false).await;
    assert_eq!(transport.state, RunState::Failed);
    assert_eq!(calls, 3);
    let position = transport.react.as_ref().unwrap();
    assert_eq!(
        (
            position.model_retries,
            position.feedback_retries,
            position.repair_retries
        ),
        (2, 0, 0)
    );

    let (feedback, _) = run_script(vec![Empty; 3], false).await;
    assert_eq!(feedback.state, RunState::Failed);
    let position = feedback.react.as_ref().unwrap();
    assert_eq!(
        (
            position.model_retries,
            position.feedback_retries,
            position.repair_retries
        ),
        (0, 2, 0)
    );

    let (repair, _) = run_script(vec![Invalid; 3], false).await;
    assert_eq!(repair.state, RunState::Failed);
    let position = repair.react.as_ref().unwrap();
    assert_eq!(
        (
            position.model_retries,
            position.feedback_retries,
            position.repair_retries
        ),
        (0, 0, 2)
    );
}
