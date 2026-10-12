//! A2A remote-message C ABI surface — direct invocation of an attached remote
//! agent (batch + streaming), bypassing the local-agent planner.
//!
//! Both entry points resolve the remote facade through the core registry
//! (`remote_agent_access::get_remote_agent`); a missing id means the remote
//! was never attached (or was detached) and is reported as an error.
//!
//! Threading: `remote_invoke` `block_on`s the core async call on the shared
//! tokio runtime ([`crate::runtime::shared_runtime`]) and therefore must not
//! be called from a tokio runtime worker thread. `remote_invoke_streaming`
//! only *spawns* the streaming task on the shared runtime and returns
//! immediately, so it is safe to call from any thread.
//!
//! Streaming bridge: the core `A2aCapableRemoteAgent::invoke_streaming` sink
//! is a `futures::channel::mpsc::Sender<RemoteStreamFrame>` while the capi
//! stream contract polls a `std::sync::mpsc::Receiver<StreamMessage>`. The
//! spawned task reads frames off the futures receiver with
//! `futures::StreamExt::next()` and forwards each one as a [`StreamMessage`]
//! into the std channel — the same handle shape as
//! [`crate::agent::OpenJiuwenAgentStream`], so the existing
//! `openjiuwen_agent_stream_poll` / `_cancel` / `_free` ABI functions drive it
//! unchanged.

use std::collections::HashMap;
use std::sync::mpsc;

use futures::StreamExt;
use openjiuwen_core::remote_agent_access::{get_remote_agent, RemoteStreamFrame};

use crate::abi::OpenJiuwenStreamEventType;
use crate::agent::{OpenJiuwenAgentStream, StreamMessage};
use crate::runtime::shared_runtime;

/// Convert the caller-supplied inputs JSON into the core's
/// `HashMap<String, Value>` input map. The inputs must be a JSON object —
/// the A2A message shape is key/value by construction, so a scalar or array
/// is a caller bug and rejected here rather than silently wrapped.
fn inputs_to_map(inputs: serde_json::Value) -> Result<HashMap<String, serde_json::Value>, String> {
    match inputs {
        serde_json::Value::Object(map) => Ok(map.into_iter().collect()),
        serde_json::Value::Null => Ok(HashMap::new()),
        other => Err(format!(
            "a2a remote inputs must be a JSON object, got {}",
            match other {
                serde_json::Value::Array(_) => "an array",
                serde_json::Value::String(_) => "a string",
                serde_json::Value::Number(_) => "a number",
                serde_json::Value::Bool(_) => "a boolean",
                _ => "a non-object value",
            }
        )),
    }
}

/// Invoke an attached remote agent (batch / non-streaming). Returns the
/// merged result map as a JSON object.
pub fn remote_invoke(
    agent_id: &str,
    inputs: serde_json::Value,
    timeout_seconds: f64,
) -> Result<serde_json::Value, String> {
    if agent_id.trim().is_empty() {
        return Err("a2a remote_invoke: agent_id must not be empty".to_string());
    }
    let facade = get_remote_agent(agent_id)
        .ok_or_else(|| format!("a2a remote_invoke: remote agent '{agent_id}' is not attached"))?;
    let inputs_map = inputs_to_map(inputs)?;
    let result = shared_runtime()
        .block_on(facade.invoke(inputs_map, timeout_seconds))
        .map_err(|e| e.message().to_string())?;
    Ok(serde_json::Value::Object(result.into_iter().collect()))
}

/// Translate one core [`RemoteStreamFrame`] into the capi [`StreamMessage`]
/// contract: a frame carrying `error` becomes the terminal `Error` event;
/// `done == Some(true)` becomes the terminal `Completed` event (with the
/// frame's payload, or an empty object when absent); anything else with a
/// payload is a `Chunk`. A frame with neither payload nor error nor done is
/// dropped (`None`).
fn frame_to_message(frame: RemoteStreamFrame) -> Option<StreamMessage> {
    if let Some(error) = frame.error {
        return Some(StreamMessage {
            type_: OpenJiuwenStreamEventType::Error,
            payload: serde_json::json!({"message": error}),
        });
    }
    if frame.done == Some(true) {
        return Some(StreamMessage {
            type_: OpenJiuwenStreamEventType::Completed,
            payload: frame.payload.unwrap_or_else(|| serde_json::json!({})),
        });
    }
    frame.payload.map(|payload| StreamMessage {
        type_: OpenJiuwenStreamEventType::Chunk,
        payload,
    })
}

