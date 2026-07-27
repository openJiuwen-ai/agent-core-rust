//! `openjiuwen-spawn` - the rust-binary subprocess entry for spawn isolation
//! (B1).
//!
//! This is the rust analogue of java
//! `com.openjiuwen.core.runner.spawn.ChildProcess`: a long-lived subprocess
//! that reads JSON-line [`Message`]s from stdin, runs an agent, and writes
//! [`Message`]s back to stdout. The difference: where the java `ChildProcess`
//! builds its agent via `Class.forName(FQN)` reflection, this binary builds it
//! via the [`SpawnAgentFactory`] registry - rust has no equivalent of loading
//! a class by a java FQN, so the agent constructor is keyed by a registered
//! builder name (the `agent_type` payload field) instead.
//!
//! ## Wire protocol (`MessageProtocol` over stdin/stdout, JSON-line)
//!
//! - `INPUT`        -> run the configured agent; reply `DONE` (result) or
//!                     `ERROR`. If `streaming: true` in the payload, emit
//!                     `STREAM_CHUNK`s as the agent streams, then `DONE`.
//! - `HEALTH_CHECK` -> reply `HEALTH_CHECK_RESPONSE` (same `message_id`).
//! - `SHUTDOWN`     -> reply `SHUTDOWN_ACK` and exit.
//!
//! This is B1 net-new infrastructure: no current caller sends
//! `agent_kind = rust_agent`, so the `echo` builder registered here is a
//! self-test / smoke entry point (and a template for future rust-native agents
//! that opt into subprocess isolation).

use std::io::{BufReader, BufWriter};
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures::{Stream, StreamExt};

use openjiuwen_core::common::exception::{BaseError, StatusCode, build_error};
use openjiuwen_core::runner::runner::{AgentRef, Runner};
use openjiuwen_core::runner::spawn::{
    Message, MessageProtocol, MessageType, SpawnAgentBuilder, SpawnAgentConfigs, SpawnAgentFactory,
};
use openjiuwen_core::session::session::Session;
use openjiuwen_core::session::stream::OutputSchema;
use openjiuwen_core::single_agent::ability::AbilityManager;
use openjiuwen_core::single_agent::base::BaseAgent;
use openjiuwen_core::single_agent::card::AgentCard;
use openjiuwen_core::single_agent::prompt_builder::SystemPromptBuilder;
use openjiuwen_core::single_agent::rail::AgentRail;

/// Stdout writer shared by the main loop and the spawned agent task.
type SharedWriter = Arc<Mutex<BufWriter<std::io::Stdout>>>;

/// Write `message` to the shared stdout (one JSON line + flush). No-op if the
/// lock is poisoned. Mirrors java `ChildProcess` writing under its `ioLock`.
fn write_msg(stdout: &SharedWriter, message: &Message) {
    if let Ok(mut w) = stdout.lock() {
        let _ = MessageProtocol::serialize_message_to_stream(message, &mut *w);
    }
}

