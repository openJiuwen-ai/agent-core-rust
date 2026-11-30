//! Unit tests for `duplex_team`.

use super::progress::progress_for_frame;
use super::*;
use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::sync::Mutex;
use std::time::Duration;

use futures::StreamExt;
use serde_json::json;

use crate::controller::schema::controller_output::ControllerOutputPayload;
use crate::controller::schema::data_frame::DataFrame;
use crate::duplexagent::duplex_controller::StreamFrame;
use crate::duplexagent::scheduler::duplex_task_executor::DuplexTaskExecutor;
use crate::multi_agent::team_runtime::TeamRuntime;
use crate::multi_agent_bridge::{TeamAgentExecutor, TeamEvent, TeamEventPayload, TeamEvents};
use crate::runner::duplex_turns::{
    DuplexTurnContext, DuplexTurnExecutor, DuplexTurnRegistry, DuplexTurnStartRequest,
};
use crate::runner::ResourceMgr;
use crate::session::stream::StreamMode;
use crate::session::{SessionApi, TaskScopedAgentSessionApi};
use crate::agent_base::react_config::ReActConfig;
use tokio::sync::RwLock as TokioRwLock;

fn runtime_config() -> ReactRuntimeConfig {
    let mut rc = ReActConfig::new();
    rc.configure_model_client("OpenAI", "key", "https://x/v1", "m", false);
    ReactRuntimeConfig::new(rc, "system prompt")
}

fn card(id: &str) -> AgentCard {
    AgentCard::new(id, id, "duplex team agent")
}

struct EchoExecutor {
    sessions: Arc<Mutex<Vec<String>>>,
    delay: Duration,
}

#[async_trait]
impl DuplexTaskExecutor for EchoExecutor {
    async fn execute_ability(
        &self,
        _task_id: &str,
        session: Arc<TaskScopedAgentSessionApi>,
    ) -> Result<Vec<crate::controller::schema::controller_output::ControllerOutputChunk>, String>
    {
        self.sessions
            .lock()
            .expect("sessions lock")
            .push(session.session_id().to_string());
        tokio::time::sleep(self.delay).await;
        Ok(vec![
            crate::controller::schema::controller_output::ControllerOutputChunk::new(
                0,
                ControllerOutputPayload::task_completion(vec![DataFrame::text("echo-result")]),
            )
            .with_last_chunk(),
        ])
    }
}

#[tokio::test]
async fn supervisor_exposes_communicable_mixin_and_worker_does_not() {
    let mut supervisor = DuplexTeamAgent::new_supervisor(card("sup"), runtime_config(), None)
        .await
        .expect("supervisor builds");
    let state = supervisor.mixin_state_mut().expect("mixin state");
    assert!(
        state.downcast_mut::<CommunicableAgent>().is_some(),
        "supervisor must expose CommunicableAgent for TeamRuntime auto-bind"
    );

    let mut worker = DuplexTeamAgent::new_worker(card("worker"), runtime_config(), None)
        .await
        .expect("worker builds");
    assert!(
        worker.mixin_state_mut().is_none(),
        "workers do not need the communicable mixin"
    );
}

#[tokio::test]
async fn invoke_result_and_stream_share_the_controller_path() {
    let agent = DuplexTeamAgent::new_supervisor(card("sup"), runtime_config(), None)
        .await
        .expect("agent builds");
    let seen = Arc::new(Mutex::new(Vec::new()));
    agent
        .inner()
        .controller()
        .add_task_executor(
            "react",
            Arc::new(EchoExecutor {
                sessions: Arc::clone(&seen),
                delay: Duration::ZERO,
            }),
        )
        .await;

    let value = agent
        .invoke_shared(json!({"query": "hi"}), Session::new(Some("turn-invoke")))
        .await
        .expect("invoke");
    assert!(
        value.to_string().contains("echo-result"),
        "invoke result carries the controller output: {value}"
    );

    let mut frames = agent
        .inner()
        .stream_via_controller(
            json!({"query": "hi"}),
            &Session::new(Some("turn-stream")),
            Some(vec![StreamMode::Output]),
        )
        .await
        .expect("stream opens");
    let mut chunks = Vec::new();
    loop {
        match frames.next().await {
            Ok(Some(chunk)) => chunks.push(chunk),
            Ok(None) => break,
            Err(error) => panic!("duplex stream error: {}", error.message()),
        }
    }
    assert!(
        chunks.iter().any(|chunk| serde_json::to_string(chunk)
            .unwrap_or_default()
            .contains("echo-result")),
        "stream exposes the controller output: {chunks:?}"
    );

    let sessions = seen.lock().expect("sessions lock").clone();
    assert!(sessions.contains(&"turn-invoke".to_string()));
    assert!(sessions.contains(&"turn-stream".to_string()));
}

#[tokio::test]
async fn prebuilt_duplex_agent_fits_a_sync_agent_factory() {
    // `DuplexReActAgent::new` is async, but `AgentFactory` is sync. Build
    // the agent once, then let the sync factory clone the Arc into a fresh
    // wrapper per call (the P0.2 provider workaround).
    let inner = DuplexReActAgent::new(card("sup"), runtime_config(), None)
        .await
        .expect("duplex agent builds");
    let factory: crate::agent_base::base_agent::AgentFactory = {
        let inner = Arc::clone(&inner);
        Arc::new(move || Box::new(DuplexTeamAgent::from_arc(Arc::clone(&inner), true)))
    };

    let mut first = factory();
    let mut second = factory();
    assert!(first
        .mixin_state_mut()
        .and_then(|state| state.downcast_mut::<CommunicableAgent>())
        .is_some());
    assert!(second
        .mixin_state_mut()
        .and_then(|state| state.downcast_mut::<CommunicableAgent>())
        .is_some());
}