/// Stream an attached remote agent. Returns a stream handle whose events are
/// polled with the existing `openjiuwen_agent_stream_*` ABI functions.
///
/// The spawned task drives `invoke_streaming` on the shared runtime: it
/// forwards each `RemoteStreamFrame` from the futures-mpsc sink into the std
/// mpsc channel as a [`StreamMessage`]. The terminal event is `Completed`
/// (done frame, or the final result map when the core returned without one)
/// or `Error` (frame error or invoke failure). Dropping the returned handle
/// aborts the task (see [`OpenJiuwenAgentStream`]'s `Drop`).
pub fn remote_invoke_streaming(
    agent_id: &str,
    inputs: serde_json::Value,
) -> Result<OpenJiuwenAgentStream, String> {
    if agent_id.trim().is_empty() {
        return Err("a2a remote_invoke_streaming: agent_id must not be empty".to_string());
    }
    let facade = get_remote_agent(agent_id).ok_or_else(|| {
        format!("a2a remote_invoke_streaming: remote agent '{agent_id}' is not attached")
    })?;
    let inputs_map = inputs_to_map(inputs)?;

    let (sender, receiver) = mpsc::channel();
    let sender_for_task = sender.clone();

    let task = shared_runtime().spawn(async move {
        // futures mpsc with a small buffer: the core sender never blocks on
        // the bridge; the std-mpsc consumer applies the backpressure that the
        // C caller's poll cadence implies.
        let (sink, mut frames) = futures::channel::mpsc::channel(8);
        let invoke = facade.invoke_streaming(inputs_map, sink);
        tokio::pin!(invoke);

        let mut terminal_sent = false;
        // Drive frames and the invoke future until the invoke resolves.
        // Frames that arrive before the terminal signal are forwarded as
        // Chunks; the first done/error frame is the terminal event.
        let result = loop {
            tokio::select! {
                frame = frames.next() => {
                    match frame {
                        Some(frame) => {
                            let is_terminal =
                                frame.done == Some(true) || frame.error.is_some();
                            if let Some(message) = frame_to_message(frame) {
                                if sender_for_task.send(message).is_err() {
                                    return;
                                }
                            }
                            if is_terminal {
                                terminal_sent = true;
                            }
                        }
                        // Sender dropped without a done frame: fall through to
                        // the invoke result below.
                        None => break (&mut invoke).await,
                    }
                }
                result = &mut invoke => break result,
            }
        };

        // Drain any frames the core sent before the invoke future resolved
        // but that sat in the buffer when the invoke branch won the select.
        while let Ok(Some(frame)) = frames.try_next() {
            if terminal_sent {
                break;
            }
            let is_terminal = frame.done == Some(true) || frame.error.is_some();
            if let Some(message) = frame_to_message(frame) {
                if sender_for_task.send(message).is_err() {
                    return;
                }
            }
            if is_terminal {
                terminal_sent = true;
            }
        }

        if !terminal_sent {
            let message = match result {
                Ok(result) => StreamMessage {
                    type_: OpenJiuwenStreamEventType::Completed,
                    payload: serde_json::Value::Object(result.into_iter().collect()),
                },
                Err(e) => StreamMessage {
                    type_: OpenJiuwenStreamEventType::Error,
                    payload: serde_json::json!({"message": e.message()}),
                },
            };
            let _ = sender_for_task.send(message);
        }
    });

    Ok(OpenJiuwenAgentStream {
        receiver: std::sync::Mutex::new(receiver),
        sender,
        abort: task.abort_handle(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inputs_to_map_accepts_objects_and_null() {
        let map = inputs_to_map(serde_json::json!({"query": "hi"})).unwrap();
        assert_eq!(map["query"], serde_json::json!("hi"));
        assert!(inputs_to_map(serde_json::Value::Null).unwrap().is_empty());
        assert!(inputs_to_map(serde_json::json!({})).unwrap().is_empty());
    }

    #[test]
    fn inputs_to_map_rejects_non_objects() {
        assert!(inputs_to_map(serde_json::json!([1, 2])).is_err());
        assert!(inputs_to_map(serde_json::json!("s")).is_err());
        assert!(inputs_to_map(serde_json::json!(1)).is_err());
        assert!(inputs_to_map(serde_json::json!(true)).is_err());
    }

    #[test]
    fn remote_invoke_rejects_blank_id() {
        assert!(remote_invoke("  ", serde_json::json!({}), 0.0).is_err());
    }

    #[test]
    fn remote_invoke_unknown_agent_is_not_attached() {
        let err = remote_invoke("capi-test-no-such-agent", serde_json::json!({}), 0.0)
            .unwrap_err();
        assert!(
            err.contains("capi-test-no-such-agent"),
            "error must name the agent: {err}"
        );
        assert!(
            err.contains("not attached"),
            "error must say the agent is not attached: {err}"
        );
    }

    #[test]
    fn remote_invoke_streaming_rejects_blank_id() {
        assert!(remote_invoke_streaming("  ", serde_json::json!({})).is_err());
    }

    #[test]
    fn remote_invoke_streaming_unknown_agent_is_not_attached() {
        let err = match remote_invoke_streaming("capi-test-no-such-agent", serde_json::json!({})) {
            Ok(_) => panic!("expected error for unknown agent"),
            Err(e) => e,
        };
        assert!(
            err.contains("capi-test-no-such-agent"),
            "error must name the agent: {err}"
        );
        assert!(
            err.contains("not attached"),
            "error must say the agent is not attached: {err}"
        );
    }

    #[test]
    fn frame_to_message_maps_terminal_and_chunk() {
        let chunk = frame_to_message(RemoteStreamFrame {
            payload: Some(serde_json::json!({"delta": "a"})),
            done: Some(false),
            error: None,
        })
        .unwrap();
        assert_eq!(chunk.type_, OpenJiuwenStreamEventType::Chunk);
        assert_eq!(chunk.payload["delta"], "a");

        let done = frame_to_message(RemoteStreamFrame {
            payload: Some(serde_json::json!({"out": 1})),
            done: Some(true),
            error: None,
        })
        .unwrap();
        assert_eq!(done.type_, OpenJiuwenStreamEventType::Completed);
        assert_eq!(done.payload["out"], 1);

        let err = frame_to_message(RemoteStreamFrame {
            payload: None,
            done: None,
            error: Some("boom".to_string()),
        })
        .unwrap();
        assert_eq!(err.type_, OpenJiuwenStreamEventType::Error);
        assert_eq!(err.payload["message"], "boom");

        // An empty frame carries no event.
        assert!(frame_to_message(RemoteStreamFrame::default()).is_none());
    }
}
