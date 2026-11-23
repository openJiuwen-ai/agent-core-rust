use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use openjiuwen_core::agents::AgentCard;
use openjiuwen_core::agents::BaseAgent;
use openjiuwen_core::agents::ReActAgent;
use openjiuwen_core::agents::ReActConfig;
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::session::create_agent_session;
use openjiuwen_core::session::OutputSchema;
use openjiuwen_core::tools::{with_tool_timeout, ToolCard};

use crate::abi::{
    json_from_view, string_from_view, OpenJiuwenAgentCard, OpenJiuwenInvokeOptions,
    OpenJiuwenStreamEventType, OpenJiuwenToolCallbacks, OpenJiuwenToolCard,
};
use crate::callback_tool::CallbackTool;
use crate::runtime::RuntimeInner;

static NEXT_PROMPT_HOOK_AGENT_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_INTERACTION_ID: AtomicU64 = AtomicU64::new(1);

pub(crate) fn next_prompt_hook_agent_id() -> u64 {
    NEXT_PROMPT_HOOK_AGENT_ID.fetch_add(1, Ordering::Relaxed)
}

pub struct OpenJiuwenReactAgent {
    pub runtime: Arc<RuntimeInner>,
    pub agent: Arc<tokio::sync::Mutex<ReActAgent>>,
    pub id: String,
    /// Per-handle guard for prompt-hook rail installation. The rail belongs to
    /// this concrete agent instance, not to its card id.
    pub(crate) prompt_hook_rail_installed: std::sync::atomic::AtomicBool,
    pub(crate) prompt_hook_rail_lock: Mutex<()>,
    pub(crate) prompt_hook_identity: Arc<AtomicU64>,
    pub(crate) active_runs: Arc<Mutex<Vec<ActiveRun>>>,
    pub(crate) next_run_id: AtomicU64,
}

struct InteractionTool {
    card: ToolCard,
    agent_id: String,
}

struct InteractionRequestGuard {
    request_id: String,
    armed: bool,
}

