//! Conversation history must survive between turns — and between agents.
//!
//! Regression guard for the non-streaming `react_loop_invoke` path: it used to
//! start every turn from an empty context (`create_context` hands out a clone,
//! nothing ever wrote the mutated copy back, nothing was ever saved), so a
//! second turn in the same conversation re-sent only the new question — even
//! in the same process. The streaming loop always recovered + saved; invoke now
//! mirrors it (recover at entry, save per completed tool round, save the final
//! answer).
//!
//! 同时检查发给模型的请求、内存上下文和检查点，避免重启后出现不同的历史。

use std::{
    pin::Pin,
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use futures::Stream;
use openjiuwen_core::{
    agents::rail::{AgentCallbackContext, AgentCallbackEvent, AgentRail, InvocationContext},
    agents::{is_cancelled_error, AgentCard, BaseAgent, ReActAgent, ReActExecutionOptions},
    common::exception::{
        build_error, build_error_full, runner_terminate, terminate, BaseError, StatusCode,
    },
    models::{
        AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
        ModelClientConfig, ToolCall,
    },
    session::{create_agent_session, OutputSchema, Session},
    store::checkpoint::{inmemory::InMemoryCheckpointer, SessionSnapshot, SharedCheckpointer},
    tools::{LocalFunction, ToolCard, ToolInfo},
};
use serde_json::json;

// ---- fake model -----------------------------------------------------------

type Replier = Box<dyn Fn(&[BaseMessage]) -> Result<AssistantMessage, BaseError> + Send + Sync>;

/// `BaseModelClient` with scripted replies; records the messages it is handed.
struct FakeModel {
    seen: Arc<Mutex<Vec<Vec<BaseMessage>>>>,
    replier: Replier,
}

impl FakeModel {
    fn new(
        replier: impl Fn(&[BaseMessage]) -> Result<AssistantMessage, BaseError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            seen: Arc::new(Mutex::new(Vec::new())),
            replier: Box::new(replier),
        }
    }

    fn handle(&self, messages: &[BaseMessage]) -> Result<AssistantMessage, BaseError> {
        self.seen.lock().unwrap().push(messages.to_vec());
        (self.replier)(messages)
    }
}

#[async_trait]
impl BaseModelClient for FakeModel {
    async fn invoke(
        &self,
        _: &str,
        messages: &[BaseMessage],
        _: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        self.handle(messages)
    }

    fn stream(
        &self,
        _: &str,
        messages: &[BaseMessage],
        _: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        let reply = self.handle(messages);
        let chunk = reply.map(|reply| {
            let mut chunk = AssistantMessageChunk::empty();
            chunk.content = reply.content.as_str().map(str::to_owned);
            chunk.tool_calls = reply.tool_calls;
            if let Some(calls) = chunk.tool_calls.as_mut() {
                for (index, call) in calls.iter_mut().enumerate() {
                    call.index = Some(index as u32);
                }
            }
            chunk.finish_reason = reply.finish_reason;
            chunk
        });
        Box::pin(futures::stream::once(async move { chunk }))
    }
}

// ---- helpers --------------------------------------------------------------

fn reply_echoing_question(messages: &[BaseMessage]) -> Result<AssistantMessage, BaseError> {
    let question = messages
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .map(|m| m.content_str())
        .unwrap_or_default();
    Ok(AssistantMessage::new(&format!("answer: {question}")))
}

fn echo_tool() -> ToolCard {
    let mut card = ToolCard::new("echo", "echo", "echoes its argument");
    card = card.with_params(json!({
        "type": "object",
        "properties": {"value": {"type": "integer"}},
        "additionalProperties": true
    }));
    card
}

fn card() -> AgentCard {
    AgentCard::new("persist", "persistence test", "test")
}

/// ReAct agent wired to `model`, with a single `echo` tool registered.
fn agent_with_tool(model: FakeModel) -> ReActAgent {
    let mut agent = ReActAgent::new(card());
    agent.set_llm(Some(Model::with_client(
        Box::new(model),
        ModelClientConfig::new("OpenAI", "unused", "http://unused"),
        None,
    )));
    agent
        .ability_manager_mut()
        .add_tool(Arc::new(LocalFunction::new(echo_tool(), |args| {
            Ok(json!({"value": args["value"]}))
        })));
    agent
}

fn agent_without_tools(model: FakeModel) -> ReActAgent {
    let mut agent = ReActAgent::new(card());
    agent.set_llm(Some(Model::with_client(
        Box::new(model),
        ModelClientConfig::new("OpenAI", "unused", "http://unused"),
        None,
    )));
    agent
}

/// A session on `cp` — no shared process-global default, so the only channel
/// between two sessions here is the checkpointer itself.
fn session_on(cp: &SharedCheckpointer, session_id: &str) -> Session {
    let mut session = create_agent_session(Some(session_id), Some("persist"));
    session.set_checkpointer(Some(cp.clone()));
    session
}

/// `role:text` for every message, for readable assertion failures.
fn summarize(messages: &[BaseMessage]) -> Vec<String> {
    messages
        .iter()
        .map(|m| format!("{}:{}", m.role, m.content_str()))
        .collect()
}

fn assert_contains_in_order(messages: &[BaseMessage], expected: &[&str]) {
    let actual = summarize(messages);
    let mut cursor = 0;
    for want in expected {
        let found = actual[cursor..].iter().position(|m| m == want);
        assert!(
            found.is_some(),
            "expected {want:?} after position {cursor} in {actual:#?}"
        );
        cursor += found.unwrap() + 1;
    }
}