#[tokio::test]
async fn concurrent_turns_on_one_duplex_agent_are_isolated() {
    let agent = Arc::new(
        DuplexTeamAgent::new_supervisor(card("sup"), runtime_config(), None)
            .await
            .expect("agent builds"),
    );
    let seen = Arc::new(Mutex::new(Vec::new()));
    agent
        .inner()
        .controller()
        .add_task_executor(
            "react",
            Arc::new(EchoExecutor {
                sessions: Arc::clone(&seen),
                delay: Duration::from_millis(50),
            }),
        )
        .await;

    let first = {
        let agent = Arc::clone(&agent);
        async move {
            agent
                .invoke_shared(json!({"query": "q1"}), Session::new(Some("conv#turn-1")))
                .await
        }
    };
    let second = {
        let agent = Arc::clone(&agent);
        async move {
            agent
                .invoke_shared(json!({"query": "q2"}), Session::new(Some("conv#turn-2")))
                .await
        }
    };
    let (first_result, second_result) = tokio::join!(first, second);
    first_result.expect("first turn");
    second_result.expect("second turn");

    let mut sessions = seen.lock().expect("sessions lock").clone();
    sessions.sort();
    assert_eq!(
        sessions,
        vec!["conv#turn-1".to_string(), "conv#turn-2".to_string()],
        "per-turn sessions of one conversation stay isolated"
    );
}

#[tokio::test]
async fn worker_invoke_returns_a_single_result() {
    let agent = DuplexTeamAgent::new_worker(card("worker"), runtime_config(), None)
        .await
        .expect("worker builds");
    let seen = Arc::new(Mutex::new(Vec::new()));
    agent
        .inner()
        .controller()
        .add_task_executor(
            "react",
            Arc::new(EchoExecutor {
                sessions: Arc::clone(&seen),
                delay: Duration::ZERO,
            }),
        )
        .await;

    let value = agent
        .invoke_shared(
            json!({"query": "worker task"}),
            Session::new(Some("worker-turn")),
        )
        .await
        .expect("worker invoke");
    assert!(value.to_string().contains("echo-result"));
    assert_eq!(
        seen.lock().expect("sessions lock").as_slice(),
        ["worker-turn".to_string()]
    );
}

/// End-to-end P0.4: a `HierarchicalMsgbusTeam` dispatches a turn through
/// the global runner bridge to the duplex supervisor wrapper; the wrapper's
/// controller runs a fake executor and returns the result to the team.
#[tokio::test]
async fn duplex_supervisor_answers_a_team_turn_end_to_end() {
    use crate::multi_agent::team::BaseTeam;
    use crate::multi_agent::teams::{HierarchicalMsgbusTeam, HierarchicalTeamConfig};
    use crate::multi_agent::TeamCard;

    let _ = crate::runner::Runner::global();
    let supervisor_id = "duplex-sup-e2e";
    let inner = DuplexReActAgent::new(card(supervisor_id), runtime_config(), None)
        .await
        .expect("duplex supervisor builds");
    let seen = Arc::new(Mutex::new(Vec::new()));
    inner
        .controller()
        .add_task_executor(
            "react",
            Arc::new(EchoExecutor {
                sessions: Arc::clone(&seen),
                delay: Duration::ZERO,
            }),
        )
        .await;
    let factory: crate::agent_base::base_agent::AgentFactory = {
        let inner = Arc::clone(&inner);
        Arc::new(move || Box::new(DuplexTeamAgent::from_arc(Arc::clone(&inner), true)))
    };

    let team_card = TeamCard::new("duplex-team-e2e", "duplex-team-e2e", "duplex e2e");
    let mut team =
        HierarchicalMsgbusTeam::new(team_card, HierarchicalTeamConfig::new(card(supervisor_id)));
    team.add_agent(card(supervisor_id), factory)
        .await
        .expect("register duplex supervisor");

    let result = team
        .invoke_shared(json!({"conversation_id": "conv-e2e"}), None, Some(5.0))
        .await
        .expect("team turn");
    assert!(
        result.to_string().contains("echo-result"),
        "team returns the duplex supervisor result: {result}"
    );
    assert_eq!(
        seen.lock().expect("sessions lock").as_slice(),
        ["conv-e2e".to_string()],
        "team session reaches the duplex controller"
    );
}

struct StubExecutor {
    calls: Arc<Mutex<Vec<(String, Option<String>)>>>,
    response: Value,
}

#[async_trait]
impl TeamAgentExecutor for StubExecutor {
    async fn run_agent(
        &self,
        agent_id: &str,
        _inputs: Value,
        session: Option<Session>,
    ) -> Result<Value, BaseError> {
        self.calls.lock().expect("calls lock").push((
            agent_id.to_string(),
            session
                .as_ref()
                .map(|session| session.get_session_id().to_string()),
        ));
        Ok(self.response.clone())
    }
}

struct StubEvents;

#[async_trait]
impl TeamEvents for StubEvents {
    async fn emit(&self, _event: TeamEvent, _payload: TeamEventPayload) {}
}

