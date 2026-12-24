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
//! Everything here is observed through the fake model's `messages` argument —
//! what the agent actually sends — which is the only place the loss is visible
//! from outside.

use std::{
    pin::Pin,
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use futures::Stream;
use openjiuwen_core::{
    agents::rail::{AgentCallbackContext, AgentRail},
    agents::{AgentCard, BaseAgent, ReActAgent},
    common::exception::{build_error, BaseError, StatusCode},
    models::{
        AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
        ModelClientConfig, ToolCall,
    },
    session::{create_agent_session, OutputSchema, Session},
    store::checkpoint::{inmemory::InMemoryCheckpointer, SharedCheckpointer},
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
    assert_contains_in_order(
        &snapshot.messages,
        &["user:use the tool", "assistant:", "tool:{\"value\":1}"],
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