/// `react_loop_stream` writes into the session's own stream channel and
/// `take_stream_rx` hands the receiver out exactly once, so it is taken before
/// the first turn and reused for the rest of the conversation.
async fn drain_stream(
    rx: &mut tokio::sync::mpsc::Receiver<OutputSchema>,
    session: &mut Session,
    agent: &mut ReActAgent,
    query: &str,
) -> String {
    agent.react_loop_stream(session, query).await.unwrap();
    let mut output = String::new();
    while let Ok(chunk) = rx.try_recv() {
        output.push_str(&serde_json::to_string(&chunk).unwrap());
    }
    output
}

// ---- tests ----------------------------------------------------------------

/// P1: the same agent, the same session, two non-streaming turns. The second
/// call must carry the first turn's question *and* answer to the model.
#[tokio::test]
async fn invoke_continues_the_conversation_in_the_same_process() {
    let cp: SharedCheckpointer = Arc::new(InMemoryCheckpointer::new());
    let model = FakeModel::new(reply_echoing_question);
    let seen = model.seen.clone();
    let mut agent = agent_without_tools(model);
    let mut session = session_on(&cp, "persist-invoke-five");

    let first = agent
        .react_loop_invoke(&mut session, "first question")
        .await
        .unwrap();
    assert_eq!(first["output"], "answer: first question");

    let second = agent
        .react_loop_invoke(&mut session, "second question")
        .await
        .unwrap();
    assert_eq!(second["output"], "answer: second question");

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    // Turn 1 starts from nothing.
    assert_contains_in_order(&seen[0], &["user:first question"]);
    // Turn 2 starts from turn 1's history, not from an empty context.
    assert_contains_in_order(
        &seen[1],
        &[
            "user:first question",
            "assistant:answer: first question",
            "user:second question",
        ],
    );
}

/// The same guarantee for streaming — this path already worked; the test keeps
/// the two loops from drifting apart again.
#[tokio::test]
async fn stream_continues_the_conversation_in_the_same_process() {
    let cp: SharedCheckpointer = Arc::new(InMemoryCheckpointer::new());
    let model = FakeModel::new(reply_echoing_question);
    let seen = model.seen.clone();
    let mut agent = agent_without_tools(model);
    let mut session = session_on(&cp, "persist-stream-five");
    let mut rx = session.take_stream_rx().unwrap();

    let first = drain_stream(&mut rx, &mut session, &mut agent, "first question").await;
    assert!(first.contains("answer: first question"), "{first}");
    let second = drain_stream(&mut rx, &mut session, &mut agent, "second question").await;
    assert!(second.contains("answer: second question"), "{second}");

    let seen = seen.lock().unwrap();
    assert_contains_in_order(
        &seen[1],
        &[
            "user:first question",
            "assistant:answer: first question",
            "user:second question",
        ],
    );
}

/// History is the **checkpointer's**, not the agent's: a brand-new agent (fresh
/// context engine) on a brand-new session object resumes the conversation.
#[tokio::test]
async fn history_is_recovered_from_the_checkpointer_by_a_fresh_agent() {
    let cp: SharedCheckpointer = Arc::new(InMemoryCheckpointer::new());

    let mut first_agent = agent_without_tools(FakeModel::new(reply_echoing_question));
    let mut first_session = session_on(&cp, "persist-recover-five");
    first_agent
        .react_loop_invoke(&mut first_session, "first question")
        .await
        .unwrap();
    drop(first_agent);

    let model = FakeModel::new(reply_echoing_question);
    let seen = model.seen.clone();
    let mut second_agent = agent_without_tools(model);
    let mut second_session = session_on(&cp, "persist-recover-five");
    let second = second_agent
        .react_loop_invoke(&mut second_session, "second question")
        .await
        .unwrap();
    assert_eq!(second["output"], "answer: second question");

    let seen = seen.lock().unwrap();
    assert_contains_in_order(
        &seen[0],
        &[
            "user:first question",
            "assistant:answer: first question",
            "user:second question",
        ],
    );
}

