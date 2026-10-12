//! DuplexReActAgent C ABI surface — handle over the core duplex agent.
//!
//! Unlike [`crate::agent::OpenJiuwenReactAgent`] (which wraps a `ReActAgent`
//! in an `Arc<Mutex>`), the duplex agent is `Arc<DuplexReActAgent>` — the
//! core constructor returns `Arc<Self>` because the host back-ref requires
//! shared ownership. Registration into the core duplex registry is done at
//! `new` time so the agent is reachable by the A2A server executor and the
//! expose path.

use std::sync::{mpsc, Arc};

use openjiuwen_core::agents::ReActAgentConfig;
use openjiuwen_core::context::ContextEngineConfig;
use openjiuwen_core::duplexagent::agent_registry;
use openjiuwen_core::duplexagent::duplex_react_agent::DuplexReActAgent;
use openjiuwen_core::duplexagent::react::react_runtime_config::ReactRuntimeConfig;
use openjiuwen_core::session::{create_agent_session, StreamMode};

use crate::abi::{
    json_from_view, string_from_view, OpenJiuwenAgentCard, OpenJiuwenInvokeOptions,
    OpenJiuwenStreamEventType,
};
use crate::agent::{build_agent_card, StreamMessage};
use crate::runtime::RuntimeInner;

pub struct OpenJiuwenDuplexAgent {
    pub runtime: Arc<RuntimeInner>,
    pub agent: Arc<DuplexReActAgent>,
    pub id: String,
}

pub struct OpenJiuwenDuplexAgentStream {
    pub receiver: std::sync::Mutex<mpsc::Receiver<StreamMessage>>,
    pub sender: mpsc::Sender<StreamMessage>,
    pub abort: tokio::task::AbortHandle,
}

impl Drop for OpenJiuwenDuplexAgentStream {
    fn drop(&mut self) {
        self.abort.abort();
    }
}

/// Parsed duplex-agent configuration from the JSON blob.
struct DuplexConfig {
    react_config: ReActAgentConfig,
    system_prompt: String,
    llm_streaming: bool,
    context_engine_config: Option<ContextEngineConfig>,
}

/// Parse the configure JSON into a [`ReactRuntimeConfig`].
///
/// Supported keys (all optional unless noted):
/// - `model_provider` / `api_key` / `api_base` / `model_name` — model client
///   settings forwarded to `ReActAgentConfig::configure_model_client`.
/// - `verify_ssl` — boolean, default `true`.
/// - `system_prompt` — string, default `""`.
/// - `max_iterations` — u32, default `5` (core default).
/// - `llm_streaming` — boolean, default `false`.
/// - `context_engine` — object, parsed as `ContextEngineConfig`.
fn parse_duplex_config(config: serde_json::Value) -> Result<DuplexConfig, String> {
    if config.is_null() {
        let mut react_config = ReActAgentConfig::new();
        react_config.configure_model_client("", "", "", "", true);
        return Ok(DuplexConfig {
            react_config,
            system_prompt: String::new(),
            llm_streaming: false,
            context_engine_config: None,
        });
    }

    let model_provider = config
        .get("model_provider")
        .and_then(|v| v.as_str())
        .unwrap_or("openai");
    let api_key = config
        .get("api_key")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let api_base = config
        .get("api_base")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let model_name = config
        .get("model_name")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let verify_ssl = config
        .get("verify_ssl")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let system_prompt = config
        .get("system_prompt")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let max_iterations = config
        .get("max_iterations")
        .and_then(|v| v.as_u64())
        .map(|v| v as u32)
        .unwrap_or(5);
    let llm_streaming = config
        .get("llm_streaming")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let context_engine_config = match config.get("context_engine") {
        Some(v) if !v.is_null() => {
            Some(serde_json::from_value(v.clone()).map_err(|e| {
                format!("invalid context_engine config: {e}")
            })?)
        }
        _ => None,
    };

    let mut react_config = ReActAgentConfig::new();
    react_config
        .configure_model_client(model_provider, api_key, api_base, model_name, verify_ssl)
        .configure_max_iterations(max_iterations);

    Ok(DuplexConfig {
        react_config,
        system_prompt,
        llm_streaming,
        context_engine_config,
    })
}