/// P2.1/P2.2: a duplex supervisor agent-card call reaches the team's P2P
/// manager, which sends through the runtime to the worker executor.
#[tokio::test]
async fn p2p_dispatch_adapter_routes_agent_cards_through_the_team_runtime() {
    let executor = Arc::new(StubExecutor {
        calls: Arc::new(Mutex::new(Vec::new())),
        response: json!({"output": "worker-ok"}),
    });
    let runtime = TeamRuntime::new_with_ports(
        None,
        Some(Arc::clone(&executor) as Arc<dyn TeamAgentExecutor>),
        Some(Arc::new(StubEvents) as Arc<dyn TeamEvents>),
    );
    runtime
        .register_agent_with(
            card("worker"),
            Arc::new(|| panic!("provider must not be called by the stub executor")),
            Some(Arc::new(TokioRwLock::new(ResourceMgr::new()))),
        )
        .await
        .expect("register worker");

    let mut comm = CommunicableAgent::new();
    comm.bind_runtime(&runtime, "supervisor");
    let mut p2p = P2PAbilityManager::with_max_parallel_sub_agents(comm, 2);
    p2p.add(card("worker"));
    let dispatch = P2PDuplexDispatch {
        p2p: Arc::new(tokio::sync::RwLock::new(p2p)),
    };

    let session = Session::with_agent(Some("sess-1"), "supervisor");
    let entry = dispatch
        .dispatch_agent_tool(&ToolCall::new("c1", "worker", "{}"), Some(&session), None)
        .await
        .expect("agent-card dispatch");
    assert_eq!(entry.result["output"], "worker-ok");
    let calls = executor.calls.lock().expect("calls lock");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "worker");
    let worker_session = calls[0].1.as_deref().expect("worker session id");
    assert_ne!(
        worker_session, "sess-1",
        "worker must not share the supervisor session"
    );
    assert!(
        uuid::Uuid::parse_str(worker_session).is_ok(),
        "{worker_session}"
    );
}

/// P2.3: the supervisor runtime config carries the model settings + system
/// prompt directly (the duplex loop never calls `prompt_builder`).
#[test]
fn supervisor_runtime_config_applies_model_and_prompt() {
    let client = ModelClientConfig::new("OpenAI", "key", "https://x/v1");
    let request = ModelRequestConfig::new("test-model");
    let config = supervisor_runtime_config(&client, &request, "you are the supervisor", 7);
    assert_eq!(config.system_prompt(), "you are the supervisor");
    assert_eq!(config.react_config().max_iterations, 7);
    assert_eq!(config.react_config().model_name, "test-model");
    let embedded = config
        .react_config()
        .model_client_config
        .as_ref()
        .expect("model client config");
    assert_eq!(embedded.api_base, "https://x/v1");
    assert_eq!(embedded.api_key, "key");
}

/// P2.1/P2.2: a supervisor pre-built with workers keeps its P2P dispatch
/// state when the sync factory wraps the shared inner agent; a runtime
/// bound wrapper's invoke refreshes the link, so an agent-card call still
/// reaches the team runtime. Plain tools stay on the duplex manager.
#[tokio::test]
async fn prebuilt_supervisor_keeps_p2p_dispatch_through_the_sync_factory() {
    use crate::tools::ToolCard;

    let executor = Arc::new(StubExecutor {
        calls: Arc::new(Mutex::new(Vec::new())),
        response: json!({"output": "worker-ok"}),
    });
    let runtime = TeamRuntime::new_with_ports(
        None,
        Some(Arc::clone(&executor) as Arc<dyn TeamAgentExecutor>),
        Some(Arc::new(StubEvents) as Arc<dyn TeamEvents>),
    );
    runtime
        .register_agent_with(
            card("worker"),
            Arc::new(|| panic!("provider must not be called by the stub executor")),
            Some(Arc::new(TokioRwLock::new(ResourceMgr::new()))),
        )
        .await
        .expect("register worker");

    let template = DuplexTeamAgent::new_supervisor_with_workers(
        card("sup"),
        runtime_config(),
        None,
        &[card("worker")],
        2,
    )
    .await
    .expect("supervisor builds");
    let inner = Arc::clone(template.inner());
    let p2p = template.p2p_handle().expect("P2P state");
    inner
        .controller()
        .add_task_executor(
            "react",
            Arc::new(EchoExecutor {
                sessions: Arc::new(Mutex::new(Vec::new())),
                delay: Duration::ZERO,
            }),
        )
        .await;
    assert!(
        p2p.read().await.has_agent_card("worker"),
        "worker card is registered with the P2P manager"
    );
    assert!(
        !p2p.read().await.has_agent_card("plain"),
        "ordinary tools are not agent cards"
    );
    inner
        .add_tool_shared(ToolCard::new("plain", "plain", "plain tool"))
        .await
        .expect("plain tool card");
    let tool_names: Vec<String> = AbilityManager::list_tool_info(inner.duplex_ability_manager())
        .into_iter()
        .map(|info| info.name)
        .collect();
    assert!(tool_names.contains(&"worker".to_string()));
    assert!(tool_names.contains(&"plain".to_string()));

    // Exactly what the sync factory body does: wrap the shared inner agent
    // and carry the P2P state into every runtime-created wrapper.
    let mut supervisor =
        DuplexTeamAgent::from_arc_with_p2p(Arc::clone(&inner), true, Some(Arc::clone(&p2p)));
    // `TeamRuntime::wrap_provider` binds the mixin; simulate the same bind
    // on the runtime-created wrapper.
    supervisor
        .mixin_state_mut()
        .and_then(|state| state.downcast_mut::<CommunicableAgent>())
        .expect("supervisor mixin")
        .bind_runtime(&runtime, "supervisor");

    supervisor
        .invoke_shared(json!({"query": "hello"}), Session::new(Some("sup-turn")))
        .await
        .expect("supervisor turn");

    let entry = p2p
        .read()
        .await
        .execute_single_tool_call(
            &ToolCall::new("c1", "worker", "{}"),
            Some(&Session::with_agent(Some("worker-sess"), "sup")),
            None,
        )
        .await
        .expect("P2P dispatch after invoke");
    assert_eq!(entry.result["output"], "worker-ok");

    // The same split through the agent's real tool-batch entry: an agent
    // card is intercepted by the dispatch hook, an ordinary tool falls
    // through to the local (DuplexAbilityManager) path.
    let ctx = crate::agent_base::rail::AgentCallbackContext::new();
    let entries = inner
        .execute_tools(
            &ctx,
            &[
                ToolCall::new("c2", "worker", "{}"),
                ToolCall::new("c3", "plain", "{}"),
            ],
            Some(&Session::with_agent(Some("agent-sess"), "sup")),
            None,
        )
        .await;
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].result["output"], "worker-ok");
    assert_ne!(
        entries[1].result["output"], "worker-ok",
        "ordinary tools must not be routed through the P2P hook"
    );
    let calls = executor.calls.lock().expect("calls lock").clone();
    assert_eq!(calls.len(), 2);
    assert!(
        calls.iter().all(|(agent, _)| agent == "worker"),
        "only agent-card calls reach the P2P hook: {calls:?}"
    );
    let session_ids: Vec<&str> = calls
        .iter()
        .map(|(_, session)| session.as_deref().expect("worker session id"))
        .collect();
    assert!(
        session_ids
            .iter()
            .all(|id| uuid::Uuid::parse_str(id).is_ok()),
        "{session_ids:?}"
    );
    assert_ne!(
        session_ids[0], session_ids[1],
        "each dispatch gets its own session"
    );
}