/// The recipe the Android guide hands out — `{db_type: sqlite, db_path: <abs
/// path>}` through the declarative provider. The second turn runs on a *second
/// provider instance* (a fresh connection to the same file), so the history it
/// recovers can only have come off the disk.
#[cfg(feature = "store-sqlite")]
#[tokio::test]
async fn history_survives_a_sqlite_backed_checkpointer() {
    use openjiuwen_core::store::checkpoint::{
        persistence::PersistenceCheckpointerProvider, CheckpointerProvider,
    };

    let dir = std::env::temp_dir().join(format!("jiuwen-persist-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("persist-five.db");
    let conf: std::collections::HashMap<String, serde_json::Value> = [
        ("db_type", json!("sqlite")),
        ("db_path", json!(db_path.to_str().unwrap())),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    let on_disk = || {
        PersistenceCheckpointerProvider::new()
            .create(&conf)
            .expect("declarative sqlite persistence must resolve")
    };

    let mut first_agent = agent_without_tools(FakeModel::new(reply_echoing_question));
    let mut first_session = session_on(&on_disk(), "persist-sqlite-five");
    first_agent
        .react_loop_invoke(&mut first_session, "first question")
        .await
        .unwrap();
    drop(first_agent);

    let model = FakeModel::new(reply_echoing_question);
    let seen = model.seen.clone();
    let mut second_agent = agent_without_tools(model);
    let mut second_session = session_on(&on_disk(), "persist-sqlite-five");
    let second = second_agent
        .react_loop_invoke(&mut second_session, "second question")
        .await
        .unwrap();
    assert_eq!(second["output"], "answer: second question");

    let seen = seen.lock().unwrap();
    assert_contains_in_order(
        &seen[0],
        &[
            "user:first question",
            "assistant:answer: first question",
            "user:second question",
        ],
    );

    let _ = std::fs::remove_file(&db_path);
}

struct RewriteSecondEcho;

#[async_trait]
impl AgentRail for RewriteSecondEcho {
    async fn before_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        if ctx.inputs["tool_args"]["value"] == 2 {
            ctx.inputs["tool_args"]["value"] = json!(3);
        }
    }
}

async fn assert_duplicate_call_history(streaming: bool, rewrite: bool) {
    let model = FakeModel::new(|messages| {
        if messages.iter().any(|m| m.role == "tool") {
            return Ok(AssistantMessage::new("done"));
        }
        Ok(AssistantMessage::with_tool_calls(
            "",
            vec![
                ToolCall::new("same", "echo", r#"{"value":1}"#),
                ToolCall::new("same", "echo", r#"{"value":2}"#),
            ],
        ))
    });
    let seen = model.seen.clone();
    let mut agent = agent_with_tool(model);
    if rewrite {
        agent
            .register_rail(Box::new(RewriteSecondEcho))
            .await
            .unwrap();
    }
    let mut session = create_agent_session(None, Some("persist"));
    if streaming {
        agent.react_loop_stream(&mut session, "echo").await.unwrap();
    } else {
        agent.react_loop_invoke(&mut session, "echo").await.unwrap();
    }

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    let expected = [
        r#"{"value":1}"#,
        if rewrite {
            r#"{"value":3}"#
        } else {
            r#"{"value":2}"#
        },
    ];
    // echo 原样返回实际收到的参数，下一轮模型看到的调用历史必须与之逐项一致。
    let results: Vec<_> = seen[1]
        .iter()
        .filter(|m| m.role == "tool")
        .map(|m| m.content_str())
        .collect();
    assert_eq!(results, expected);
    let calls = seen[1].iter().find_map(|m| m.tool_calls.as_ref()).unwrap();
    assert_eq!(calls.len(), 2);
    for (call, args) in calls.iter().zip(expected) {
        assert_eq!(call.id.as_deref(), Some("same"));
        assert_eq!(call.name, "echo");
        assert_eq!(call.arguments, args);
    }
}

#[tokio::test]
async fn invoke_preserves_duplicate_call_history() {
    assert_duplicate_call_history(false, false).await;
}

#[tokio::test]
async fn stream_preserves_duplicate_call_history() {
    assert_duplicate_call_history(true, false).await;
}

#[tokio::test]
async fn invoke_rewrites_only_the_second_duplicate_call() {
    assert_duplicate_call_history(false, true).await;
}

#[tokio::test]
async fn stream_rewrites_only_the_second_duplicate_call() {
    assert_duplicate_call_history(true, true).await;
}

/// A completed tool round is saved *before* the run ends, so a run that later
/// fails still leaves that round behind for the next turn to resume from.
#[tokio::test]
async fn completed_tool_round_survives_a_later_failure() {
    let cp: SharedCheckpointer = Arc::new(InMemoryCheckpointer::new());
    let model = FakeModel::new(|messages| {
        if messages.iter().any(|m| m.role == "tool") {
            Err(build_error(StatusCode::Error, "model unavailable"))
        } else {
            Ok(AssistantMessage::with_tool_calls(
                "",
                vec![ToolCall::new("call-1", "echo", "{\"value\":1}")],
            ))
        }
    });
    let mut agent = agent_with_tool(model);
    let mut session = session_on(&cp, "persist-tool-round-five");

    let error = agent
        .react_loop_invoke(&mut session, "use the tool")
        .await
        .unwrap_err();
    assert!(
        error.message().contains("model unavailable"),
        "{}",
        error.message()
    );

    // The snapshot taken after the tool round has to be there: a fresh agent
    // resumes from it and sees the assistant tool call plus its result.
    let snapshot = cp
        .recover("persist-tool-round-five")
        .await
        .unwrap()
        .expect("the completed tool round must have been saved");
    assert_eq!(
        summarize(&snapshot.messages),
        ["user:use the tool", "assistant:", "tool:{\"value\":1}"],
    );

    // …and the next turn actually consumes it.
    let model = FakeModel::new(reply_echoing_question);
    let seen = model.seen.clone();
    let mut resumed_agent = agent_with_tool(model);
    let mut resumed_session = session_on(&cp, "persist-tool-round-five");
    resumed_agent
        .react_loop_invoke(&mut resumed_session, "carry on")
        .await
        .unwrap();
    let seen = seen.lock().unwrap();
    assert_contains_in_order(
        &seen[0],
        &[
            "user:use the tool",
            "assistant:",
            "tool:{\"value\":1}",
            "user:carry on",
        ],
    );
}

#[derive(Clone, Copy)]
enum Entry {
    Invoke,
    Stream,
    SharedInvoke,
    SharedStream,
}

impl Entry {
    const ALL: [Self; 4] = [
        Self::Invoke,
        Self::Stream,
        Self::SharedInvoke,
        Self::SharedStream,
    ];

    fn shared(self) -> bool {
        matches!(self, Self::SharedInvoke | Self::SharedStream)
    }

    async fn run(
        self,
        agent: &mut ReActAgent,
        session: &mut Session,
        query: &str,
    ) -> Result<serde_json::Value, BaseError> {
        match self {
            Self::Invoke => agent.react_loop_invoke(session, query).await,
            Self::Stream => agent.react_loop_stream(session, query).await,
            Self::SharedInvoke => {
                agent
                    .react_loop_invoke_shared_session(session, query, Default::default())
                    .await
            }
            Self::SharedStream => {
                agent
                    .react_loop_stream_shared_session(session, query, Default::default())
                    .await
            }
        }
    }
}

// 收尾也报错，分别验证两种入口的错误优先级和回调输入。
#[derive(Default)]
struct FailureRail {
    reject: Option<AgentCallbackEvent>,
    after: Arc<Mutex<Vec<serde_json::Value>>>,
}

#[async_trait]
impl AgentRail for FailureRail {
    async fn fire_mut(
        &self,
        event: AgentCallbackEvent,
        ctx: &mut AgentCallbackContext<'_>,
    ) -> Result<(), BaseError> {
        if self.reject == Some(event) {
            return Err(build_error(StatusCode::Error, "rejected"));
        }
        if event == AgentCallbackEvent::AfterInvoke {
            self.after
                .lock()
                .unwrap()
                .push(json!({"inputs":ctx.inputs, "exception":ctx.exception}));
            return Err(build_error(StatusCode::Error, "cleanup failed"));
        }
        Ok(())
    }
}

#[tokio::test]
async fn model_error_keeps_legacy_inputs_and_only_marks_shared_history() {
    for entry in Entry::ALL {
        let cp: SharedCheckpointer = Arc::new(InMemoryCheckpointer::new());
        let mut session = session_on(&cp, "failed-model");
        // 历史中有同名问题和孤立工具消息。中断清理不能顺带修复先前轮次。
        let prefix: Vec<BaseMessage> = serde_json::from_value(json!([
            {"role": "user", "content": "repeat"},
            {"role": "tool", "tool_call_id": "old", "content": "preserve"}
        ]))
        .unwrap();
        cp.save("failed-model", &SessionSnapshot::from_messages(&prefix))
            .await
            .unwrap();
        let mut agent = agent_without_tools(FakeModel::new(|_| {
            Err(build_error(StatusCode::Error, "model unavailable"))
        }));
        let rail = FailureRail::default();
        let after = rail.after.clone();
        agent.register_rail(Box::new(rail)).await.unwrap();
        let result = entry.run(&mut agent, &mut session, "repeat").await;
        let expected = if entry.shared() {
            "model unavailable"
        } else {
            "cleanup failed"
        };
        assert_eq!(result.unwrap_err().message(), expected);
        {
            let callbacks = after.lock().unwrap();
            assert_eq!(callbacks.len(), 1);
            assert_eq!(callbacks[0]["exception"], "model unavailable");
            let inputs = &callbacks[0]["inputs"];
            if entry.shared() {
                assert_eq!(inputs["query"], "repeat");
                assert!(inputs.get("messages").is_none());
            } else {
                assert!(inputs["messages"].is_array());
                assert!(inputs.get("query").is_none());
            }
        }
        let saved = cp.recover("failed-model").await.unwrap().unwrap().messages;
        assert_eq!(
            agent
                .session_context_mut("failed-model")
                .unwrap()
                .get_messages(),
            saved
        );
        if !entry.shared() {
            assert_eq!(saved, prefix);
            continue;
        }
        assert_eq!(&saved[..prefix.len()], prefix);
        assert_eq!(
            summarize(&saved[prefix.len()..]),
            [
                "user:repeat",
                "assistant:[Request interrupted by an unexpected error]"
            ]
        );
    }
}

struct EventRecorder(Arc<Mutex<Vec<AgentCallbackEvent>>>);

#[async_trait]
impl AgentRail for EventRecorder {
    async fn fire_mut(
        &self,
        event: AgentCallbackEvent,
        _: &mut AgentCallbackContext<'_>,
    ) -> Result<(), BaseError> {
        self.0.lock().unwrap().push(event);
        Ok(())
    }
}

// 旧宿主的错误详情属于业务数据，即使字段与取消标记同名，也应保留原异常路径。
fn host_error(key: &str) -> BaseError {
    build_error_full(
        StatusCode::ModelCallFailed,
        "host error",
        Default::default(),
        Some(json!({(key): "cancelled"})),
    )
}

struct FallbackRail;

#[async_trait]
impl AgentRail for FallbackRail {
    async fn on_model_exception(&self, ctx: &mut AgentCallbackContext<'_>) {
        ctx.inputs["response"] = json!({"role": "assistant", "content": "fallback"});
    }
}

#[tokio::test]
async fn legacy_model_error_details_preserve_fallback_and_stream_frames() {
    use AgentCallbackEvent::*;
    for entry in [Entry::Invoke, Entry::Stream] {
        for key in ["tool_stage", "rail_error_kind"] {
            let cp: SharedCheckpointer = Arc::new(InMemoryCheckpointer::new());
            let mut session = session_on(&cp, "host-model");
            let mut rx = session.take_stream_rx().unwrap();
            let mut agent = agent_without_tools(FakeModel::new(move |_| Err(host_error(key))));
            let events = Arc::new(Mutex::new(Vec::new()));
            agent
                .register_rail(Box::new(EventRecorder(events.clone())))
                .await
                .unwrap();
            agent.register_rail(Box::new(FallbackRail)).await.unwrap();
            let result = entry.run(&mut agent, &mut session, "query").await.unwrap();
            assert_eq!(result["output"], "fallback");
            assert_eq!(
                *events.lock().unwrap(),
                [
                    BeforeInvoke,
                    BeforeModelCall,
                    OnModelException,
                    AfterModelCall,
                    AfterInvoke,
                    InvokeCompleted
                ]
            );
            if matches!(entry, Entry::Stream) {
                for kind in ["error", "llm_output", "answer"] {
                    assert_eq!(rx.try_recv().unwrap().type_, kind);
                }
                assert!(rx.try_recv().is_err());
            }
            let saved = cp.recover("host-model").await.unwrap().unwrap();
            assert_eq!(
                summarize(&saved.messages),
                ["user:query", "assistant:fallback"]
            );
        }
    }
}

#[tokio::test]
async fn shared_or_configured_model_cancellation_bypasses_fallback() {
    for entry in Entry::ALL {
        let cp: SharedCheckpointer = Arc::new(InMemoryCheckpointer::new());
        let mut session = session_on(&cp, "explicit-cancel");
        let mut agent = agent_without_tools(FakeModel::new(|_| Err(host_error("rail_error_kind"))));
        if !entry.shared() {
            agent.configure_execution(Some(ReActExecutionOptions::default()));
        }
        agent.register_rail(Box::new(FallbackRail)).await.unwrap();
        let error = entry
            .run(&mut agent, &mut session, "query")
            .await
            .unwrap_err();
        assert!(is_cancelled_error(&error));
        let saved = cp.recover("explicit-cancel").await.unwrap().unwrap();
        assert_eq!(
            summarize(&saved.messages),
            ["user:query", "assistant:[Request cancelled by user]"]
        );
    }
}

#[test]
fn legacy_host_error_requires_no_tokio_timer() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut agent = agent_without_tools(FakeModel::new(|_| Err(host_error("tool_stage"))));
        let mut session = Session::new(None);
        session.set_checkpointer(None);
        let err = agent
            .react_loop_invoke(&mut session, "query")
            .await
            .unwrap_err();
        assert_eq!(err.message(), "host error");
    });
}

struct RejectTool;

#[async_trait]
impl AgentRail for RejectTool {
    async fn before_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        ctx.callback_error = Some(host_error("rail_error_kind"));
    }
}