fn build_runtime_config(config: &DuplexConfig) -> ReactRuntimeConfig {
    ReactRuntimeConfig::builder()
        .react_config(config.react_config.clone())
        .system_prompt(config.system_prompt.clone())
        .llm_streaming(config.llm_streaming)
        .build()
}

/// Create a duplex agent: build card + config, construct the core agent,
/// register it in the duplex registry, and wrap it in the C ABI handle.
///
/// `runtime` is the capi runtime handle (provides the tokio runtime for
/// `block_on`). `card` is the C ABI agent card. `config` is the JSON
/// configure blob (see [`parse_duplex_config`]).
pub unsafe fn new(
    runtime: &Arc<RuntimeInner>,
    card: &OpenJiuwenAgentCard,
    config: crate::abi::OpenJiuwenJsonView,
) -> Result<OpenJiuwenDuplexAgent, String> {
    let card = build_agent_card(card)?;
    let config = json_from_view(config)?;
    let parsed = parse_duplex_config(config)?;
    let runtime_config = build_runtime_config(&parsed);
    let id = card.id().to_string();

    let agent = runtime.runtime.block_on(async {
        DuplexReActAgent::new(card, runtime_config, parsed.context_engine_config)
            .await
            .map_err(|e| e.message().to_string())
    })?;

    agent_registry::register_duplex_react_agent(&id, Arc::clone(&agent));

    Ok(OpenJiuwenDuplexAgent {
        runtime: Arc::clone(runtime),
        agent,
        id,
    })
}

/// Invoke the duplex agent (batch / non-streaming).
pub unsafe fn invoke(
    agent: &OpenJiuwenDuplexAgent,
    inputs: crate::abi::OpenJiuwenJsonView,
    options: Option<&OpenJiuwenInvokeOptions>,
) -> Result<serde_json::Value, String> {
    let inputs = json_from_view(inputs)?;
    let session_id = options
        .map(|o| string_from_view(o.session_id))
        .transpose()?
        .filter(|s| !s.is_empty());
    let timeout_ms = options.map(|o| o.timeout_ms).unwrap_or(0);
    let agent_ref = Arc::clone(&agent.agent);
    let agent_id = agent.id.clone();

    agent.runtime.runtime.block_on(async move {
        let session = create_agent_session(session_id.as_deref(), Some(&agent_id));
        let fut = agent_ref.invoke_controller(inputs, &session);
        if timeout_ms == 0 {
            fut.await
                .map(|output| serde_json::to_value(output).unwrap_or(serde_json::Value::Null))
                .map_err(|e| e.message().to_string())
        } else {
            tokio::select! {
                result = fut => result
                    .map(|output| serde_json::to_value(output).unwrap_or(serde_json::Value::Null))
                    .map_err(|e| e.message().to_string()),
                _ = tokio::time::sleep(std::time::Duration::from_millis(timeout_ms)) => {
                    Err(format!("duplex agent invoke timed out after {timeout_ms} ms"))
                }
            }
        }
    })
}