struct GatedExecutor {
    calls: Arc<Mutex<Vec<String>>>,
    started: Arc<tokio::sync::Semaphore>,
    release: Arc<tokio::sync::Semaphore>,
}

#[async_trait]
impl DuplexTaskExecutor for GatedExecutor {
    async fn execute_ability(
        &self,
        _task_id: &str,
        session: Arc<TaskScopedAgentSessionApi>,
    ) -> Result<Vec<crate::controller::schema::controller_output::ControllerOutputChunk>, String>
    {
        self.calls
            .lock()
            .expect("calls lock")
            .push(session.session_id().to_string());
        self.started.add_permits(1);
        let permit = self
            .release
            .acquire()
            .await
            .map_err(|error| error.to_string())?;
        permit.forget();
        Ok(vec![
            crate::controller::schema::controller_output::ControllerOutputChunk::new(
                0,
                ControllerOutputPayload::task_completion(vec![DataFrame::text("done")]),
            )
            .with_last_chunk(),
        ])
    }
}

/// P2.4: `send_input` publishes an additional query onto a running
/// supervisor turn; the controller accepts it on the same session and runs
/// a second task without cancelling the first.
#[tokio::test]
async fn send_input_reaches_a_running_supervisor_turn() {
    let agent = Arc::new(
        DuplexTeamAgent::new_supervisor(card("sup"), runtime_config(), None)
            .await
            .expect("supervisor builds"),
    );
    let calls = Arc::new(Mutex::new(Vec::new()));
    let started = Arc::new(tokio::sync::Semaphore::new(0));
    let release = Arc::new(tokio::sync::Semaphore::new(0));
    agent
        .inner()
        .controller()
        .add_task_executor(
            "react",
            Arc::new(GatedExecutor {
                calls: Arc::clone(&calls),
                started: Arc::clone(&started),
                release: Arc::clone(&release),
            }),
        )
        .await;

    let first = {
        let agent = Arc::clone(&agent);
        tokio::spawn(async move {
            agent
                .invoke_shared(json!({"query": "first"}), Session::new(Some("conv-input")))
                .await
        })
    };
    let permit = tokio::time::timeout(Duration::from_secs(5), started.acquire())
        .await
        .expect("first task started")
        .expect("started semaphore");
    permit.forget();

    agent
        .send_input(
            json!({"query": "second"}),
            &Session::new(Some("conv-input")),
        )
        .await
        .expect("supervisor accepts additional input");
    // Let the first task finish so the scheduler can pick up the second
    // (parallel session queries are on by default, but the schedule loop
    // ticks once per second).
    release.add_permits(1);
    let permit = tokio::time::timeout(Duration::from_secs(5), started.acquire())
        .await
        .expect("second task started")
        .expect("started semaphore");
    permit.forget();
    release.add_permits(1);

    let result = tokio::time::timeout(Duration::from_secs(10), first)
        .await
        .expect("first turn returned")
        .expect("first turn join")
        .expect("first turn");
    assert!(result.to_string().contains("done"), "{result}");
    let seen = calls.lock().expect("calls lock").clone();
    assert_eq!(
        seen,
        vec!["conv-input".to_string(), "conv-input".to_string()],
        "both inputs run on the supervisor turn's session"
    );
}

#[derive(Default)]
struct RecordingProgressSink {
    events: Mutex<Vec<Value>>,
}

#[async_trait]
impl DuplexProgressSink for RecordingProgressSink {
    async fn emit(&self, event: Value) {
        self.events.lock().expect("events lock").push(event);
    }
}

async fn worker_with_executor(
    id: &str,
    executor: Arc<dyn DuplexTaskExecutor>,
    progress: DuplexProgressMode,
    sink: Arc<RecordingProgressSink>,
) -> DuplexTeamAgent {
    let worker = DuplexTeamAgent::new_worker(card(id), runtime_config(), None)
        .await
        .expect("worker builds");
    worker
        .inner()
        .controller()
        .add_task_executor("react", executor)
        .await;
    worker.with_progress(progress).with_progress_sink(sink)
}

