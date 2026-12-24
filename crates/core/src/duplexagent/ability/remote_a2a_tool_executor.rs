//! Streaming A2A remote-agent tool execution + remote-agent arg defaults.
//!
//! Mirrors Java `RemoteA2aToolExecutor` (extracted from
//! `DuplexAbilityManager`): when an ability lookup yields a streaming remote
//! agent, run the A2A streaming invoke; otherwise delegate to a local
//! fallback.
//!
//! Direct-drive dispatch ([`execute_remote_a2a_streaming`]) is the pure-Rust
//! `Ability::Agent` path: lookup the facade in the process-wide remote-agent
//! registry (mirrored by the JNI host at `nativeCreate`), drive
//! `invoke_streaming` (pure-Rust transport + tool-column forwarding via
//! `client_stream::send_streaming`), forward progress speak best-effort,
//! flush the terminal output, and build the `ToolMessage`. A registry miss or
//! non-streaming agent falls back to the Java dispatch path, which
//! materializes the lazy `ResourceMgr` supplier and mirrors the facade into
//! the registry.
//!
//! The arg defaults (subtask→query / conversation_id / deviceId — Java
//! `DemoRemoteAgentArgsRail` + the `putIfAbsent("conversation_id",
//! sessionId:callId)` inside `RemoteA2aToolExecutor.execute`) and the remote
//! error builder live here too.

#[cfg(feature = "a2a_remote")]
use std::collections::HashMap;
#[cfg(feature = "a2a_remote")]
use std::sync::Arc;

#[cfg(feature = "a2a_remote")]
use futures::StreamExt;
use serde_json::{Map, Value};

#[cfg(feature = "a2a_remote")]
use crate::agent_base::ability::{
    legacy_execution_error, parse_tool_args, remote_invocation_error, ToolExecutionEntry,
};
use crate::agent_base::ability_execution_error::AbilityExecutionError;
use crate::agent_base::rail::SessionRef;
#[cfg(feature = "a2a_remote")]
use crate::duplexagent::async_tasks::tool::async_mcp_tool::AsyncTaskKwargs;
use crate::duplexagent::delegation::delegation_tool_args_util;
#[cfg(feature = "a2a_remote")]
use crate::duplexagent::delegation::remote_a2a_progress_speak_bridge;
#[cfg(feature = "a2a_remote")]
use crate::duplexagent::remote_a2a_stream_bridge;
#[cfg(feature = "a2a_remote")]
use crate::duplexagent::schema::react_round_context;
#[cfg(feature = "a2a_remote")]
use crate::models::message::ToolMessage;
use crate::models::tool_call::ToolCall;
#[cfg(feature = "a2a_remote")]
use crate::remote_agent_access::{get_remote_agent, A2aCapableRemoteAgent, RemoteStreamFrame};
use crate::session::session::Session;
use crate::session::session_api::SessionApi;