impl InteractionRequestGuard {
    fn new(request_id: String) -> Self {
        Self {
            request_id,
            armed: true,
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for InteractionRequestGuard {
    fn drop(&mut self) {
        if self.armed {
            interaction_broker().cancel(&self.request_id);
        }
    }
}

#[async_trait::async_trait]
impl openjiuwen_core::tools::Tool for InteractionTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke_inner(&self, _inputs: serde_json::Value) -> Result<serde_json::Value, BaseError> {
        Err(openjiuwen_core::common::exception::build_error(
            openjiuwen_core::common::exception::StatusCode::ToolExecutionError,
            "InteractionTool requires an agent session",
        ))
    }

    async fn invoke_with_channel(
        &self,
        channel: &dyn openjiuwen_core::tools::ToolSessionChannel,
        inputs: serde_json::Value,
    ) -> Result<serde_json::Value, BaseError> {
        with_tool_timeout(self.invoke_timeout(), self.card().name(), async move {
        let feedback = inputs
            .get("feedback")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if feedback.is_empty() {
            return Err(openjiuwen_core::common::exception::build_error(
                openjiuwen_core::common::exception::StatusCode::ToolExecutionError,
                "InteractionTool requires feedback",
            ));
        }
        let request_id = format!(
            "{}-interaction-{}-{}",
            channel.channel_session_id(),
            self.agent_id,
            NEXT_INTERACTION_ID.fetch_add(1, Ordering::Relaxed)
        );
        let input_type = match inputs
            .get("inputType")
            .and_then(|v| v.as_str())
            .unwrap_or("TEXT")
        {
            "CHOICE" => "1",
            "NUMERIC" => "2",
            "PHOTO" => "3",
            _ => "0",
        };
        let timeout_ms = inputs
            .get("timeoutMs")
            .and_then(|v| v.as_u64())
            .unwrap_or(30_000);
        let options = inputs
            .get("options")
            .cloned()
            .unwrap_or_else(|| serde_json::json!([]));
        let event = serde_json::json!({
            "type": "interaction",
            "data": {
                "interactionId": request_id,
                "feedback": feedback,
                "inputType": input_type,
                "options": options,
                "timeoutMs": timeout_ms,
            }
        });
        let request_id = event["data"]["interactionId"].as_str().unwrap().to_string();
        let receiver = interaction_broker()
            .register(
                request_id.clone(),
                channel.channel_session_id().to_string(),
                self.agent_id.clone(),
            )
            .map_err(|e| {
                openjiuwen_core::common::exception::build_error(
                    openjiuwen_core::common::exception::StatusCode::ToolExecutionError,
                    e,
                )
            })?;
        let mut request_guard = InteractionRequestGuard::new(request_id.clone());
        if let Err(error) = channel
            .emit_stream_chunk("interaction", 0, event["data"].clone())
            .await
        {
            return Err(openjiuwen_core::common::exception::build_error(
                openjiuwen_core::common::exception::StatusCode::ToolExecutionError,
                error,
            ));
        }
        let response =
            tokio::time::timeout(std::time::Duration::from_millis(timeout_ms), receiver).await;
        match response {
            Ok(Ok(value)) => {
                request_guard.disarm();
                let response_type = value
                    .get("responseType")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(3);
                let user_input = value
                    .get("userInput")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if response_type == 0 {
                    Ok(
                        serde_json::json!({"status":"SUCCESS","output":format!("User input received: {}", user_input),"userInput":user_input}),
                    )
                } else {
                    Ok(
                        serde_json::json!({"status":"FAILED","output": value.get("errorMessage").and_then(|v| v.as_str()).unwrap_or("User input failed")}),
                    )
                }
            }
            Ok(Err(_)) | Err(_) => {
                Ok(serde_json::json!({"status":"FAILED","output":"用户输入超时"}))
            }
        }
        })
        .await
    }
}

/// One process-wide interaction broker is intentional: the legacy C++ API
/// submits replies through a static method that has no Agent/session handle.
/// Request IDs are unique and each pending entry is still bound to its
/// originating session, so replies cannot cross sessions.
pub(crate) fn interaction_broker() -> &'static crate::interaction::InteractionBroker {
    crate::interaction::broker()
}

pub(crate) struct ActiveRun {
    id: u64,
    session_id: String,
    task_id: String,
    abort: tokio::task::AbortHandle,
    sender: Option<mpsc::Sender<StreamMessage>>,
}

impl Drop for OpenJiuwenReactAgent {
    fn drop(&mut self) {
        if let Ok(active) = self.active_runs.lock() {
            for run in active.iter() {
                run.abort.abort();
            }
        }
    }
}

#[derive(Debug)]
pub struct StreamMessage {
    pub type_: OpenJiuwenStreamEventType,
    pub payload: serde_json::Value,
}

pub struct OpenJiuwenAgentStream {
    pub receiver: Mutex<mpsc::Receiver<StreamMessage>>,
    pub sender: mpsc::Sender<StreamMessage>,
    pub abort: tokio::task::AbortHandle,
}

impl Drop for OpenJiuwenAgentStream {
    fn drop(&mut self) {
        self.abort.abort();
    }
}

struct AbortOnDrop(Option<tokio::task::AbortHandle>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        if let Some(abort) = self.0.take() {
            abort.abort();
        }
    }
}

pub unsafe fn build_agent_card(card: &OpenJiuwenAgentCard) -> Result<AgentCard, String> {
    let id = string_from_view(card.id)?;
    let name = string_from_view(card.name)?;
    let description = string_from_view(card.description)?;
    let mut result = AgentCard::new(&id, &name, &description);
    if card.input_params.size > 0 {
        result.input_params = Some(json_from_view(card.input_params)?);
    }
    if card.output_params.size > 0 {
        result.output_params = Some(json_from_view(card.output_params)?);
    }
    Ok(result)
}

pub unsafe fn build_tool_card(card: &OpenJiuwenToolCard) -> Result<ToolCard, String> {
    let id = string_from_view(card.id)?;
    let name = string_from_view(card.name)?;
    let description = string_from_view(card.description)?;
    let input_params = if card.input_params.size > 0 {
        json_from_view(card.input_params)?
    } else {
        serde_json::json!({})
    };
    let properties = if card.properties.size > 0 {
        json_from_view(card.properties)?
    } else {
        serde_json::json!({})
    };
    let mut result = ToolCard::new(&id, &name, &description).with_params(input_params);
    result.properties = properties;
    Ok(result)
}