fn worker_session(session_id: &str, worker_task_id: &str, turn_id: &str) -> Session {
    let session = Session::with_agent(Some(session_id), "worker");
    let mut state = HashMap::new();
    state.insert(
        team_metadata::WORKER_TASK_ID.to_string(),
        json!(worker_task_id),
    );
    state.insert(team_metadata::TURN_ID.to_string(), json!(turn_id));
    state.insert(
        team_metadata::PARENT_TOOL_CALL_ID.to_string(),
        json!("call-1"),
    );
    session.update_state(&state).expect("session state");
    session
}

/// P3.3 mapping table: steps keeps tool/status/terminal, tokens adds
/// `llm`, off emits nothing.
#[test]
fn progress_mapping_filters_tokens_for_steps() {
    let tool_call = StreamFrame::Raw(OutputSchema::new(
        "agent_stream_event",
        0,
        json!({"type": "TOOL_CALL_START", "payload": {"tool_name": "car_control"}}),
    ));
    let (stage, payload) = progress_for_frame(DuplexProgressMode::Steps, &tool_call)
        .expect("tool_call progress");
    assert_eq!(stage, "tool_call");
    // The underlying stream event stays visible alongside the original
    // payload fields, so START and END are distinguishable.
    assert_eq!(payload["event"], "TOOL_CALL_START");
    assert_eq!(payload["tool_name"], "car_control");
    assert!(progress_for_frame(DuplexProgressMode::Off, &tool_call).is_none());

    let delta = StreamFrame::Raw(OutputSchema::new(
        "agent_stream_event",
        0,
        json!({"type": "TEXT_BLOCK_DELTA", "payload": {"text": "hi"}}),
    ));
    assert!(progress_for_frame(DuplexProgressMode::Steps, &delta).is_none());
    assert_eq!(
        progress_for_frame(DuplexProgressMode::Tokens, &delta)
            .expect("token progress")
            .0,
        "llm"
    );

    let llm = StreamFrame::Raw(OutputSchema::new(
        "llm_output",
        0,
        json!({"content": "tok"}),
    ));
    assert!(progress_for_frame(DuplexProgressMode::Steps, &llm).is_none());
    assert_eq!(
        progress_for_frame(DuplexProgressMode::Tokens, &llm)
            .expect("llm_output progress")
            .0,
        "llm"
    );

    let done = StreamFrame::Chunk(
        crate::controller::schema::controller_output::ControllerOutputChunk::new(
            0,
            ControllerOutputPayload::task_completion(vec![DataFrame::text("ok")]),
        )
        .with_last_chunk(),
    );
    assert_eq!(
        progress_for_frame(DuplexProgressMode::Steps, &done)
            .expect("terminal progress")
            .0,
        "terminal"
    );
}

struct TwoChunkExecutor;

#[async_trait]
impl DuplexTaskExecutor for TwoChunkExecutor {
    async fn execute_ability(
        &self,
        _task_id: &str,
        _session: Arc<TaskScopedAgentSessionApi>,
    ) -> Result<Vec<crate::controller::schema::controller_output::ControllerOutputChunk>, String>
    {
        Ok(vec![
            crate::controller::schema::controller_output::ControllerOutputChunk::new(
                0,
                ControllerOutputPayload::processing(vec![DataFrame::text("working")]),
            ),
            crate::controller::schema::controller_output::ControllerOutputChunk::new(
                1,
                ControllerOutputPayload::task_completion(vec![DataFrame::text("done")]),
            )
            .with_last_chunk(),
        ])
    }
}

/// P3.3/P3.4: a worker invocation emits correlated AGENT_PROGRESS events
/// and keeps token deltas out of `steps` mode.
#[tokio::test]
async fn worker_emits_correlated_progress_and_keeps_steps_token_free() {
    let sink = Arc::new(RecordingProgressSink::default());
    let worker = worker_with_executor(
        "worker-progress",
        Arc::new(TwoChunkExecutor),
        DuplexProgressMode::Steps,
        Arc::clone(&sink),
    )
    .await;
    let result = worker
        .invoke_shared(
            json!({"query": "go"}),
            worker_session("worker-sess", "wt-1", "turn-1"),
        )
        .await
        .expect("worker invoke");
    assert!(result.to_string().contains("done"), "{result}");

    let events = sink.events.lock().expect("events lock").clone();
    let terminal = events
        .iter()
        .find(|event| event["stage"] == "terminal")
        .expect("terminal progress event");
    assert_eq!(terminal["turnId"], "turn-1");
    assert_eq!(terminal["workerTaskId"], "wt-1");
    assert_eq!(terminal["parentToolCallId"], "call-1");
    assert_eq!(terminal["agentId"], "worker-progress");
    assert_eq!(terminal["sessionId"], "worker-sess");
    assert!(
        events.iter().all(|event| event["stage"] != "llm"),
        "steps mode must not emit token deltas: {events:?}"
    );
}

/// P3.2: progress off and steps return the same single P2P result.
#[tokio::test]
async fn worker_progress_off_and_steps_return_the_same_result() {
    let off = worker_with_executor(
        "worker-off",
        Arc::new(EchoExecutor {
            sessions: Arc::new(Mutex::new(Vec::new())),
            delay: Duration::ZERO,
        }),
        DuplexProgressMode::Off,
        Arc::new(RecordingProgressSink::default()),
    )
    .await;
    let steps = worker_with_executor(
        "worker-steps",
        Arc::new(EchoExecutor {
            sessions: Arc::new(Mutex::new(Vec::new())),
            delay: Duration::ZERO,
        }),
        DuplexProgressMode::Steps,
        Arc::new(RecordingProgressSink::default()),
    )
    .await;
    let off_result = off
        .invoke_shared(json!({"query": "q"}), Session::new(Some("s-off")))
        .await
        .expect("off invoke");
    let steps_result = steps
        .invoke_shared(json!({"query": "q"}), Session::new(Some("s-steps")))
        .await
        .expect("steps invoke");
    assert_eq!(off_result, steps_result);
    assert!(off_result.to_string().contains("echo-result"));
}