/// Fill missing remote-agent tool args that Java rails normally inject before
/// dispatch (`DemoRemoteAgentArgsRail` subtask→query / `deviceId`,
/// `RemoteAgentDelegationRail` sticky `conversation_id`). No-op for non-`*-agent`
/// tools. JNI BeforeToolCall rails mutate a Java-side copy that is not written
/// back into Rust tool args — these defaults keep the multi-turn remote DA
/// resume path aligned.
///
/// Mirrors Java `RemoteA2aToolExecutor.execute`'s
/// `toolArgs.putIfAbsent("conversation_id", sessionId:callId)` plus the
/// `DemoRemoteAgentArgsRail` defaults (subtask→query + deviceId from session
/// env).
pub fn apply_remote_agent_arg_defaults(tool_call: &mut ToolCall, session: Option<&dyn SessionRef>) {
    if !delegation_tool_args_util::is_remote_agent_tool(&tool_call.name) {
        return;
    }
    let mut args = delegation_tool_args_util::parse_args(&tool_call.arguments);

    let has_query = args
        .get("query")
        .and_then(|v| v.as_str())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    if !has_query {
        if let Some(subtask) = args
            .get("subtask")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            args.insert("query".to_string(), Value::String(subtask.to_string()));
        }
    }

    let has_conversation_id = args
        .get("conversation_id")
        .and_then(|v| v.as_str())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    if !has_conversation_id {
        // Fallback only fires when the delegation rails did not run (they
        // inject the sticky delegate conversation_id unconditionally, matching
        // Java `RemoteAgentDelegationRail`). Mirror Java
        // `RemoteA2aToolExecutor.execute`'s
        // `putIfAbsent("conversation_id", sessionId + ":" + callId)` — a
        // per-call unique id, NOT the sticky delegate format.
        // Sticky multi-turn resume depends on HostDelegationRail rewriting
        // tool_args and the ability-manager body preferring those args
        // (Java `inputs.getToolArgs()` → `toolCall.setArguments`).
        if let Some(session_id) = session
            .and_then(|s| s.as_agent_session_api())
            .map(|s| s.session_id().to_string())
            .filter(|s| !s.trim().is_empty())
        {
            // Java concats `session.getSessionId() + ":" + toolCall.getId()` — a null
            // call id stringifies to the literal "null".
            let call_id = tool_call.id.as_deref().unwrap_or("null");
            args.insert(
                "conversation_id".to_string(),
                Value::String(format!("{session_id}:{call_id}")),
            );
        }
    }

    // Mirror DemoRemoteAgentArgsRail: fill deviceId from session env when the
    // LLM omitted it (required for DA Context Hub / metadata on A2A outbound).
    let has_device_id = args
        .get("deviceId")
        .and_then(|v| v.as_str())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    if !has_device_id {
        if let Some(device_id) = session
            .and_then(|s| s.as_agent_session_api())
            .and_then(|s| s.get_env("deviceId"))
            .and_then(|v| match v {
                Value::String(s) => {
                    let t = s.trim().to_string();
                    if t.is_empty() {
                        None
                    } else {
                        Some(t)
                    }
                }
                other => {
                    let t = other
                        .as_str()
                        .map(|s| s.trim().to_string())
                        .unwrap_or_else(|| other.to_string());
                    let t = t.trim().trim_matches('"').to_string();
                    if t.is_empty() {
                        None
                    } else {
                        Some(t)
                    }
                }
            })
        {
            args.insert("deviceId".to_string(), Value::String(device_id));
        }
    }

    tool_call.arguments = delegation_tool_args_util::to_json(&args);
}

/// Build the remote execution error — mirrors Java
/// `RemoteA2aToolExecutor.buildRemoteExecutionError`:
/// `AbilityExecutionError(AGENT_TOOL_EXECUTION_ERROR, message,
/// buildErrorToolMessage(toolCall, message))`.
pub fn build_remote_execution_error(tool_call: &ToolCall, message: &str) -> AbilityExecutionError {
    AbilityExecutionError::new(
        crate::common::exception::StatusCode::AgentToolExecutionError,
        message,
        super::tool_call_json_support::build_error_tool_message(tool_call, message),
    )
}

/// Direct-drive streaming A2A execution for `Ability::Agent` — the Rust port of
/// Java `DuplexAbilityManager.executeSingleToolCallWithA2a` (lookup → defaults
/// → invokeStreaming → flush → ToolMessage) without the `JniCallbackTool`
/// round-trip.
///
/// Returns `Ok(None)` when the Rust-direct path cannot run: the agent is not
/// in the remote-agent registry (the demo's lazy `ResourceMgr.addAgent`
/// supplier has not been materialized yet) or streaming is disabled. The
/// caller falls back to the Java dispatch path, which materializes the agent
/// and mirrors the facade into the registry (`nativeCreate`), so a later call
/// hits this path directly.
#[cfg(feature = "a2a_remote")]
pub async fn execute_remote_a2a_streaming(
    tool_call: &ToolCall,
    session: Option<&Session>,
    agent_id: &str,
    invoke_kwargs: &AsyncTaskKwargs,
) -> Result<Option<ToolExecutionEntry>, AbilityExecutionError> {
    execute_remote_a2a_streaming_detailed(tool_call, session, agent_id, invoke_kwargs)
        .await
        .map_err(legacy_execution_error)
}