fn main() {
    let _ = env_logger::try_init();

    // Multi-thread runtime: an agent's `stream` impl spawns its worker via
    // `tokio::spawn`, so `run_agent_streaming` MUST be polled inside a runtime
    // context (see `Runner::run_agent_streaming` doc).
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("openjiuwen-spawn: failed to build tokio runtime");

    // Mirrors java `ChildProcess.main`: start the Runner facade, then register
    // the available agent builders. The `echo` builder is the smoke-test entry.
    Runner::start();
    SpawnAgentFactory::register(Arc::new(EchoBuilder));

    let stdout: SharedWriter = Arc::new(Mutex::new(BufWriter::new(std::io::stdout())));

    // Single-agent-task executor semantics (mirrors java `ChildProcess`'s
    // one-invocation-at-a-time dispatch): a new `INPUT` is only accepted when
    // the previous agent task has finished. `HEALTH_CHECK` / `SHUTDOWN` are
    // handled inline (never queued behind an agent task).
    let agent_task: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>> = Arc::new(Mutex::new(None));

    let mut reader = BufReader::new(std::io::stdin());
    loop {
        let msg = match MessageProtocol::deserialize_message_from_stream(&mut reader) {
            Ok(Some(m)) => m,
            Ok(None) => break, // EOF - parent closed stdin
            Err(_) => continue, // skip a malformed line, keep the loop alive
        };
        match msg.message_type {
            MessageType::HealthCheck => {
                write_msg(
                    &stdout,
                    &Message::with_id(
                        MessageType::HealthCheckResponse,
                        serde_json::json!({"status": "healthy"}),
                        msg.message_id(),
                    ),
                );
            }
            MessageType::Shutdown => {
                if let Ok(mut slot) = agent_task.lock() {
                    if let Some(handle) = slot.take() {
                        handle.abort();
                    }
                }
                write_msg(
                    &stdout,
                    &Message::with_id(
                        MessageType::ShutdownAck,
                        serde_json::json!({}),
                        msg.message_id(),
                    ),
                );
                break;
            }
            MessageType::Input => {
                // Accept a new invocation only when the previous task finished
                // (single-task executor). `is_finished()` is true for a `None`
                // slot or a completed `JoinHandle`.
                let idle = agent_task
                    .lock()
                    .ok()
                    .and_then(|slot| slot.as_ref().map(|h| h.is_finished()))
                    .unwrap_or(true);
                if idle {
                    let stdout_clone = stdout.clone();
                    let handle = runtime.spawn(async move {
                        run_input(msg, stdout_clone).await;
                    });
                    if let Ok(mut slot) = agent_task.lock() {
                        *slot = Some(handle);
                    }
                } else {
                    // Busy: reply ERROR (mirrors java's busy-reject path).
                    write_msg(
                        &stdout,
                        &Message::with_id(
                            MessageType::Error,
                            serde_json::json!({
                                "error": "agent busy: a previous invocation is still running"
                            }),
                            msg.message_id(),
                        ),
                    );
                }
            }
            _ => {
                // Unknown / unsolicited message type - ignore (don't break).
            }
        }
    }

    // Abort any in-flight agent task before tearing the runtime down. Dropping
    // a multi-thread runtime cancels remaining tasks, but aborting explicitly
    // first avoids a drop-time stall on a long-running agent.
    if let Ok(mut slot) = agent_task.lock() {
        if let Some(handle) = slot.take() {
            handle.abort();
        }
    }
    Runner::stop();
    drop(runtime);
}

/// Run a single `INPUT` to completion, emitting `STREAM_CHUNK`(s) (if
/// streaming) then `DONE` (or `ERROR`). Runs as a spawned task on the runtime.
async fn run_input(msg: Message, stdout: SharedWriter) {
    let payload = msg
        .payload
        .clone()
        .unwrap_or_else(|| serde_json::Value::Object(serde_json::Map::new()));
    let message_id = msg.message_id().to_string();
    match run_payload(&payload, &stdout).await {
        Ok(result) => write_msg(
            &stdout,
            &Message::with_id(
                MessageType::Done,
                serde_json::json!({"result": result}),
                &message_id,
            ),
        ),
        Err(e) => write_msg(
            &stdout,
            &Message::with_id(
                MessageType::Error,
                serde_json::json!({
                    "error": e.message(),
                    "error_type": format!("{:?}", e.status()),
                }),
                &message_id,
            ),
        ),
    }
}