#[tokio::test]
async fn legacy_tool_rejection_skips_cleanup_and_checkpoint() {
    for entry in [Entry::Invoke, Entry::Stream] {
        let cp: SharedCheckpointer = Arc::new(InMemoryCheckpointer::new());
        let mut session = session_on(&cp, "host-tool");
        let mut agent = agent_with_tool(FakeModel::new(|_| {
            Ok(AssistantMessage::with_tool_calls(
                "",
                vec![ToolCall::new("id", "echo", "{}")],
            ))
        }));
        let events = Arc::new(Mutex::new(Vec::new()));
        agent
            .register_rail(Box::new(EventRecorder(events.clone())))
            .await
            .unwrap();
        agent.register_rail(Box::new(RejectTool)).await.unwrap();
        let err = entry
            .run(&mut agent, &mut session, "query")
            .await
            .unwrap_err();
        assert_eq!(err.message(), "host error");
        assert!(!events
            .lock()
            .unwrap()
            .contains(&AgentCallbackEvent::AfterInvoke));
        assert!(cp.recover("host-tool").await.unwrap().is_none());
    }
}

const HOST_KEYS: [&str; 2] = [
    "openjiuwen.shared_model_context",
    "openjiuwen.react.cancellation",
];

struct ReadHostExtensions;