#[cfg(feature = "a2a_remote")]
pub(super) async fn execute_remote_a2a_streaming_detailed(
    tool_call: &ToolCall,
    session: Option<&Session>,
    agent_id: &str,
    invoke_kwargs: &AsyncTaskKwargs,
) -> Result<Option<ToolExecutionEntry>, AbilityExecutionError> {
    let Some(agent) = get_remote_agent(agent_id) else {
        return Ok(None);
    };
    if !agent.is_streaming_enabled() {
        return Ok(None);
    }

    // Java `executeSingleToolCallWithA2a`: parseToolArgs + putIfAbsent
    // `conversation_id` (the rail defaults — subtask→query / deviceId — were
    // already applied at the manager level before dispatch), then streaming
    // invoke. The conversation_id default itself is the shared base helper —
    // one rule for both the duplex streaming path and the react batch path.
    let mut tc = tool_call.clone();
    let mut args = parse_tool_args(&tc.arguments);
    {
        let mut inputs: std::collections::HashMap<String, Value> = args
            .as_object()
            .map(|o| o.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default();
        crate::agent_base::ability::apply_remote_invoke_defaults(&mut inputs, &tc, session);
        if !inputs.is_empty() {
            args = Value::Object(inputs.into_iter().collect());
        }
    }
    if let Some(id) = tc.id.as_deref().filter(|s| !s.trim().is_empty()) {
        // Host tool_call_id for A2A mid-flight tool-column routing (the Java
        // AbilityManager wrapper injects it; the duplex direct path may not
        // have it yet — inject defensively).
        if let Some(obj) = args.as_object_mut() {
            obj.entry("_ojw_host_tool_call_id".to_string())
                .or_insert_with(|| Value::String(id.to_string()));
        }
    }
    let inputs: HashMap<String, Value> = args
        .as_object()
        .map(|o| o.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();
    let tool_name = tc.name.clone();

    // Bounded channel drained inline on the SAME task: the transport provider
    // resolves the per-invoke endpoint on the calling thread (the Java session
    // thread drives the react loop via block_on — the agentCardResolver reads
    // thread-local session state), so frame handling must not hop onto a
    // spawned worker. `tokio::join!` interleaves the drain with the invoke, so
    // the bounded channel cannot deadlock.
    let (tx, mut rx) = futures::channel::mpsc::channel::<RemoteStreamFrame>(64);
    let invoke = agent.invoke_streaming(inputs, tx);
    // Java passes the live `AgentCallbackContext` to
    // `RemoteA2aProgressSpeakBridge.forward`. Rust's direct executor receives
    // the same state in the typed `AsyncTaskKwargs`; keep owned handles alive
    // across the joined invoke/drain futures and pass the corresponding host,
    // task-scoped session and ContextEngine to every progress frame.
    let progress_controller = invoke_kwargs.controller.clone();
    let progress_host = progress_controller
        .as_ref()
        .and_then(|controller| controller.host_agent());
    let progress_session = invoke_kwargs.session.clone();
    let progress_emitter = react_round_context::current_stream_event_emitter();
    let progress_context_engine = progress_controller
        .as_ref()
        .map(|controller| Arc::clone(controller.context_engine()));
    let drain = async {
        while let Some(frame) = rx.next().await {
            // Mirrors Java `RemoteA2aToolExecutor`: progress and cancellation
            // frames use the same live callback context as the tool call, so
            // they can publish async UI events and commit the synthetic U/A
            // pair into the shared SA history.
            if let Some(payload) = &frame.payload {
                remote_a2a_progress_speak_bridge::forward(
                    payload,
                    progress_host.as_deref(),
                    progress_session.as_ref().map(|session| session.get_inner()),
                    progress_emitter.as_deref(),
                    &tool_name,
                    progress_context_engine.as_ref(),
                )
                .await;
            }
        }
    };
    let (merged, ()) = tokio::join!(invoke, drain);
    let merged = merged.map_err(|e| {
        let message = format!("Agent execution error: {}", e.message());
        remote_invocation_error(tool_call, e, &message)
    })?;
    let merged_value = serde_json::to_value(&merged).unwrap_or(Value::Null);
    // Mirrors Java: bridge flush right after invoke returns (a barged navi
    // COMPLETE that only lands on the merged map still reaches SSE).
    remote_a2a_stream_bridge::flush_final_output_for_call(
        &merged_value,
        &tool_name,
        tc.id.as_deref(),
    );
    // Java `formatToolResultContent(stringifyRemoteResult(map))`: prefer the
    // nested output/response value first (strings stay unquoted), else the
    // whole map.
    let unwrapped = merged_value
        .as_object()
        .map(|m| super::tool_call_json_support::stringify_remote_result(m))
        .unwrap_or_else(|| merged_value.clone());
    let content = super::tool_call_json_support::format_tool_result_content(&unwrapped);
    let tool_message = ToolMessage::new(tc.id.as_deref().unwrap_or(""), &content);
    Ok(Some(ToolExecutionEntry {
        result: merged_value,
        tool_message: Some(tool_message),
    }))
}

/// Mirror Java `ToolExecutionEntry(result, toolMessage)` helper used by the
/// remote path when the result map carries no `output`/`response`.
pub fn stringify_remote_result(map: &Map<String, Value>) -> Value {
    super::tool_call_json_support::stringify_remote_result(map)
}