/// Build + run the agent described by the `INPUT` payload.
///
/// The parent (`SpawnProcesses`) forwards the agent config + inputs together
/// in the `INPUT` payload (mirrors java `ChildProcess` reading both from
/// stdin). Returns the run result, or streams `STREAM_CHUNK`s to stdout first
/// (when `streaming: true`).
async fn run_payload(
    payload: &serde_json::Value,
    stdout: &SharedWriter,
) -> Result<serde_json::Value, BaseError> {
    let agent_config = payload
        .get("agent_config")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let cfg = SpawnAgentConfigs::parse(&agent_config);
    let inputs = payload
        .get("inputs")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let streaming = payload
        .get("streaming")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    // Apply the parent-supplied RunnerConfig (mirrors java `ChildProcess`
    // applying the inherited config). Best-effort: a missing config is fine
    // for the echo smoke path.
    if let Some(rc) = cfg.runner_config.clone() {
        Runner::set_config(rc);
    }

    let agent_type = cfg.agent_type.clone().ok_or_else(|| {
        build_error(
            StatusCode::ConfigError,
            "rust spawn route requires `agent_type` (no SpawnAgentBuilder to select)",
        )
    })?;
    let agent = SpawnAgentFactory::create(&agent_type, &cfg.init_kwargs)?;
    let card_id = agent.card().id().to_string();
    let session = match cfg.session_id.as_deref() {
        Some(s) if !s.is_empty() => Session::with_agent(Some(s), &card_id),
        _ => Session::with_agent(None, &card_id),
    };

    if streaming {
        let stream =
            Runner::run_agent_streaming(AgentRef::Instance(agent), inputs, Some(session)).await?;
        // Drain the stream. (B1 note: we `collect` then emit - true incremental
        // streaming-as-it-arrives is deferred; for the dormant rust-binary
        // route the buffer-then-flush behavior is acceptable. The wire order
        // `STREAM_CHUNK`* -> `DONE` is preserved either way.)
        let chunks: Vec<OutputSchema> = stream.collect().await;
        let mut chunk_values = Vec::with_capacity(chunks.len());
        for chunk in chunks {
            let v = serde_json::to_value(&chunk).unwrap_or(serde_json::Value::Null);
            chunk_values.push(v.clone());
            write_msg(stdout, &Message::new(MessageType::StreamChunk, v));
        }
        Ok(serde_json::Value::Array(chunk_values))
    } else {
        let result = Runner::run_agent(AgentRef::Instance(agent), inputs, Some(session)).await;
        if result.is_error() {
            // `BaseError` isn't `Clone` (it carries a `Box<dyn Error>` source),
            // so reconstruct an owned copy from its status + message.
            Err(result
                .get_error()
                .map(|e| build_error(e.status(), e.message().to_string()))
                .unwrap_or_else(|| {
                    build_error(
                        StatusCode::RunnerRunAgentError,
                        "run_agent failed with no error detail",
                    )
                }))
        } else {
            Ok(result.get_value().cloned().unwrap_or(serde_json::Value::Null))
        }
    }
}

// ---------------------------------------------------------------------------
// EchoAgent - the smoke-test / self-test agent builder.
// ---------------------------------------------------------------------------

/// Minimal `BaseAgent` for the smoke test / self-test: echoes the `inputs`
/// back as the result (`invoke`), and emits one `answer` chunk (`stream`).
/// It exercises the full `Runner::run_agent[_streaming]` -> `SpawnAgentFactory`
/// path end-to-end without needing an LLM / checkpointer / external state.
struct EchoAgent {
    card: AgentCard,
    ability: AbilityManager,
    prompt: SystemPromptBuilder,
}

impl EchoAgent {
    fn new() -> Self {
        Self {
            card: AgentCard::new("echo-spawn", "Echo", "echo agent for spawn smoke test"),
            ability: AbilityManager::new(),
            prompt: SystemPromptBuilder::new(),
        }
    }
}

#[async_trait]
impl BaseAgent for EchoAgent {
    fn card(&self) -> &AgentCard {
        &self.card
    }
    fn ability_manager(&self) -> &AbilityManager {
        &self.ability
    }
    fn ability_manager_mut(&mut self) -> &mut AbilityManager {
        &mut self.ability
    }
    fn prompt_builder(&self) -> &SystemPromptBuilder {
        &self.prompt
    }
    fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
        &mut self.prompt
    }
    async fn register_rail(&mut self, _rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
        Ok(())
    }
    async fn invoke(
        &mut self,
        inputs: serde_json::Value,
        _session: Option<Session>,
    ) -> Result<serde_json::Value, BaseError> {
        Ok(inputs)
    }
    fn stream(
        self: Box<Self>,
        inputs: serde_json::Value,
        _session: Option<Session>,
    ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
        // Emit a single answer chunk echoing the serialized inputs. This is a
        // smoke fixture, not a real streaming agent.
        let payload = serde_json::to_string(&inputs).unwrap_or_else(|_| "{}".to_string());
        Box::pin(futures::stream::iter(vec![OutputSchema::answer(&payload)]))
    }
}

/// Builds [`EchoAgent`]s under the `echo` builder name (the smoke-test entry).
struct EchoBuilder;

impl SpawnAgentBuilder for EchoBuilder {
    fn name(&self) -> &str {
        "echo"
    }
    fn build(
        &self,
        _init_kwargs: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<Box<dyn BaseAgent>, BaseError> {
        Ok(Box::new(EchoAgent::new()))
    }
}