#[async_trait]
impl AgentRail for ReadHostExtensions {
    async fn before_invoke(&self, ctx: &mut AgentCallbackContext<'_>) {
        assert!(ctx
            .invocation
            .get::<tokio::sync::Mutex<openjiuwen_core::context::ModelContext>>(HOST_KEYS[0])
            .is_none());
        for key in HOST_KEYS {
            assert_eq!(ctx.invocation.get::<String>(key).unwrap().as_str(), key);
        }
        ctx.request_force_finish(json!({"output": "checked"}));
    }
}

#[tokio::test]
async fn legacy_invocation_preserves_host_extensions() {
    for streaming in [false, true] {
        let mut invocation = InvocationContext::default();
        for key in HOST_KEYS {
            invocation.insert(key, Arc::new(key.to_owned()));
        }
        let mut agent = agent_without_tools(FakeModel::new(|_| panic!("unexpected model call")));
        agent
            .register_rail(Box::new(ReadHostExtensions))
            .await
            .unwrap();
        let mut session = Session::new(None);
        let result = if streaming {
            agent
                .react_loop_stream_with_context(&mut session, "query", invocation)
                .await
        } else {
            agent
                .react_loop_invoke_with_context(&mut session, "query", invocation)
                .await
        };
        assert_eq!(result.unwrap()["output"], "checked");
    }
}

#[tokio::test]
async fn only_shared_sessions_expose_the_turn_context_to_rails() {
    use openjiuwen_core::context::ModelContext;
    type SharedContext = tokio::sync::Mutex<ModelContext>;

    struct InspectContext(bool);
    #[async_trait]
    impl AgentRail for InspectContext {
        async fn fire_mut(
            &self,
            event: AgentCallbackEvent,
            ctx: &mut AgentCallbackContext<'_>,
        ) -> Result<(), BaseError> {
            if matches!(
                event,
                AgentCallbackEvent::BeforeInvoke
                    | AgentCallbackEvent::BeforeModelCall
                    | AgentCallbackEvent::AfterInvoke
            ) {
                assert_eq!(
                    ctx.invocation.get::<SharedContext>(HOST_KEYS[0]).is_some(),
                    self.0
                );
            }
            Ok(())
        }
    }

    for entry in Entry::ALL {
        for configured in [false, true] {
            let mut agent = agent_without_tools(FakeModel::new(reply_echoing_question));
            if configured {
                agent.configure_execution(Some(ReActExecutionOptions::default()));
            }
            agent
                .register_rail(Box::new(InspectContext(entry.shared())))
                .await
                .unwrap();
            let mut session = Session::new(None);
            entry
                .run(&mut agent, &mut session, "question")
                .await
                .unwrap();
        }
    }
}