/// P3.4 end-to-end: `TeamRuntime::send_with_metadata` → envelope →
/// router session state → duplex worker progress.
#[tokio::test]
async fn p2p_metadata_reaches_the_duplex_worker_progress() {
    use crate::multi_agent::team::BaseTeam;
    use crate::multi_agent::teams::{HierarchicalMsgbusTeam, HierarchicalTeamConfig};
    use crate::multi_agent::TeamCard;

    let _ = crate::runner::Runner::global();
    let suffix = &uuid::Uuid::new_v4().to_string()[..8];
    let worker_id = format!("duplex-worker-{suffix}");
    let inner = DuplexReActAgent::new(card(&worker_id), runtime_config(), None)
        .await
        .expect("worker builds");
    let seen = Arc::new(Mutex::new(Vec::new()));
    inner
        .controller()
        .add_task_executor(
            "react",
            Arc::new(EchoExecutor {
                sessions: Arc::clone(&seen),
                delay: Duration::ZERO,
            }),
        )
        .await;
    let recorder = Arc::new(RecordingProgressSink::default());
    let sink: Arc<dyn DuplexProgressSink> = Arc::clone(&recorder) as Arc<dyn DuplexProgressSink>;
    let factory: crate::agent_base::base_agent::AgentFactory = {
        let inner = Arc::clone(&inner);
        let sink = Arc::clone(&sink);
        Arc::new(move || {
            Box::new(
                DuplexTeamAgent::from_arc(Arc::clone(&inner), false)
                    .with_progress(DuplexProgressMode::Steps)
                    .with_progress_sink(Arc::clone(&sink)),
            )
        })
    };

    let team_card = TeamCard::new(
        &format!("duplex-p2p-team-{suffix}"),
        &format!("duplex-p2p-team-{suffix}"),
        "p3 p2p metadata",
    );
    let mut team = HierarchicalMsgbusTeam::new(
        team_card,
        HierarchicalTeamConfig::new(card(&format!("sup-{suffix}"))),
    );
    team.add_agent(card(&worker_id), factory)
        .await
        .expect("register worker");

    let mut metadata = HashMap::new();
    metadata.insert(team_metadata::WORKER_TASK_ID.to_string(), json!("wt-e2e"));
    metadata.insert(team_metadata::TURN_ID.to_string(), json!("turn-e2e"));
    metadata.insert(
        team_metadata::PARENT_TOOL_CALL_ID.to_string(),
        json!("call-e2e"),
    );
    let result = team
        .runtime()
        .send_with_metadata(
            json!({"query": "hi"}),
            &worker_id,
            "supervisor",
            Some("sess-e2e"),
            Some(10.0),
            metadata,
        )
        .await
        .expect("P2P worker send");
    assert!(result.to_string().contains("echo-result"), "{result}");
    assert_eq!(
        seen.lock().expect("sessions lock").as_slice(),
        ["sess-e2e".to_string()]
    );

    let events = recorder.events.lock().expect("events lock").clone();
    let terminal = events
        .iter()
        .find(|event| event["stage"] == "terminal")
        .expect("terminal progress event");
    assert_eq!(terminal["workerTaskId"], "wt-e2e");
    assert_eq!(terminal["turnId"], "turn-e2e");
    assert_eq!(terminal["parentToolCallId"], "call-e2e");
    assert_eq!(terminal["agentId"], worker_id);
}

/// P3.5: a follow-up input reaches the running worker and runs a second
/// task on the same session.
#[tokio::test]
async fn steer_worker_feeds_a_running_worker() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let started = Arc::new(tokio::sync::Semaphore::new(0));
    let release = Arc::new(tokio::sync::Semaphore::new(0));
    let worker = Arc::new(
        worker_with_executor(
            "worker-steer",
            Arc::new(GatedExecutor {
                calls: Arc::clone(&calls),
                started: Arc::clone(&started),
                release: Arc::clone(&release),
            }),
            DuplexProgressMode::Steps,
            Arc::new(RecordingProgressSink::default()),
        )
        .await,
    );

    let first = {
        let worker = Arc::clone(&worker);
        tokio::spawn(async move {
            worker
                .invoke_shared(
                    json!({"query": "first"}),
                    worker_session("steer-sess", "wt-steer", "turn-steer"),
                )
                .await
        })
    };
    let permit = tokio::time::timeout(Duration::from_secs(5), started.acquire())
        .await
        .expect("first task started")
        .expect("started semaphore");
    permit.forget();

    assert!(
        list_duplex_workers()
            .iter()
            .any(|worker| worker.worker_task_id == "wt-steer"),
        "the running worker is registered for steer/cancel"
    );
    assert!(steer_worker("wt-steer", json!({"query": "more"}))
        .await
        .expect("steer accepted"));

    release.add_permits(1);
    let permit = tokio::time::timeout(Duration::from_secs(5), started.acquire())
        .await
        .expect("steer task started")
        .expect("started semaphore");
    permit.forget();
    release.add_permits(1);

    tokio::time::timeout(Duration::from_secs(10), first)
        .await
        .expect("first invoke returned")
        .expect("join")
        .expect("first invoke");
    let seen = calls.lock().expect("calls lock").clone();
    assert_eq!(
        seen,
        vec!["steer-sess".to_string(), "steer-sess".to_string()]
    );
}

