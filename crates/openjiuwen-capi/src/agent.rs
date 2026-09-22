use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use openjiuwen_core::foundation::tool::tool_card::ToolCard;
use openjiuwen_core::session::session::create_agent_session;
use openjiuwen_core::single_agent::agent_card::AgentCard;
use openjiuwen_core::single_agent::base::BaseAgent;
use openjiuwen_core::single_agent::react_agent::ReActAgent;
use openjiuwen_core::single_agent::react_agent_config::ReActAgentConfig;

use crate::abi::{
    json_from_view, string_from_view, OpenJiuwenAgentCard, OpenJiuwenInvokeOptions,
    OpenJiuwenStreamEventType, OpenJiuwenToolCallbacks, OpenJiuwenToolCard,
};
use crate::callback_tool::CallbackTool;
use crate::runtime::RuntimeInner;

pub struct OpenJiuwenReactAgent {
    pub runtime: Arc<RuntimeInner>,
    pub agent: Arc<tokio::sync::Mutex<ReActAgent>>,
    pub id: String,
    pub(crate) active_runs: Arc<Mutex<Vec<ActiveRun>>>,
    pub(crate) next_run_id: AtomicU64,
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
    let config: ReActAgentConfig = if config.is_null() {
        ReActAgentConfig::default()
    } else {
        serde_json::from_value(config).map_err(|e| e.to_string())?
    };
    let mut agent = agent.agent.blocking_lock();
    agent.configure(config);
    Ok(())
}

pub unsafe fn invoke(
    agent: &OpenJiuwenReactAgent,
    inputs: crate::abi::OpenJiuwenJsonView,
    options: Option<&OpenJiuwenInvokeOptions>,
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
        let mut task = tokio::spawn(async move {
            let mut guard = agent_ref.lock().await;
            let session = create_agent_session(session_id.as_deref(), Some(&agent_id));
            BaseAgent::invoke(&mut *guard, inputs, Some(session))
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
    let tool = CallbackTool::new(card, callbacks)?;
    let mut agent = agent.agent.blocking_lock();
    agent.ability_manager_mut().add_tool(Arc::new(tool));
    Ok(())
}

pub fn add_registered_tool(agent: &OpenJiuwenReactAgent, name: &str) -> Result<(), String> {
    let manager = openjiuwen_core::runner::runner::Runner::resource_mgr();
    let tool = agent
        .runtime
        .runtime
        .block_on(async { manager.read().await.get_tool(name) })
        .ok_or_else(|| format!("registered tool '{name}' not found"))?;
    agent
        .agent
        .blocking_lock()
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

pub unsafe fn card(agent: &OpenJiuwenReactAgent) -> serde_json::Value {
    let agent = agent.agent.blocking_lock();
    serde_json::to_value(agent.card()).unwrap_or(serde_json::Value::Null)
}

pub unsafe fn stream(
    agent: &OpenJiuwenReactAgent,
    inputs: crate::abi::OpenJiuwenJsonView,
    options: Option<&OpenJiuwenInvokeOptions>,
) -> Result<OpenJiuwenAgentStream, String> {
    let inputs = json_from_view(inputs)?;
    let task_id = task_id_from_inputs(&inputs);
    let query = inputs
        .get("query")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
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

    let task = agent.runtime.runtime.spawn(async move {
        let mut session = create_agent_session(session_id.as_deref(), Some(&agent_id));
        let mut stream_rx = match session.take_stream_rx() {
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
            agent.react_loop_stream(&mut session, &query).await
        });
        let abort = agent_task.abort_handle();
        let mut abort_guard = AbortOnDrop(Some(abort));
        tokio::pin!(agent_task);

        let result = loop {
            tokio::select! {
                chunk = stream_rx.recv() => {
                    match chunk {
                        Some(chunk) => {
                            if sender_for_task.send(StreamMessage {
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
                            break Err("stream channel closed before agent completed".to_string())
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
            let _ = sender_for_task.send(StreamMessage {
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
        let _ = sender_for_task.send(message);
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