#[tokio::test]
async fn host_token_and_model_context_do_not_replace_runtime_state() {
    use openjiuwen_core::context::ModelContext;
    use tokio_util::sync::CancellationToken;

    struct HostHandles {
        token: Arc<CancellationToken>,
        context: Arc<tokio::sync::Mutex<ModelContext>>,
    }
    #[async_trait]
    impl AgentRail for HostHandles {
        async fn before_invoke(&self, ctx: &mut AgentCallbackContext<'_>) {
            let host = &mut ctx.invocation;
            assert!(Arc::ptr_eq(&host.get(HOST_KEYS[0]).unwrap(), &self.context));
            assert!(Arc::ptr_eq(&host.get(HOST_KEYS[1]).unwrap(), &self.token));
            assert!(!host.cancellation_token().is_cancelled());
        }
    }

    let handles = HostHandles {
        token: Arc::new(CancellationToken::new()),
        context: Arc::new(tokio::sync::Mutex::new(ModelContext::new("external", 5))),
    };
    handles.token.cancel();
    let mut invocation = InvocationContext::default();
    invocation.insert(HOST_KEYS[1], handles.token.clone());
    invocation.insert(HOST_KEYS[0], handles.context.clone());
    let mut agent = agent_without_tools(FakeModel::new(reply_echoing_question));
    agent.register_rail(Box::new(handles)).await.unwrap();
    let mut session = Session::new(None);
    let result = agent
        .react_loop_invoke_with_context(&mut session, "Q", invocation)
        .await
        .unwrap();
    assert_eq!(result["output"], "answer: Q");
}

#[tokio::test]
async fn legacy_checkpoint_warnings_identify_session_stage_and_cause() {
    use openjiuwen_core::store::checkpoint::Checkpointer;
    if log::STATIC_MAX_LEVEL < log::LevelFilter::Warn {
        return;
    }

    struct BrokenStore;
    #[async_trait]
    impl Checkpointer for BrokenStore {
        async fn save(&self, _: &str, _: &SessionSnapshot) -> Result<(), BaseError> {
            Err(build_error(StatusCode::SessionError, "backend offline"))
        }

        async fn recover(&self, _: &str) -> Result<Option<SessionSnapshot>, BaseError> {
            Ok(None)
        }

        async fn clear(&self, _: &str) -> Result<(), BaseError> {
            Ok(())
        }
    }

    // 只采集本用例的告警，避免并行用例的存储日志影响断言。
    struct Warnings(Mutex<Vec<String>>);
    impl log::Log for Warnings {
        fn enabled(&self, metadata: &log::Metadata) -> bool {
            metadata.level() == log::Level::Warn
        }

        fn log(&self, record: &log::Record) {
            if self.enabled(record.metadata()) {
                let message = record.args().to_string();
                if message.contains("session warn-probe") {
                    self.0.lock().unwrap().push(message);
                }
            }
        }

        fn flush(&self) {}
    }
    static WARNINGS: Warnings = Warnings(Mutex::new(Vec::new()));
    log::set_logger(&WARNINGS).unwrap();
    let previous = log::max_level();
    log::set_max_level(log::LevelFilter::Warn);
    for entry in Entry::ALL {
        let cp: SharedCheckpointer = Arc::new(BrokenStore);
        let mut session = session_on(&cp, "warn-probe");
        let mut agent = agent_with_tool(FakeModel::new(|messages| {
            if messages.iter().any(|msg| msg.role == "tool") {
                return Ok(AssistantMessage::new("done"));
            }
            Ok(AssistantMessage::with_tool_calls(
                "",
                vec![ToolCall::new("one", "echo", "{}")],
            ))
        }));
        let result = entry.run(&mut agent, &mut session, "query").await.unwrap();
        assert_eq!(result["output"], "done");
        let warnings = std::mem::take(&mut *WARNINGS.0.lock().unwrap());
        if entry.shared() {
            assert!(warnings.is_empty());
        } else {
            assert_eq!(warnings, ["tool round", "answer"].map(|stage| format!(
                "checkpointer save ({stage}) failed for session warn-probe: checkpointer save failed for session warn-probe: backend offline"
            )));
        }
    }
    log::set_max_level(previous);
}

#[tokio::test]
async fn ordinary_termination_keeps_model_hooks_stream_error_and_history() {
    use AgentCallbackEvent::*;
    for entry in Entry::ALL {
        let cp: SharedCheckpointer = Arc::new(InMemoryCheckpointer::new());
        let mut session = session_on(&cp, "terminated");
        let mut rx = session.take_stream_rx().unwrap();
        let mut agent = agent_without_tools(FakeModel::new(|_| {
            Err(terminate(StatusCode::Error, "done"))
        }));
        let events = Arc::new(Mutex::new(Vec::new()));
        agent
            .register_rail(Box::new(EventRecorder(events.clone())))
            .await
            .unwrap();
        let error = entry
            .run(&mut agent, &mut session, "question")
            .await
            .unwrap_err();
        assert!(error.is_termination());
        assert!(!is_cancelled_error(&error));
        assert_eq!(
            *events.lock().unwrap(),
            [
                BeforeInvoke,
                BeforeModelCall,
                OnModelException,
                AfterModelCall,
                AfterInvoke
            ]
        );
        if matches!(entry, Entry::Stream | Entry::SharedStream) {
            assert_eq!(rx.try_recv().unwrap().type_, "error");
            assert!(rx.try_recv().is_err());
        }
        let saved = cp.recover("terminated").await.unwrap();
        if entry.shared() {
            assert_eq!(
                summarize(&saved.unwrap().messages),
                [
                    "user:question",
                    "assistant:[Request interrupted by an unexpected error]"
                ]
            );
        } else {
            assert!(saved.is_none());
        }
    }
    // 相同状态码或文本也可能来自普通宿主终止。
    assert!(!is_cancelled_error(&runner_terminate(
        "ReAct invocation cancelled",
        StatusCode::RunnerTerminationError
    )));
}

