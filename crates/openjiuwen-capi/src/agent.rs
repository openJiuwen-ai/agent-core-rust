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
    let session_id = options
        .map(|o| string_from_view(o.session_id))
        .transpose()?
        .filter(|s| !s.is_empty());
    let timeout_ms = options.map(|o| o.timeout_ms).unwrap_or(0);
    let agent_id = agent.id.clone();
    let agent_ref = agent.agent.clone();

    agent.runtime.runtime.block_on(async move {
        let run = async {
            let mut guard = agent_ref.lock().await;
            let session = create_agent_session(session_id.as_deref(), Some(&agent_id));
            BaseAgent::invoke(&mut *guard, inputs, Some(session))
                .await
                .map_err(|e| e.message().to_string())
        };
        if timeout_ms == 0 {
            run.await
        } else {
            tokio::time::timeout(Duration::from_millis(timeout_ms), run)
                .await
                .map_err(|_| format!("agent invoke timed out after {timeout_ms} ms"))?
        }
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
                        None => break Err("stream channel closed before agent completed".to_string()),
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
    });

    Ok(OpenJiuwenAgentStream {
        receiver: Mutex::new(receiver),
        sender,
        abort: task.abort_handle(),
    })
}