pub unsafe fn configure(
    agent: &OpenJiuwenReactAgent,
    config: crate::abi::OpenJiuwenJsonView,
) -> Result<(), String> {
    let config = json_from_view(config)?;
    let mut config: ReActConfig = if config.is_null() {
        ReActConfig::default()
    } else {
        serde_json::from_value(config).map_err(|e| e.to_string())?
    };
    derive_model_client_config(&mut config);
    let mut agent = agent.agent.try_lock().map_err(|_| "agent is running".to_string())?;
    agent.configure(config);
    Ok(())
}

/// Derive the model client config from the top-level quartet when the caller
/// supplied one but no explicit `model_client_config` — the same derivation
/// the duplex config parser performs, so hosts can keep passing the plain
/// `model_provider`/`api_key`/`api_base`/`model_name` JSON. Without this the
/// agent's lazy LLM init rejects with "model client_config is required"
/// (`ReActAgent::ensure_llm` reads only `config.model_client_config`; the
/// plain `configure` replacement never derives it).
pub(crate) fn derive_model_client_config(config: &mut ReActConfig) {
    if config.model_client_config.is_some() {
        return;
    }
    let (provider, api_key, api_base, model_name) = (
        config.model_provider.clone(),
        config.api_key.clone(),
        config.api_base.clone(),
        config.model_name.clone(),
    );
    if provider.trim().is_empty() {
        return;
    }
    config.configure_model_client(&provider, &api_key, &api_base, &model_name, true);
}

pub unsafe fn invoke(
    agent: &OpenJiuwenReactAgent,
    inputs: crate::abi::OpenJiuwenJsonView,
    options: Option<&OpenJiuwenInvokeOptions>,
) -> Result<serde_json::Value, String> {
    invoke_with_context(agent, inputs, options, Vec::new())
}

pub(crate) unsafe fn invoke_with_context(
    agent: &OpenJiuwenReactAgent,
    inputs: crate::abi::OpenJiuwenJsonView,
    options: Option<&OpenJiuwenInvokeOptions>,
    messages: Vec<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    let inputs = json_from_view(inputs)?;
    let task_id = task_id_from_inputs(&inputs);
    let session_id = options
        .map(|o| string_from_view(o.session_id))
        .transpose()?
        .filter(|s| !s.is_empty());
    let timeout_ms = options.map(|o| o.timeout_ms).unwrap_or(0);
    let agent_id = agent.id.clone();
    let agent_ref = agent.agent.clone();
    let active_runs = agent.active_runs.clone();
    let run_id = agent.next_run_id.fetch_add(1, Ordering::Relaxed);

    agent.runtime.runtime.block_on(async move {
        let session_key = session_id.clone().unwrap_or_default();
        let request_id = task_id.clone();
        let mut task = tokio::spawn(async move {
            let mut guard = agent_ref.lock().await;
            let session = create_agent_session(session_id.as_deref(), Some(&agent_id));
            crate::prompt_hook::REQUEST_MESSAGES.scope(
                messages,
                crate::prompt_hook::REQUEST_ID.scope(
                    request_id,
                    BaseAgent::invoke(&mut *guard, inputs, Some(session)),
                ),
            )
                .await
                .map_err(|e| e.message().to_string())
        });
        register_run(
            &active_runs,
            ActiveRun {
                id: run_id,
                session_id: session_key,
                task_id,
                abort: task.abort_handle(),
                sender: None,
            },
        )?;
        let joined = if timeout_ms == 0 {
            task.await.map_err(join_error)
        } else {
            tokio::select! {
                result = &mut task => result.map_err(join_error),
                _ = tokio::time::sleep(Duration::from_millis(timeout_ms)) => {
                    task.abort();
                    let _ = task.await;
                    Err(format!("agent invoke timed out after {timeout_ms} ms"))
                }
            }
        };
        remove_run(&active_runs, run_id);
        joined?
    })
}