async fn gated_worker(
    id: &str,
) -> (
    Arc<DuplexTeamAgent>,
    Arc<tokio::sync::Semaphore>,
    Arc<tokio::sync::Semaphore>,
) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let started = Arc::new(tokio::sync::Semaphore::new(0));
    let release = Arc::new(tokio::sync::Semaphore::new(0));
    let worker = Arc::new(
        worker_with_executor(
            id,
            Arc::new(GatedExecutor {
                calls,
                started: Arc::clone(&started),
                release: Arc::clone(&release),
            }),
            DuplexProgressMode::Steps,
            Arc::new(RecordingProgressSink::default()),
        )
        .await,
    );
    (worker, started, release)
}

struct PendingTurnExecutor;

#[async_trait]
impl DuplexTurnExecutor for PendingTurnExecutor {
    async fn run_turn(&self, _context: DuplexTurnContext) -> Result<Value, BaseError> {
        futures::future::pending::<Result<Value, BaseError>>().await
    }

    async fn send_input(
        &self,
        _context: &DuplexTurnContext,
        _message: Value,
    ) -> Result<(), BaseError> {
        Ok(())
    }
}

/// P4.3: the P3 worker adapter records its `workerTaskId` on the turn
/// registry entry named by the session's `team.turnId`.
#[tokio::test]
async fn worker_registration_notes_its_turn() {
    let turn_id = format!("turn-link-{}", &uuid::Uuid::new_v4().to_string()[..8]);
    let registry = DuplexTurnRegistry::global();
    registry
        .start_turn(
            Arc::new(PendingTurnExecutor),
            DuplexTurnStartRequest {
                session_id: "conv-link".to_string(),
                message: json!({"query": "go"}),
                turn_id: Some(turn_id.clone()),
                kind: crate::runner::duplex_turns::TurnKind::Foreground,
                config: None,
            },
        )
        .expect("turn admitted");

    let worker = worker_with_executor(
        "worker-link",
        Arc::new(EchoExecutor {
            sessions: Arc::new(Mutex::new(Vec::new())),
            delay: Duration::ZERO,
        }),
        DuplexProgressMode::Off,
        Arc::new(RecordingProgressSink::default()),
    )
    .await;
    worker
        .invoke_shared(
            json!({"query": "work"}),
            worker_session("link-sess", "wt-link", &turn_id),
        )
        .await
        .expect("worker invoke");

    let snapshot = registry.turn_status(&turn_id).expect("turn snapshot");
    assert_eq!(snapshot.worker_task_ids, vec!["wt-link".to_string()]);
    registry
        .cancel_turn(&turn_id)
        .await
        .expect("cleanup cancel");
}

/// P3.5: cancel targets one worker; the other worker completes normally.
#[tokio::test]
async fn cancel_worker_does_not_cross_talk() {
    let (first, first_started, _first_release) = gated_worker("worker-cancel-1").await;
    let (second, second_started, second_release) = gated_worker("worker-cancel-2").await;

    let first_run = {
        let worker = Arc::clone(&first);
        tokio::spawn(async move {
            worker
                .invoke_shared(
                    json!({"query": "first"}),
                    worker_session("cancel-sess-1", "wt-cancel-1", "turn-c"),
                )
                .await
        })
    };
    let second_run = {
        let worker = Arc::clone(&second);
        tokio::spawn(async move {
            worker
                .invoke_shared(
                    json!({"query": "second"}),
                    worker_session("cancel-sess-2", "wt-cancel-2", "turn-c"),
                )
                .await
        })
    };
    for semaphore in [&first_started, &second_started] {
        let permit = tokio::time::timeout(Duration::from_secs(5), semaphore.acquire())
            .await
            .expect("task started")
            .expect("started semaphore");
        permit.forget();
    }

    assert!(cancel_worker("wt-cancel-1").await.expect("cancel call"));
    let cancelled = tokio::time::timeout(Duration::from_secs(10), first_run)
        .await
        .expect("cancelled invoke returned")
        .expect("join")
        .expect_err("cancelled worker must fail");
    assert!(
        cancelled.message().contains("TEAM_CANCELLED"),
        "{cancelled}"
    );

    second_release.add_permits(1);
    let second_result = tokio::time::timeout(Duration::from_secs(10), second_run)
        .await
        .expect("second invoke returned")
        .expect("join")
        .expect("second invoke");
    assert!(
        second_result.to_string().contains("done"),
        "{second_result}"
    );

    let live = list_duplex_workers();
    assert!(
        live.iter()
            .all(|worker| worker.worker_task_id != "wt-cancel-1"),
        "cancelled worker unregisters after its invoke returns: {live:?}"
    );
}

/// Executor that holds each turn until a permit is released.
struct GateTurnExecutor {
    gate: Arc<tokio::sync::Semaphore>,
}

#[async_trait]
impl DuplexTurnExecutor for GateTurnExecutor {
    async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError> {
        let permit = self.gate.acquire().await.map_err(|error| {
            crate::common::exception::build_error(
                crate::common::exception::StatusCode::Error,
                error.to_string(),
            )
        })?;
        permit.forget();
        Ok(json!({"turn": context.turn_id}))
    }

    async fn send_input(
        &self,
        _context: &DuplexTurnContext,
        _message: Value,
    ) -> Result<(), BaseError> {
        Ok(())
    }
}