/// Stream the duplex agent. Returns a handle whose events can be polled.
///
/// The bridge spawns a tokio task that drives `stream_via_controller` and
/// forwards each `ControllerOutputChunk` as a `StreamMessage::Chunk` into a
/// std mpsc channel. The terminal event is `Completed` (with the final
/// chunk's payload) or `Error`.
pub unsafe fn stream(
    agent: &OpenJiuwenDuplexAgent,
    inputs: crate::abi::OpenJiuwenJsonView,
    options: Option<&OpenJiuwenInvokeOptions>,
) -> Result<OpenJiuwenDuplexAgentStream, String> {
    let inputs = json_from_view(inputs)?;
    let session_id = options
        .map(|o| string_from_view(o.session_id))
        .transpose()?
        .filter(|s| !s.is_empty());
    let agent_ref = Arc::clone(&agent.agent);
    let agent_id = agent.id.clone();
    let (sender, receiver) = mpsc::channel();
    let sender_for_task = sender.clone();

    let task = agent.runtime.runtime.spawn(async move {
        let session = create_agent_session(session_id.as_deref(), Some(&agent_id));
        let stream_modes = None::<Vec<StreamMode>>;
        let mut controller_stream = match agent_ref
            .stream_via_controller(inputs, &session, stream_modes)
            .await
        {
            Ok(s) => s,
            Err(e) => {
                let _ = sender_for_task.send(StreamMessage {
                    type_: OpenJiuwenStreamEventType::Error,
                    payload: serde_json::json!({"message": e.message()}),
                });
                return;
            }
        };

        loop {
            match controller_stream.next().await {
                Ok(Some(chunk)) => {
                    let payload = serde_json::to_value(&chunk).unwrap_or(serde_json::Value::Null);
                    if sender_for_task
                        .send(StreamMessage {
                            type_: OpenJiuwenStreamEventType::Chunk,
                            payload,
                        })
                        .is_err()
                    {
                        return;
                    }
                }
                Ok(None) => {
                    let _ = sender_for_task.send(StreamMessage {
                        type_: OpenJiuwenStreamEventType::Completed,
                        payload: serde_json::json!({"message": "stream completed"}),
                    });
                    return;
                }
                Err(e) => {
                    let _ = sender_for_task.send(StreamMessage {
                        type_: OpenJiuwenStreamEventType::Error,
                        payload: serde_json::json!({"message": e.message()}),
                    });
                    return;
                }
            }
        }
    });

    Ok(OpenJiuwenDuplexAgentStream {
        receiver: std::sync::Mutex::new(receiver),
        sender,
        abort: task.abort_handle(),
    })
}

/// Free the duplex agent: remove from the registry and drop the handle.
pub unsafe fn free(agent: OpenJiuwenDuplexAgent) {
    agent_registry::remove_duplex_react_agent(&agent.id);
    drop(agent);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_config_defaults() {
        let config = parse_duplex_config(serde_json::Value::Null).unwrap();
        assert_eq!(config.system_prompt, "");
        assert!(!config.llm_streaming);
        assert!(config.context_engine_config.is_none());
    }

    #[test]
    fn parse_config_reads_fields() {
        let config = parse_duplex_config(serde_json::json!({
            "model_provider": "OpenAI",
            "api_key": "sk-test",
            "api_base": "https://api.example.com",
            "model_name": "gpt-4",
            "verify_ssl": false,
            "system_prompt": "You are a helpful assistant.",
            "max_iterations": 10,
            "llm_streaming": true,
        }))
        .unwrap();
        assert_eq!(config.system_prompt, "You are a helpful assistant.");
        assert!(config.llm_streaming);
        assert!(config.context_engine_config.is_none());
    }

    #[test]
    fn parse_config_with_context_engine() {
        let config = parse_duplex_config(serde_json::json!({
            "context_engine": {
                "max_context_message_num": 100,
            }
        }))
        .unwrap();
        assert!(config.context_engine_config.is_some());
    }

    #[test]
    fn parse_config_rejects_bad_context_engine() {
        let result = parse_duplex_config(serde_json::json!({
            "context_engine": "not-an-object"
        }));
        assert!(result.is_err());
    }

    #[test]
    fn build_runtime_config_maps_fields() {
        let mut react_config = ReActAgentConfig::new();
        react_config
            .configure_model_client("OpenAI", "key", "https://api.example.com", "gpt-4", true)
            .configure_max_iterations(8);
        let parsed = DuplexConfig {
            react_config,
            system_prompt: "test prompt".to_string(),
            llm_streaming: true,
            context_engine_config: None,
        };
        let runtime_config = build_runtime_config(&parsed);
        assert_eq!(runtime_config.system_prompt(), "test prompt");
        assert!(runtime_config.is_llm_streaming());
        assert_eq!(runtime_config.react_config().max_iterations, 8);
    }
}
