//! Streaming A2A remote-agent tool execution + remote-agent arg defaults.
//!
//! Mirrors Java `RemoteA2aToolExecutor` (extracted from
//! `DuplexAbilityManager`): when an ability lookup yields a streaming remote
//! agent, run the A2A streaming invoke; otherwise delegate to a local
//! fallback.
//!
//! **Rust deferral — equivalence note**: the streaming A2A execute
//! (`lookup → invoke → forward/flush`) is already fully wired across the
//! rust-core / JNI-thin-shell seam, so no separate in-core
//! `RemoteA2aToolExecutor.execute` is needed:
//!
//! - **lookup** (`AgentCard` → `A2aCapableRemoteAgent` + `isStreamingEnabled`):
//!   Java thin-shell `DuplexAbilityManager.executeSingleToolCallWithA2a`
//!   (inlined copy of `RemoteA2aToolExecutor.execute`) resolves via
//!   `Runner.resourceMgr().getAgent`.
//! - **invoke**: rust core `StreamingRemoteAgent::invoke_streaming`
//!   (`runner/remoteclient.rs`) drives `client.stream(...)` and merges the
//!   terminal result — `jni_streaming_remote_agent.rs` bridges it as the Java
//!   `invokeStreaming` native.
//! - **forward**: mid-flight `RemoteStreamFrame`s drain to the Java
//!   `Consumer` (forwarder task awaited before native return, so the terminal
//!   frame cannot race the COMPLETED event) and land in the SA tool column via
//!   `RemoteA2aStreamBridge.forward` / `JniRemoteToolColumn`.
//! - **flush**: Java thin-shell `flushFinalOutput` (bridge + JniRemoteToolColumn)
//!   runs right after invoke returns, so a barged navi COMPLETE that only lands
//!   on the merged map still reaches SSE.
//!
//! The rust core side owns the *arg defaults* (subtask→query / conversation_id
//! / deviceId — Java `DemoRemoteAgentArgsRail` + the
//! `putIfAbsent("conversation_id", sessionId:callId)` inside
//! `RemoteA2aToolExecutor.execute`) and the remote error builder.

use serde_json::{Map, Value};

use crate::duplexagent::delegation::delegation_tool_args_util;
use crate::foundation::llm::tool_call::ToolCall;
use crate::single_agent::ability_execution_error::AbilityExecutionError;
use crate::single_agent::rail::SessionRef;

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
            let call_id = tool_call.id.as_deref().unwrap_or("");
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

/// Mirror Java `ToolExecutionEntry(result, toolMessage)` helper used by the
/// remote path when the result map carries no `output`/`response`.
pub fn stringify_remote_result(map: &Map<String, Value>) -> String {
    super::tool_call_json_support::stringify_remote_result(map)
}