async fn wait_turn_status(registry: &DuplexTurnRegistry, turn_id: &str, want: &str) {
    for _ in 0..1_000 {
        if registry
            .turn_status(turn_id)
            .map(|snapshot| snapshot.status == want)
            .unwrap_or(false)
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    panic!(
        "turn {turn_id} did not reach {want}: {:?}",
        registry.turn_status(turn_id)
    );
}

/// AUTO: a worker result that parked after the placeholder scan closed its call
/// synthetically becomes one background completion turn (and is not replayed
/// into the foreground context).
#[tokio::test]
async fn parked_result_after_synthetic_close_becomes_a_background_turn() {
    let registry = DuplexTurnRegistry::global();
    let session_id = format!("late-{}", uuid::Uuid::new_v4());
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let turn = registry
        .start_turn(
            Arc::new(GateTurnExecutor {
                gate: Arc::clone(&gate),
            }),
            DuplexTurnStartRequest::new(session_id.clone(), json!({"query": "check battery"})),
        )
        .expect("foreground turn");
    wait_turn_status(&registry, &turn.turn_id, "RUNNING").await;

    // The barge placeholder scan closes the call before the worker returns.
    let call_id = format!("call-{}", uuid::Uuid::new_v4());
    assert!(
        crate::duplexagent::delegation::in_flight_completed_tool_store::InFlightCompletedToolStore::claim_synthetic_close(
            &session_id,
            &call_id
        )
    );

    let context = WorkerContext {
        worker_task_id: "wt-late".to_string(),
        turn_id: Some(turn.turn_id.clone()),
        parent_tool_call_id: Some(call_id.clone()),
        agent_id: "device-agent".to_string(),
        tool_name: "device_agent".to_string(),
        user_query: Some("check battery".to_string()),
        session_id: "worker-late-session".to_string(),
        agent_session_id: Some(session_id.clone()),
        started_at_ms: 0,
        progress: DuplexProgressMode::Off,
        sink: Arc::new(RecordingProgressSink::default()),
        seq: AtomicU64::new(0),
    };

    assert_eq!(
        park_worker_result(&context, &json!({"output": "100%"})),
        crate::runner::duplex_turns::LateDelivery::Background
    );
    assert!(
        crate::duplexagent::delegation::in_flight_completed_tool_store::InFlightCompletedToolStore::get_tool(
            &session_id,
            &call_id
        )
        .is_none(),
        "a late result must not be replayed into the foreground context"
    );

    let background = registry
        .list_turns(Some(&session_id))
        .into_iter()
        .find(|turn| turn.kind == "background_completion")
        .expect("background completion turn admitted");
    assert_eq!(background.status, "ACCEPTED");
    gate.add_permits(1);
    wait_turn_status(&registry, &turn.turn_id, "COMPLETED").await;
    wait_turn_status(&registry, &background.turn_id, "RUNNING").await;

    gate.add_permits(1);
    wait_turn_status(&registry, &background.turn_id, "COMPLETED").await;
    wait_turn_status(&registry, &turn.turn_id, "COMPLETED").await;
}

/// AUTO late result with a running successor: queue for the merge rail; if the
/// successor commits without consuming it, fall back to one U* round.
#[tokio::test]
async fn late_result_queues_for_running_successor_then_backgrounds_on_miss() {
    let registry = DuplexTurnRegistry::global();
    let session_id = format!("merge-{}", uuid::Uuid::new_v4());
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let executor = Arc::new(GateTurnExecutor {
        gate: Arc::clone(&gate),
    });

    let first = registry
        .start_turn(
            executor.clone(),
            DuplexTurnStartRequest::new(session_id.clone(), json!({"query": "check battery"})),
        )
        .expect("first turn");
    wait_turn_status(&registry, &first.turn_id, "RUNNING").await;
    gate.add_permits(1);
    wait_turn_status(&registry, &first.turn_id, "COMPLETED").await;

    let second = registry
        .start_turn(
            executor.clone(),
            DuplexTurnStartRequest::new(session_id.clone(), json!({"query": "set AC to 24"})),
        )
        .expect("successor turn");
    wait_turn_status(&registry, &second.turn_id, "RUNNING").await;

    // The placeholder scan closed the old call; the real result arrives while
    // the successor is running.
    let call_id = format!("call-{}", uuid::Uuid::new_v4());
    assert!(
        crate::duplexagent::delegation::in_flight_completed_tool_store::InFlightCompletedToolStore::claim_synthetic_close(
            &session_id,
            &call_id
        )
    );
    let context = WorkerContext {
        worker_task_id: "wt-merge".to_string(),
        turn_id: Some(first.turn_id.clone()),
        parent_tool_call_id: Some(call_id.clone()),
        agent_id: "device-agent".to_string(),
        tool_name: "device_agent".to_string(),
        user_query: Some("check battery".to_string()),
        session_id: "worker-merge-session".to_string(),
        agent_session_id: Some(session_id.clone()),
        started_at_ms: 0,
        progress: DuplexProgressMode::Off,
        sink: Arc::new(RecordingProgressSink::default()),
        seq: AtomicU64::new(0),
    };
    assert_eq!(
        park_worker_result(&context, &json!({"output": "100%"})),
        crate::runner::duplex_turns::LateDelivery::MergeQueued
    );
    assert_eq!(LateToolResultStore::pending(&session_id), 1);
    assert!(
        registry
            .list_turns(Some(&session_id))
            .iter()
            .all(|turn| turn.kind != "background_completion"),
        "a queued merge must not start U* before the successor commits"
    );

    // No model call consumed it: commit-time fallback publishes one U*.
    gate.add_permits(1);
    wait_turn_status(&registry, &second.turn_id, "COMPLETED").await;
    assert_eq!(LateToolResultStore::pending(&session_id), 0);
    let background = registry
        .list_turns(Some(&session_id))
        .into_iter()
        .find(|turn| turn.kind == "background_completion")
        .expect("commit-time U* fallback");
    wait_turn_status(&registry, &background.turn_id, "RUNNING").await;
    gate.add_permits(1);
    wait_turn_status(&registry, &background.turn_id, "COMPLETED").await;
}