#[tokio::test]
async fn assistant_metadata_is_kept_only_for_shared_sessions() {
    for entry in [Entry::Invoke, Entry::SharedInvoke] {
        let cp: SharedCheckpointer = Arc::new(InMemoryCheckpointer::new());
        let mut session = session_on(&cp, "metadata");
        let mut agent = agent_without_tools(FakeModel::new(|_| {
            let mut message = AssistantMessage::new("answer");
            message.name = Some("provider".into());
            message.metadata = Some(json!({"trace":"hello"}));
            message.reasoning_content = Some("reason".into());
            Ok(message)
        }));
        entry
            .run(&mut agent, &mut session, "question")
            .await
            .unwrap();
        let saved = cp.recover("metadata").await.unwrap().unwrap();
        let reply = &saved.messages[1];
        assert_eq!(reply.name.as_deref(), entry.shared().then_some("provider"));
        assert_eq!(
            reply.metadata,
            entry.shared().then(|| json!({"trace":"hello"}))
        );
        assert_eq!(reply.reasoning_content.as_deref(), Some("reason"));
    }
}

struct CancelSecondTool;

#[async_trait]
impl AgentRail for CancelSecondTool {
    async fn before_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        if ctx.inputs["tool_args"]["value"] == 2 {
            ctx.invocation.cancellation_token().cancel();
            std::future::pending::<()>().await;
        }
    }
}

#[tokio::test]
async fn cancellation_drops_partial_tool_block_even_with_duplicate_call_ids() {
    for streaming in [false, true] {
        let cp: SharedCheckpointer = Arc::new(InMemoryCheckpointer::new());
        let mut session = session_on(&cp, "cancelled-tool");
        let mut agent = agent_with_tool(FakeModel::new(|_| {
            Ok(AssistantMessage::with_tool_calls(
                "",
                vec![
                    ToolCall::new("same", "echo", r#"{"value":1}"#),
                    ToolCall::new("same", "echo", r#"{"value":2}"#),
                ],
            ))
        }));
        agent
            .register_rail(Box::new(CancelSecondTool))
            .await
            .unwrap();
        let result = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            if streaming {
                agent.react_loop_stream(&mut session, "use tools").await
            } else {
                agent.react_loop_invoke(&mut session, "use tools").await
            }
        })
        .await
        .expect("in-flight tool cancellation must reach cleanup");
        let error = result.unwrap_err();
        assert!(error.is_termination());
        assert!(is_cancelled_error(&error));
        let saved = cp
            .recover("cancelled-tool")
            .await
            .unwrap()
            .unwrap()
            .messages;
        assert_eq!(
            agent
                .session_context_mut("cancelled-tool")
                .unwrap()
                .get_messages(),
            saved
        );
        assert_eq!(
            summarize(&saved),
            ["user:use tools", "assistant:[Request cancelled by user]"]
        );
    }
}

#[tokio::test]
async fn host_can_retain_tool_facts_to_reconcile_interrupted_turns() {
    for streaming in [false, true] {
        let cp: SharedCheckpointer = Arc::new(InMemoryCheckpointer::new());
        let mut session = session_on(&cp, "retain");
        let mut agent = agent_with_tool(FakeModel::new(|_| {
            Ok(AssistantMessage::with_tool_calls(
                "",
                vec![
                    ToolCall {
                        index: Some(0),
                        ..ToolCall::new("completed", "echo", r#"{"value":1}"#)
                    },
                    ToolCall {
                        index: Some(1),
                        ..ToolCall::new("pending", "echo", r#"{"value":2}"#)
                    },
                ],
            ))
        }));
        let mut options = ReActExecutionOptions::default();
        options.retain_tool_facts_on_abort = true;
        agent.configure_execution(Some(options));
        agent
            .register_rail(Box::new(CancelSecondTool))
            .await
            .unwrap();
        let result = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            if streaming {
                agent.react_loop_stream(&mut session, "use tools").await
            } else {
                agent.react_loop_invoke(&mut session, "use tools").await
            }
        })
        .await
        .unwrap();
        assert!(result.unwrap_err().is_termination());
        let saved = cp.recover("retain").await.unwrap().unwrap().messages;
        assert_eq!(
            summarize(&saved),
            [
                "user:use tools",
                "assistant:",
                r#"tool:{"value":1}"#,
                "assistant:[Request cancelled by user]"
            ]
        );
        assert_eq!(saved[1].tool_calls.as_ref().unwrap().len(), 2);
        assert_eq!(saved[2].tool_call_id.as_deref(), Some("completed"));
    }
}

#[tokio::test]
async fn rejected_query_skips_after_invoke_and_never_reaches_history() {
    for entry in Entry::ALL {
        let cp: SharedCheckpointer = Arc::new(InMemoryCheckpointer::new());
        let mut session = session_on(&cp, "rejected");
        let mut agent = agent_without_tools(FakeModel::new(|_| panic!("model should not run")));
        let rail = FailureRail {
            reject: Some(AgentCallbackEvent::BeforeInvoke),
            ..Default::default()
        };
        let after = rail.after.clone();
        agent.register_rail(Box::new(rail)).await.unwrap();
        let result = entry.run(&mut agent, &mut session, "private").await;
        assert!(result.unwrap_err().message().contains("rejected"));
        assert!(after.lock().unwrap().is_empty());
        assert!(cp.recover("rejected").await.unwrap().is_none());
        assert!(agent
            .session_context_mut("rejected")
            .unwrap()
            .get_messages()
            .is_empty());
    }
}