pub unsafe fn add_tool(
    agent: &OpenJiuwenReactAgent,
    card: &OpenJiuwenToolCard,
    callbacks: OpenJiuwenToolCallbacks,
) -> Result<(), String> {
    let card = build_tool_card(card)?;
    let mut agent = agent.agent.try_lock().map_err(|_| "agent is running".to_string())?;
    let tool = CallbackTool::new(card, callbacks)?;
    agent.ability_manager_mut().add_tool(Arc::new(tool));
    Ok(())
}

pub fn add_registered_tool(agent: &OpenJiuwenReactAgent, name: &str) -> Result<(), String> {
    if name == "InteractionTool" {
        return add_interaction_tool(agent);
    }
    let manager = openjiuwen_core::runner::Runner::resource_mgr();
    let tool = agent
        .runtime
        .runtime
        .block_on(async { manager.read().await.get_tool(name) })
        .ok_or_else(|| format!("registered tool '{name}' not found"))?;
    agent
        .agent
        .try_lock().map_err(|_| "agent is running".to_string())?
        .ability_manager_mut()
        .add_tool(tool);
    Ok(())
}

pub fn cancel(
    agent: &OpenJiuwenReactAgent,
    task_id: &str,
    session_id: &str,
) -> Result<bool, String> {
    let mut active = agent
        .active_runs
        .lock()
        .map_err(|_| "active run lock poisoned".to_string())?;
    active.retain(|run| !run.abort.is_finished());
    let mut cancelled = false;
    for run in active.iter() {
        // InvokeOptions predates task identity. Runs whose input did not carry
        // task_id remain cancellable by session (or by the all-runs wildcard).
        let task_matches = task_id.is_empty() || run.task_id.is_empty() || run.task_id == task_id;
        let session_matches = session_id.is_empty() || run.session_id == session_id;
        if task_matches && session_matches {
            if let Some(sender) = &run.sender {
                let _ = sender.send(StreamMessage {
                    type_: OpenJiuwenStreamEventType::Cancelled,
                    payload: serde_json::json!({
                        "message": "agent run cancelled",
                        "task_id": run.task_id,
                        "session_id": run.session_id,
                    }),
                });
            }
            run.abort.abort();
            cancelled = true;
        }
    }
    Ok(cancelled)
}

pub fn submit_user_input_response(
    agent: &OpenJiuwenReactAgent,
    session_id: &str,
    response: serde_json::Value,
) -> Result<(), String> {
    if session_id.is_empty() {
        return Err("session_id must not be empty".to_string());
    }
    if let Some(request_id) = response
        .get("request_id")
        .or_else(|| response.get("interactionId"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
    {
        return interaction_broker().submit(&request_id, session_id, Some(&agent.id), response);
    }
    // Preserve the pre-existing checkpoint resume API for callers that do not
    // use a live interaction request. An unknown request id must remain an error.
    let session = create_agent_session(Some(session_id), Some(&agent.id));
    let checkpointer = session
        .checkpointer()
        .ok_or_else(|| "session has no checkpointer".to_string())?;
    checkpointer
        .pre_agent_execute(&session, Some(&response))
        .map_err(|error| error.message().to_string())?;
    checkpointer
        .interrupt_agent_execute(&session)
        .map_err(|error| error.message().to_string())
}

pub fn add_interaction_tool(agent: &OpenJiuwenReactAgent) -> Result<(), String> {
    let card = ToolCard::new(
        "InteractionTool",
        "InteractionTool",
        "向用户请求文本、选择、数值或图片输入，并等待用户响应。",
    )
    .with_params(serde_json::json!({
        "type": "object",
        "properties": {
            "feedback": {"type": "string"},
            "inputType": {"type": "string"},
            "options": {"type": "array"},
            "timeoutMs": {"type": "integer"}
        },
        "required": ["feedback"]
    }));
    agent
        .agent
        .try_lock().map_err(|_| "agent is running".to_string())?
        .ability_manager_mut()
        .add_tool(Arc::new(InteractionTool {
            card,
            agent_id: agent.id.clone(),
        }));
    Ok(())
}

pub unsafe fn card(agent: &OpenJiuwenReactAgent) -> serde_json::Value {
    let agent = agent.agent.blocking_lock();
    serde_json::to_value(agent.card()).unwrap_or(serde_json::Value::Null)
}

pub unsafe fn stream(
    agent: &OpenJiuwenReactAgent,
    inputs: crate::abi::OpenJiuwenJsonView,
    options: Option<&OpenJiuwenInvokeOptions>,
) -> Result<OpenJiuwenAgentStream, String> {
    stream_with_context(agent, inputs, options, Vec::new())
}

pub(crate) unsafe fn stream_with_context(
    agent: &OpenJiuwenReactAgent,
    inputs: crate::abi::OpenJiuwenJsonView,
    options: Option<&OpenJiuwenInvokeOptions>,
    messages: Vec<serde_json::Value>,
) -> Result<OpenJiuwenAgentStream, String> {
    let inputs = json_from_view(inputs)?;
    let task_id = task_id_from_inputs(&inputs);
    // Accept both the canonical `{"query": "…"}` object and a bare JSON string
    // — the same input tolerance as `ReActAgent::invoke` and the duplex
    // `InputEvent::from_user_input` contract, so hosts written against any
    // agent shape behave identically (this is the streaming path's own query
    // extraction; the invoke path resolves it independently in core).
    let query = match &inputs {
        serde_json::Value::String(text) => text.clone(),
        _ => inputs
            .get("query")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
    };
    let session_id = options
        .map(|o| string_from_view(o.session_id))
        .transpose()?
        .filter(|s| !s.is_empty());
    let agent_id = agent.id.clone();
    let agent_ref = agent.agent.clone();
    let (sender, receiver) = mpsc::channel();
    let sender_for_task = sender.clone();
    let active_runs = agent.active_runs.clone();
    let run_id = agent.next_run_id.fetch_add(1, Ordering::Relaxed);
    let session_key = session_id.clone().unwrap_or_default();
    let active_for_task = active_runs.clone();
    let request_id = task_id.clone();

    let task = agent.runtime.runtime.spawn(async move {
        let mut session = create_agent_session(session_id.as_deref(), Some(&agent_id));
        let stream_rx = match session.take_stream_rx() {
            Some(rx) => rx,
            None => {
                let _ = sender_for_task.send(StreamMessage {
                    type_: OpenJiuwenStreamEventType::Error,
                    payload: serde_json::json!({"message": "session stream receiver unavailable"}),
                });
                return;
            }
        };

        let agent_task = tokio::spawn(async move {
            let mut agent = agent_ref.lock().await;
            crate::prompt_hook::REQUEST_MESSAGES.scope(
                messages,
                crate::prompt_hook::REQUEST_ID.scope(
                    request_id,
                    agent.react_loop_stream(&mut session, &query),
                ),
            ).await
        });
        forward_stream(stream_rx, agent_task, &sender_for_task).await;
        remove_run(&active_for_task, run_id);
    });

    register_run(
        &active_runs,
        ActiveRun {
            id: run_id,
            session_id: session_key,
            task_id,
            abort: task.abort_handle(),
            sender: Some(sender.clone()),
        },
    )?;

    Ok(OpenJiuwenAgentStream {
        receiver: Mutex::new(receiver),
        sender,
        abort: task.abort_handle(),
    })
}

async fn forward_stream(
    mut stream_rx: tokio::sync::mpsc::Receiver<OutputSchema>,
    mut agent_task: tokio::task::JoinHandle<Result<serde_json::Value, BaseError>>,
    sender: &mpsc::Sender<StreamMessage>,
) {
    let mut abort_guard = AbortOnDrop(Some(agent_task.abort_handle()));
    let mut stream_closed = false;
    let result = loop {
        tokio::select! {
            chunk = stream_rx.recv(), if !stream_closed => {
                match chunk {
                    Some(chunk) => {
                        if sender.send(StreamMessage {
                            type_: OpenJiuwenStreamEventType::Chunk,
                            payload: serde_json::json!({
                                "type": chunk.type_,
                                "index": chunk.index,
                                "payload": chunk.payload,
                            }),
                        }).is_err() {
                            return;
                        }
                    }
                    None => {
                        // Dropping the session closes this channel before the
                        // agent's JoinHandle necessarily becomes ready. Only
                        // the task result determines success or failure.
                        stream_closed = true;
                    }
                }
            }
            joined = &mut agent_task => {
                abort_guard.0 = None;
                break match joined {
                    Ok(Ok(value)) => Ok(value),
                    Ok(Err(error)) => Err(error.message().to_string()),
                    Err(error) if error.is_cancelled() => Err("stream cancelled".to_string()),
                    Err(error) => Err(error.to_string()),
                };
            }
        }
    };

    while let Ok(chunk) = stream_rx.try_recv() {
        let _ = sender.send(StreamMessage {
            type_: OpenJiuwenStreamEventType::Chunk,
            payload: serde_json::json!({
                "type": chunk.type_,
                "index": chunk.index,
                "payload": chunk.payload,
            }),
        });
    }

    let message = match result {
        Ok(value) => StreamMessage {
            type_: OpenJiuwenStreamEventType::Completed,
            payload: value,
        },
        Err(message) => StreamMessage {
            type_: OpenJiuwenStreamEventType::Error,
            payload: serde_json::json!({"message": message}),
        },
    };
    let _ = sender.send(message);
}

fn task_id_from_inputs(inputs: &serde_json::Value) -> String {
    inputs
        .get("task_id")
        .or_else(|| inputs.get("taskId"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn register_run(active_runs: &Mutex<Vec<ActiveRun>>, run: ActiveRun) -> Result<(), String> {
    let mut active = active_runs
        .lock()
        .map_err(|_| "active run lock poisoned".to_string())?;
    active.retain(|entry| !entry.abort.is_finished());
    active.push(run);
    Ok(())
}

fn remove_run(active_runs: &Mutex<Vec<ActiveRun>>, id: u64) {
    if let Ok(mut active) = active_runs.lock() {
        active.retain(|run| run.id != id);
    }
}

fn join_error(error: tokio::task::JoinError) -> String {
    if error.is_cancelled() {
        "agent run cancelled".to_string()
    } else {
        error.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openjiuwen_core::common::exception::{build_error, StatusCode};
    use serde_json::json;

    #[test]
    fn configure_derives_model_client_config_from_quartet() {
        // The plain quartet JSON (what the SA host passes) must derive the
        // client config the lazy LLM init requires, plus the model config
        // backfill — same derivation the duplex config parser performs.
        let mut cfg = ReActConfig::default();
        cfg.model_provider = "OpenAI".to_string();
        cfg.api_key = "key".to_string();
        cfg.api_base = "https://x/v1".to_string();
        cfg.model_name = "m".to_string();
        assert!(cfg.model_client_config.is_none());
        derive_model_client_config(&mut cfg);
        assert!(
            cfg.model_client_config.is_some(),
            "quartet must derive the model client config"
        );
        assert!(
            cfg.model_config_obj.is_some(),
            "model config must be backfilled with the model name"
        );
    }

    #[test]
    fn configure_keeps_explicit_model_client_config() {
        let mut cfg = ReActConfig::default();
        cfg.model_provider = "OpenAI".to_string();
        cfg.model_client_config = Some(openjiuwen_core::models::ModelClientConfig::new(
            "Explicit", "k", "https://y",
        ));
        derive_model_client_config(&mut cfg);
        assert_eq!(
            cfg.model_client_config.as_ref().unwrap().client_provider, "Explicit",
            "an explicit client config must not be overwritten"
        );
    }

    #[test]
    fn configure_skips_derivation_without_provider() {
        // Note: the config's default provider is "openai" (non-blank), so this
        // guard only fires for an explicitly blank provider — matching the
        // duplex parser, which also configures the default provider on a null
        // config rather than leaving the client config absent.
        let mut cfg = ReActConfig::default();
        cfg.model_provider = "  ".to_string();
        derive_model_client_config(&mut cfg);
        assert!(
            cfg.model_client_config.is_none(),
            "a blank provider means nothing to derive"
        );
    }

    async fn finish_after_channel_close(
        result: Result<serde_json::Value, BaseError>,
    ) -> Vec<StreamMessage> {
        let (stream_tx, stream_rx) = tokio::sync::mpsc::channel(2);
        stream_tx
            .send(OutputSchema::llm_output("answer"))
            .await
            .unwrap();
        drop(stream_tx);
        let (finish_tx, finish_rx) = tokio::sync::oneshot::channel();
        let agent_task = tokio::spawn(async move {
            finish_rx.await.unwrap();
            result
        });
        let (sender, receiver) = mpsc::channel();
        let forwarding = forward_stream(stream_rx, agent_task, &sender);
        tokio::pin!(forwarding);

        // Force EOF to be observed while the agent result is still pending.
        // No sleep or scheduler-dependent race is needed to reproduce the bug.
        tokio::select! {
            biased;
            _ = &mut forwarding => panic!("channel EOF must not finish the agent run"),
            _ = std::future::ready(()) => {}
        }
        finish_tx.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(2), forwarding)
            .await
            .unwrap();
        receiver.try_iter().collect()
    }

    #[tokio::test]
    async fn closed_stream_waits_for_completed_result() {
        let result = json!({"output": "answer"});
        let events = finish_after_channel_close(Ok(result.clone())).await;
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].type_, OpenJiuwenStreamEventType::Chunk);
        assert_eq!(events[0].payload["payload"]["content"], "answer");
        assert_eq!(events[1].type_, OpenJiuwenStreamEventType::Completed);
        assert_eq!(events[1].payload, result);
    }

    #[tokio::test]
    async fn closed_stream_preserves_agent_error() {
        let error = build_error(StatusCode::ToolExecutionError, "tool failed");
        let expected = error.message().to_string();
        let events = finish_after_channel_close(Err(error)).await;
        assert_eq!(events.len(), 2);
        assert_eq!(events[1].type_, OpenJiuwenStreamEventType::Error);
        assert_eq!(events[1].payload["message"], expected);
    }

    #[tokio::test]
    async fn completed_agent_flushes_buffered_chunks_before_terminal_event() {
        let (stream_tx, stream_rx) = tokio::sync::mpsc::channel(2);
        stream_tx
            .send(OutputSchema::llm_output("first"))
            .await
            .unwrap();
        stream_tx
            .send(OutputSchema::llm_output("second"))
            .await
            .unwrap();
        let task = tokio::spawn(async { Ok(json!({"output": "firstsecond"})) });
        let (sender, receiver) = mpsc::channel();
        // Keep the channel open: completion must not wait for EOF.
        tokio::time::timeout(
            Duration::from_secs(2),
            forward_stream(stream_rx, task, &sender),
        )
        .await
        .unwrap();
        drop(stream_tx);
        let events: Vec<_> = receiver.try_iter().collect();
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].type_, OpenJiuwenStreamEventType::Chunk);
        assert_eq!(events[0].payload["payload"]["content"], "first");
        assert_eq!(events[1].type_, OpenJiuwenStreamEventType::Chunk);
        assert_eq!(events[1].payload["payload"]["content"], "second");
        assert_eq!(events[2].type_, OpenJiuwenStreamEventType::Completed);
    }

    #[tokio::test]
    async fn closed_stream_preserves_task_panic_and_cancellation() {
        for cancel in [false, true] {
            let (stream_tx, stream_rx) = tokio::sync::mpsc::channel(1);
            drop(stream_tx);
            let task = tokio::spawn(async { panic!("agent task panicked") });
            if cancel {
                task.abort();
            }
            let (sender, receiver) = mpsc::channel();
            tokio::time::timeout(
                Duration::from_secs(2),
                forward_stream(stream_rx, task, &sender),
            )
            .await
            .unwrap();
            let events: Vec<_> = receiver.try_iter().collect();
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].type_, OpenJiuwenStreamEventType::Error);
            let message = events[0].payload["message"].as_str().unwrap();
            assert!(message.contains(if cancel {
                "stream cancelled"
            } else {
                "agent task panicked"
            }));
        }
    }
}