#[tokio::test]
async fn tool_callback_failure_only_finalizes_a_shared_turn() {
    for entry in Entry::ALL {
        let cp: SharedCheckpointer = Arc::new(InMemoryCheckpointer::new());
        let mut session = session_on(&cp, "failed-tool");
        let mut agent = agent_with_tool(FakeModel::new(|_| {
            Ok(AssistantMessage::with_tool_calls(
                "",
                vec![ToolCall::new("call-1", "echo", r#"{"value":1}"#)],
            ))
        }));
        let rail = FailureRail {
            reject: Some(AgentCallbackEvent::BeforeToolCall),
            ..Default::default()
        };
        let after = rail.after.clone();
        agent.register_rail(Box::new(rail)).await.unwrap();
        let result = entry.run(&mut agent, &mut session, "tool").await;
        assert!(result.unwrap_err().message().contains("rejected"));
        let saved = cp.recover("failed-tool").await.unwrap();
        let history = agent
            .session_context_mut("failed-tool")
            .unwrap()
            .get_messages();
        let callbacks = after.lock().unwrap();
        if entry.shared() {
            assert_eq!(callbacks.len(), 1);
            assert_eq!(callbacks[0]["inputs"]["query"], "tool");
            assert_eq!(callbacks[0]["exception"], "rejected");
            assert_eq!(history, saved.unwrap().messages);
            assert_eq!(
                summarize(history),
                [
                    "user:tool",
                    "assistant:[Request interrupted by an unexpected error]"
                ]
            );
        } else {
            assert!(callbacks.is_empty());
            assert!(saved.is_none());
            assert!(history.is_empty());
        }
    }
}

struct StopOn(AgentCallbackEvent);

#[async_trait]
impl AgentRail for StopOn {
    async fn fire_mut(
        &self,
        event: AgentCallbackEvent,
        ctx: &mut AgentCallbackContext<'_>,
    ) -> Result<(), BaseError> {
        if event == self.0 {
            ctx.request_force_finish(json!({"output": "halt", "result_type": "stopped"}));
        }
        Ok(())
    }
}

#[tokio::test]
async fn forced_stop_before_model_only_saves_the_shared_turn() {
    for entry in Entry::ALL {
        let cp: SharedCheckpointer = Arc::new(InMemoryCheckpointer::new());
        let mut session = session_on(&cp, "stop-model");
        let mut agent = agent_without_tools(FakeModel::new(|_| panic!("model must not run")));
        agent
            .register_rail(Box::new(StopOn(AgentCallbackEvent::BeforeModelCall)))
            .await
            .unwrap();
        let result = entry.run(&mut agent, &mut session, "stop").await.unwrap();
        assert_eq!(result["output"], "halt");
        let saved = cp.recover("stop-model").await.unwrap();
        if entry.shared() {
            assert_eq!(summarize(&saved.unwrap().messages), ["user:stop"]);
        } else {
            assert!(saved.is_none());
        }
    }
}

#[tokio::test]
async fn forced_stop_preserves_only_completed_tool_pairs() {
    for entry in Entry::ALL {
        let cp: SharedCheckpointer = Arc::new(InMemoryCheckpointer::new());
        let mut session = session_on(&cp, "stop-tool");
        let mut rx = session.take_stream_rx().unwrap();
        let mut agent = agent_with_tool(FakeModel::new(|_| {
            Ok(AssistantMessage::with_tool_calls(
                "",
                vec![
                    ToolCall::new("executed", "echo", r#"{"value":1}"#),
                    ToolCall::new("pending", "echo", r#"{"value":2}"#),
                ],
            ))
        }));
        agent
            .register_rail(Box::new(StopOn(AgentCallbackEvent::AfterToolCall)))
            .await
            .unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        agent
            .register_rail(Box::new(EventRecorder(events.clone())))
            .await
            .unwrap();
        let result = entry.run(&mut agent, &mut session, "stop").await.unwrap();
        let count = |event| {
            events
                .lock()
                .unwrap()
                .iter()
                .filter(|&&e| e == event)
                .count()
        };
        assert_eq!(count(AgentCallbackEvent::AfterToolCall), 1);
        assert_eq!(
            count(AgentCallbackEvent::BeforeToolCall),
            if entry.shared() { 1 } else { 2 }
        );
        let mut answers = vec![];
        while let Ok(frame) = rx.try_recv() {
            if frame.type_ == "answer" {
                answers.push(frame.payload);
            }
        }
        assert_eq!(
            answers,
            if matches!(entry, Entry::SharedStream) {
                vec![result]
            } else {
                vec![]
            }
        );
        let saved = cp.recover("stop-tool").await.unwrap();
        if !entry.shared() {
            assert!(saved.is_none());
            assert!(agent
                .session_context_mut("stop-tool")
                .unwrap()
                .get_messages()
                .is_empty());
            continue;
        }
        let saved = saved.unwrap().messages;
        assert_eq!(
            summarize(&saved),
            ["user:stop", "assistant:", r#"tool:{"value":1}"#]
        );
        let calls = saved[1].tool_calls.as_ref().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].id.as_deref(), Some("executed"));
        assert_eq!(saved[2].tool_call_id, calls[0].id);
    }
}
