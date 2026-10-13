//! Runner NAPI surface (M4): Rust `Runner` lifecycle + agent execution.
//!
//! Mirrors `crates/openjiuwen-jni/src/jni_runner.rs`, translated from JNI to
//! NAPI. ArkTS calls `runnerStart`/`runnerStop`/`runnerIsStarted`/`runnerRelease`/
//! `runnerSetConfig` for the lifecycle facade, `runnerRunAgent`/
//! `runnerRunAgentStreaming` for agent execution, `runnerGenerateWorkflowKey`
//! and `runnerAddCallbackTool` for tool dispatch.

use openjiuwen_core::controller::{ControllerOutput, ControllerOutputChunk, ControllerOutputPayload};
use openjiuwen_core::controller::DataFrame;
use openjiuwen_core::tools::ToolCard;
// `RustRunnerConfig` is consumed only by the ohos-gated `runner_set_config_cb`.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::common::runner_config::RunnerConfig as RustRunnerConfig;
use openjiuwen_core::runner::Runner;

// ============================================================
// Pure-logic helpers (host-testable — no NAPI FFI)
// ============================================================

/// Reduce a `ControllerOutput` JSON value to a `{output, result_type}` answer
/// map. Mirrors `ControllerOutputUtil.toAnswerMap`: walk the `task_completion`
/// chunk payloads, prefer a Json DataFrame whose `data` object carries an
/// `output` key, else the first non-blank Text DataFrame. Falls back to
/// `{output: "", result_type: "answer"}`.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn extract_controller_answer(output_json: &serde_json::Value) -> serde_json::Value {
    let output: ControllerOutput = match serde_json::from_value(output_json.clone()) {
        Ok(o) => o,
        Err(_) => return serde_json::json!({"output": "", "result_type": "answer"}),
    };
    if let Some(chunks) = output.data_as_chunks() {
        for chunk in chunks {
            if let Some(v) = extract_answer_from_payload(&chunk.controller_payload) {
                return v;
            }
        }
    }
    serde_json::json!({"output": "", "result_type": "answer"})
}

/// Per-chunk variant of [`extract_controller_answer`]; returns `Null` when the
/// chunk carries no answer so the streaming path can filter it out.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn extract_controller_chunk_answer(chunk: &ControllerOutputChunk) -> serde_json::Value {
    extract_answer_from_payload(&chunk.controller_payload).unwrap_or(serde_json::Value::Null)
}

/// Extract a `{output, result_type}` answer from a controller payload. Only
/// `task_completion` payloads carry the final answer; other payload types
/// (processing / task_interaction / task_failed / all_tasks_processed) are
/// skipped so they don't shadow the real answer.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
fn extract_answer_from_payload(payload: &ControllerOutputPayload) -> Option<serde_json::Value> {
    if payload.type_ != "task_completion" {
        return None;
    }
    for df in &payload.data {
        match df {
            DataFrame::Json { data } => {
                if let Some(obj) = data.as_object() {
                    if let Some(out) = obj.get("output") {
                        return Some(serde_json::json!({
                            "output": out,
                            "result_type": obj
                                .get("result_type")
                                .cloned()
                                .unwrap_or(serde_json::json!("answer")),
                        }));
                    }
                }
            }
            DataFrame::Text { text } => {
                if !text.trim().is_empty() {
                    return Some(serde_json::json!({"output": text, "result_type": "answer"}));
                }
            }
            _ => {}
        }
    }
    None
}

/// Build the workflow cache key (mirrors `Runner::generate_workflow_key`). A
/// null/empty `workflow_version` collapses to `None`, yielding `"{workflowId}_"`.
/// Only exercised by host tests (the OHOS callback calls `Runner::generate_
/// workflow_key` directly), so `allow(dead_code)` covers the ohos build.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
#[cfg_attr(target_env = "ohos", allow(dead_code))]
pub(crate) fn generate_workflow_key(workflow_id: &str, workflow_version: &str) -> String {
    let version = if workflow_version.is_empty() {
        None
    } else {
        Some(workflow_version)
    };
    Runner::generate_workflow_key(workflow_id, version)
}

/// Parse a tool-card JSON into a `ToolCard` (shared shape with
/// `napi_react_agent::parse_tool_card`). Host-testable.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn parse_runner_tool_card(tc_str: &str) -> ToolCard {
    let tc_value: serde_json::Value = serde_json::from_str(tc_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));
    let tool_name = tc_value
        .get("name")
        .and_then(|n| n.as_str())
        .unwrap_or("");
    let tool_id = tc_value
        .get("id")
        .and_then(|i| i.as_str())
        .unwrap_or(tool_name);
    let tool_desc = tc_value
        .get("description")
        .and_then(|d| d.as_str())
        .unwrap_or("");
    let params = tc_value
        .get("input_params")
        .cloned()
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));
    ToolCard::new(tool_id, tool_name, tool_desc).with_params(params)
}

// ============================================================
// Host tests — pure logic (controller answer extraction + workflow key)
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_controller_answer_prefers_json_output() {
        // ControllerOutput serde shape: `{"type":"controller_output","data":[...]}`
        // where each chunk is `{"index","type":"controller_output",
        // "controller_payload":{...},"last_chunk"}` and a DataFrame is
        // `{"type":"json","data":{...}}` (tag="type", lowercase) — matches core
        // `controller_output.rs` / `data_frame.rs`.
        let json = serde_json::json!({
            "type": "controller_output",
            "data": [{
                "index": 0,
                "type": "controller_output",
                "controller_payload": {
                    "type": "task_completion",
                    "data": [{ "type": "json", "data": { "output": "final answer", "result_type": "answer" } }]
                },
                "last_chunk": false
            }]
        });
        let ans = extract_controller_answer(&json);
        assert_eq!(ans["output"], "final answer");
        assert_eq!(ans["result_type"], "answer");
    }

    #[test]
    fn extract_controller_answer_skips_non_completion_payloads() {
        // A processing payload must not shadow the real task_completion answer.
        let json = serde_json::json!({
            "type": "controller_output",
            "data": [
                { "index": 0, "type": "controller_output", "controller_payload": { "type": "processing", "data": [] }, "last_chunk": false },
                { "index": 1, "type": "controller_output", "controller_payload": {
                    "type": "task_completion",
                    "data": [{ "type": "text", "text": "the answer here" }]
                }, "last_chunk": true }
            ]
        });
        let ans = extract_controller_answer(&json);
        assert_eq!(ans["output"], "the answer here");
    }

    #[test]
    fn extract_controller_answer_falls_back_to_empty() {
        let ans = extract_controller_answer(&serde_json::json!({}));
        assert_eq!(ans["output"], "");
        assert_eq!(ans["result_type"], "answer");
    }

    #[test]
    fn extract_controller_chunk_answer_null_when_no_answer() {
        let payload = ControllerOutputPayload {
            type_: "processing".to_string(),
            data: vec![],
            metadata: None,
        };
        let chunk = ControllerOutputChunk {
            index: 0,
            type_: ControllerOutputChunk::CONTROLLER_OUTPUT_TYPE.to_string(),
            controller_payload: payload,
            last_chunk: false,
        };
        assert!(extract_controller_chunk_answer(&chunk).is_null());
    }

    #[test]
    fn workflow_key_collapses_empty_version() {
        assert_eq!(generate_workflow_key("wf1", ""), "wf1_");
        assert_eq!(generate_workflow_key("wf1", "v2"), "wf1_v2");
    }
}

// ============================================================
// `register_callback_tool` — factored out of the NAPI entry so the
// key/tag semantics are unit-testable without a NAPI runtime. Mirrors
// `crates/openjiuwen-jni/src/jni_runner.rs:402-421` verbatim (the logic
// is pure async — no FFI).
// ============================================================

// `Tool`/`Arc` are consumed by `register_callback_tool` (host-callable — the
// tokio tests exercise it). `Runner` is consumed unconditionally above.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::tools::Tool;

/// Register a callback tool into `Runner::global()` under both its card id
/// and card name with `tag` (mirrors Java `ResourceMgr.addTool`, which keys
/// the instance by id, by name, and by `tag:id`). The duplex ReactLoop
/// resolves tools by the LLM's tool-call NAME with the agent card id as tag
/// (`get_tool_with_tag(name, [tag], All)`), and `invoke_registered_tool` by
/// the card ID with the same tag — so the bridge must register both keys
/// carrying the tag, while a tool registered under an unrelated tag must NOT
/// match.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) async fn register_callback_tool(
    tool: std::sync::Arc<dyn Tool>,
    tool_id: &str,
    tool_name: &str,
    tag: &str,
) {
    let mgr = Runner::global();
    let mut guard = mgr.write().await;
    guard.add_tool_with_id(tool_id, tool.clone(), tag);
    if tool_name != tool_id {
        guard.add_tool_with_id(tool_name, tool, tag);
    }
    log::info!(
        "register_callback_tool: registered id={} name={} tag={} (total={})",
        tool_id,
        tool_name,
        tag,
        guard.list_tools().len()
    );
}

#[cfg(test)]
mod register_callback_tool_tests {
    use super::*;
    use openjiuwen_core::common::exception::BaseError;
    use openjiuwen_core::tools::ToolCard;
    use openjiuwen_core::common::TagMatchStrategy;

    struct MockTool {
        card: ToolCard,
    }

    #[async_trait::async_trait]
    impl Tool for MockTool {
        fn card(&self) -> &ToolCard {
            &self.card
        }
        async fn invoke(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError> {
            Ok(inputs)
        }
    }

    /// The duplex loop resolves tools by the LLM's tool-call NAME with the
    /// agent card id as tag (`get_tool_with_tag(name, [tag], All)`), and
    /// `invoke_registered_tool` by the card ID with the same tag. The bridge
    /// registration must satisfy both lookups, while an unrelated tag must not
    /// match (Java `tag:id` semantics). Mirrors the jni crate's test verbatim.
    #[tokio::test]
    async fn register_callback_tool_resolves_by_name_and_id_with_tag() {
        let tag = "b6-test-agent-tag";
        let card =
            ToolCard::new("b6-test-tool-id", "b6_test_tool", "mock").with_params(serde_json::json!({}));
        let tool: std::sync::Arc<dyn Tool> = std::sync::Arc::new(MockTool { card });

        register_callback_tool(tool, "b6-test-tool-id", "b6_test_tool", tag).await;

        let mgr = Runner::global();
        let guard = mgr.read().await;
        assert!(guard.get_tool("b6_test_tool").is_some(), "name lookup must hit");
        assert!(guard.get_tool("b6-test-tool-id").is_some(), "id lookup must hit");
        assert!(
            guard
                .get_tool_with_tag("b6_test_tool", &[tag.to_string()], TagMatchStrategy::All)
                .is_some(),
            "name+tag lookup must hit (the duplex dispatch path)"
        );
        assert!(
            guard
                .get_tool_with_tag("b6-test-tool-id", &[tag.to_string()], TagMatchStrategy::All)
                .is_some(),
            "id+tag lookup must hit (the invoke_registered_tool path)"
        );
        assert!(
            guard
                .get_tool_with_tag(
                    "b6_test_tool",
                    &["other-tag".to_string()],
                    TagMatchStrategy::All
                )
                .is_none(),
            "an unrelated tag must not match (mirrors Java tag:id registry)"
        );
    }

    #[tokio::test]
    async fn register_callback_tool_empty_tag_still_resolves_by_name() {
        let card =
            ToolCard::new("b6-test-tool-2", "b6_test_tool_2", "mock").with_params(serde_json::json!({}));
        let tool: std::sync::Arc<dyn Tool> = std::sync::Arc::new(MockTool { card });

        register_callback_tool(tool, "b6-test-tool-2", "b6_test_tool_2", "").await;

        let mgr = Runner::global();
        let guard = mgr.read().await;
        assert!(guard.get_tool("b6_test_tool_2").is_some());
    }
}

// ============================================================
// OHOS-gated NAPI surface
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_runner_surface {
#![allow(dead_code)]

use super::*;
// `create_agent_session`/`InputEvent` are consumed by the runAgent callbacks.
use openjiuwen_core::controller::InputEvent;
use openjiuwen_core::session::create_agent_session;
// B09 resource-registry faces take no tag constraint; the enum is still needed
// to call the `remove_*` family (its `&[]` + `All` combination removes
// unconditionally — see `TaggedRegistry::remove`).
use openjiuwen_core::common::TagMatchStrategy;
// `BaseAgent` is unused here (controller path uses `controller().stream`), but
// kept for parity with jni_runner — conditional allow silences it on host.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::agents::BaseAgent;

// Reuse the M3 callback-tool tsfn builder + Tool impl so `addCallbackTool`
// registers the SAME bridge type the agent-level path does.
use crate::napi_callback_tool::napi_callback_tool_surface::{
    create_tsfn, NapiCallbackTool,
};
use crate::napi_registry::{get_controller_agent, get_react_agent};
use crate::{
    napi_get_cb_info, napi_get_value_bool, napi_status, napi_callback_info, napi_env, napi_value,
};
use crate::napi_helpers::{extract_optional_string, extract_string, napi_error_json, napi_ok_json, napi_result_or_error, new_string};
use crate::TOKIO_RUNTIME;

// B-class boundary code (spec §7): single home is `napi_error_codes`.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use crate::napi_error_codes::{ERR_AGENT_NOT_FOUND, ERR_RUNNER_RESOURCE};

/// Read up to `N` positional args from cb_info (same helper as react_agent).
unsafe fn read_args(env: napi_env, info: napi_callback_info, argv: &mut [napi_value]) -> usize {
    let mut argc: usize = argv.len();
    let st = napi_get_cb_info(
        env,
        info,
        &mut argc,
        argv.as_mut_ptr(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    );
    if st != napi_status::ok {
        return 0;
    }
    argc
}

// ------------------------------------------------------------
// Lifecycle facade — `runnerStart`/`runnerStop`/`runnerIsStarted`/
// `runnerRelease`/`runnerSetConfig`. Mirrors jni `native_start`/`stop`/
// `is_started`/`release`/`set_config` (jni_runner.rs:99-149). These route the
// ArkTS `Runner` facade to the Rust global `Runner` singleton. All
// synchronous (no agent lock held across an `.await`).
// ------------------------------------------------------------

/// `runnerStart() -> void`. Boot the global Runner (idempotent).
pub unsafe extern "C" fn runner_start_cb(_env: napi_env, _info: napi_callback_info) -> napi_value {
    Runner::start();
    let mut undef: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(_env, &mut undef);
    undef
}

/// `runnerStop() -> void`. Shutdown the global Runner (idempotent).
pub unsafe extern "C" fn runner_stop_cb(_env: napi_env, _info: napi_callback_info) -> napi_value {
    Runner::stop();
    let mut undef: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(_env, &mut undef);
    undef
}

/// `runnerIsStarted() -> boolean`.
pub unsafe extern "C" fn runner_is_started_cb(env: napi_env, _info: napi_callback_info) -> napi_value {
    let mut out: napi_value = std::ptr::null_mut();
    // NAPI has no direct "create bool"; represent started as int 1/0 (ArkTS
    // coerces). Matches the qwen-audio reference's int-bool convention.
    let _ = crate::napi_create_int64(env, if Runner::is_started() { 1 } else { 0 }, &mut out);
    out
}

/// `runnerRelease(sessionId) -> void`. Release a runner session (async under
/// the hood, blocked to a sync return). Idempotent on an unknown id.
pub unsafe extern "C" fn runner_release_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let mut undef: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut undef);
    if argc < 1 {
        return undef;
    }
    let sid = extract_string(env, argv[0]);
    if sid.is_empty() {
        return undef;
    }
    // release is async; block on the global tokio runtime. Mirrors jni
    // `native_release` (jni_runner.rs:118-129).
    TOKIO_RUNTIME.block_on(async {
        Runner::release(&sid).await;
    });
    undef
}

/// `runnerSetConfig(configJson) -> void`. Parse a `RunnerConfig` JSON (the
/// ArkTS side serializes with SNAKE_CASE so field names line up with Rust's
/// serde defaults) and install it on the global Runner. Bad JSON → keep
/// defaults (mirrors jni `native_set_config`, jni_runner.rs:136-149).
pub unsafe extern "C" fn runner_set_config_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let mut undef: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut undef);
    if argc < 1 {
        return undef;
    }
    let config_str = extract_string(env, argv[0]);
    if config_str.is_empty() {
        return undef;
    }
    match serde_json::from_str::<RustRunnerConfig>(&config_str) {
        Ok(config) => Runner::set_config(config),
        Err(e) => log::warn!(
            "runnerSetConfig: failed to parse config JSON, Rust side keeps defaults: {}",
            e
        ),
    }
    undef
}

// ------------------------------------------------------------
// Agent execution — `runnerRunAgent` / `runnerRunAgentStreaming`.
// Dual-path resolution: controller-agent registry first, then the react-agent
// registry (mirrors jni `native_run_agent`/`native_run_agent_streaming`,
// jni_runner.rs:213-336). Controller outputs are reduced to
// `{output, result_type}` answer maps via the pure-logic helpers above.
// ------------------------------------------------------------

/// `runnerRunAgent(agentId, inputsJson, sessionId?) -> JSON string`.
///
/// Controller agent → `invoke(inputs, Some(session))` →
/// `extract_controller_answer`. ReAct agent → `react_loop_invoke` (already
/// returns `{output, result_type}`). On agent-not-found: boundary error
/// `{code:120100, message, result_type:"error"}`.
pub unsafe extern "C" fn runner_run_agent_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "runAgent requires (agentId, inputsJson, sessionId?)",
            ERR_AGENT_NOT_FOUND,
        );
    }
    let agent_id = extract_string(env, argv[0]);
    let inputs_str = extract_string(env, argv[1]);
    let session_id = if argc >= 3 { extract_optional_string(env, argv[2]) } else { None };

    let inputs_value: serde_json::Value = serde_json::from_str(&inputs_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

    // Controller-agent registry. The ControllerOutput is reduced to a
    // {output, result_type} answer map.
    if let Some(arc) = get_controller_agent(&agent_id) {
        let result = TOKIO_RUNTIME.block_on(async {
            let mut agent = arc.lock().await;
            let session = create_agent_session(session_id.as_deref(), Some(&agent_id));
            let output_json = agent.invoke(inputs_value, Some(session)).await?;
            Ok(extract_controller_answer(&output_json))
        });
        return napi_result_or_error(env, result);
    }

    // React-agent registry. react_loop_invoke already returns
    // {output, result_type}.
    if let Some(arc) = get_react_agent(&agent_id) {
        let query = inputs_value
            .get("query")
            .and_then(|q| q.as_str())
            .unwrap_or("")
            .to_string();
        let result = TOKIO_RUNTIME.block_on(async {
            let mut agent = arc.lock().await;
            let mut session = create_agent_session(session_id.as_deref(), Some(&agent_id));
            agent.react_loop_invoke(&mut session, &query).await
        });
        return napi_result_or_error(env, result);
    }

    napi_error_json(
        env,
        &format!("Agent {} not found in any registry", agent_id),
        ERR_AGENT_NOT_FOUND,
    )
}

/// `runnerRunAgentStreaming(agentId, inputsJson, sessionId?) -> JSON string`
/// (a JSON *array* of collected chunks — NOT a tsfn live stream. This mirrors
/// the jni `native_run_agent_streaming` shape: collect-then-return. For a
/// live tsfn push, use `stream(agentId, ...)` from M3.)
///
/// Controller agent → `controller().stream(input_event, session)` → collect
/// chunks → `extract_controller_chunk_answer` per chunk, drop nulls. ReAct
/// agent → `react_loop_stream` → collect `{type, payload}` chunk maps.
pub unsafe extern "C" fn runner_run_agent_streaming_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "runAgentStreaming requires (agentId, inputsJson, sessionId?)",
            ERR_AGENT_NOT_FOUND,
        );
    }
    let agent_id = extract_string(env, argv[0]);
    let inputs_str = extract_string(env, argv[1]);
    let session_id = if argc >= 3 { extract_optional_string(env, argv[2]) } else { None };

    let inputs_value: serde_json::Value = serde_json::from_str(&inputs_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

    // Controller-agent registry: collect stream chunks, reduce each to a
    // {output, result_type} answer map, drop empty ones.
    if let Some(arc) = get_controller_agent(&agent_id) {
        let input_event = if let Some(query) = inputs_value.get("query").and_then(|q| q.as_str()) {
            InputEvent::from_text(query)
        } else {
            InputEvent::from_json(inputs_value)
        };
        let result = TOKIO_RUNTIME.block_on(async {
            let agent = arc.lock().await;
            let session = create_agent_session(session_id.as_deref(), Some(&agent_id));
            let (chunks, _session) = agent.controller().stream(input_event, session).await?;
            let arr: Vec<serde_json::Value> = chunks
                .iter()
                .map(extract_controller_chunk_answer)
                .filter(|v| !v.is_null())
                .collect();
            Ok(serde_json::Value::Array(arr))
        });
        return napi_result_or_error(env, result);
    }

    // React-agent registry: collect the OutputSchema stream into {type, payload}
    // chunk maps.
    if let Some(arc) = get_react_agent(&agent_id) {
        let query = inputs_value
            .get("query")
            .and_then(|q| q.as_str())
            .unwrap_or("")
            .to_string();
        let result = TOKIO_RUNTIME.block_on(async {
            let mut session = create_agent_session(session_id.as_deref(), Some(&agent_id));
            let rx = session.take_stream_rx().unwrap_or_else(|| {
                let (_, rx) = tokio::sync::mpsc::channel(1);
                rx
            });
            let q = query.clone();
            let arc_clone = arc.clone();
            let agent_task = tokio::spawn(async move {
                let mut agent = arc_clone.lock().await;
                let _ = agent.react_loop_stream(&mut session, &q).await;
            });
            use futures::StreamExt;
            let chunks: Vec<serde_json::Value> = tokio_stream::wrappers::ReceiverStream::new(rx)
                .map(|schema| serde_json::json!({"type": schema.type_, "payload": schema.payload}))
                .collect()
                .await;
            let _ = agent_task.await;
            Ok(serde_json::Value::Array(chunks))
        });
        return napi_result_or_error(env, result);
    }

    napi_error_json(
        env,
        &format!("Agent {} not found in any registry", agent_id),
        ERR_AGENT_NOT_FOUND,
    )
}

// ------------------------------------------------------------
// Workflow key + tool dispatch.
// ------------------------------------------------------------

/// `runnerGenerateWorkflowKey(workflowId, workflowVersion?) -> string`.
/// A null/empty version collapses to `None`, yielding `"{id}_"`.
pub unsafe extern "C" fn runner_generate_workflow_key_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return new_string(env, "_");
    }
    let id = extract_string(env, argv[0]);
    let version = if argc >= 2 {
        extract_optional_string(env, argv[1]).filter(|v| !v.is_empty())
    } else {
        None
    };
    let key = Runner::generate_workflow_key(&id, version.as_deref());
    new_string(env, &key)
}

/// `runnerAddCallbackTool(arkTsCallback, toolCardJson, tag) -> "added_callback_{name}"`.
///
/// Sinks an ArkTS function as a Rust [`Tool`] (`NapiCallbackTool` — the SAME
/// M3 type `addCallbackTool` installs on an agent's ability manager) and
/// registers it into `Runner::global()` under both card id and card name with
/// `tag`. The duplex ReactLoop resolves tools by NAME+tag and
/// `invoke_registered_tool` by ID+tag, so both keys must carry the tag.
///
/// Uses a long-lived tsfn (created via the M3 `create_tsfn`). Mirrors jni
/// `native_add_callback_tool` (jni_runner.rs:365-396) — the only difference is
/// the tsfn vs GlobalRef bridge.
pub unsafe extern "C" fn runner_add_callback_tool_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return napi_error_json(
            env,
            "addCallbackTool requires (callback, toolCardJson, tag)",
            ERR_AGENT_NOT_FOUND,
        );
    }
    let callback = argv[0];
    let tc_str = extract_string(env, argv[1]);
    let tag_str = extract_string(env, argv[2]);

    let card = parse_runner_tool_card(&tc_str);
    let tool_id = card.id().to_string();
    let tool_name = card.name().to_string();

    let Some(tsfn) = create_tsfn(env, callback) else {
        return napi_error_json(env, "Failed to create thread-safe function", ERR_AGENT_NOT_FOUND);
    };
    let tool: std::sync::Arc<dyn openjiuwen_core::tools::Tool> =
        std::sync::Arc::new(NapiCallbackTool::new(card, tsfn));

    // Register into the global Runner (both keys + tag). Mirrors jni
    // `register_callback_tool` (above) — block_on since the entry is sync.
    TOKIO_RUNTIME.block_on(register_callback_tool(
        tool,
        &tool_id,
        &tool_name,
        &tag_str,
    ));

    new_string(env, &format!("added_callback_{}", tool_name))
}

/// Read a boolean arg (best-effort: default false on parse failure). Kept for
/// parity with the other surfaces if a future config-flag arg is added.
#[allow(dead_code)]
unsafe fn get_bool(env: napi_env, v: napi_value) -> bool {
    let mut b: bool = false;
    if napi_get_value_bool(env, v, &mut b) == napi_status::ok {
        b
    } else {
        false
    }
}

// ------------------------------------------------------------
// B09 — resource-registry introspection (`Runner::global().resource_mgr()`).
//
// `runnerAddCallbackTool` (above) is the write side of the global registry;
// these three are the read/remove side, so an ArkTS host can inventory, inspect
// and retire what it registered. All three read `Runner::global()`'s
// `ResourceMgr` behind its `tokio::sync::RwLock` — a pure storage lock with no
// host callback behind it, so the sync form is deadlock-free (the same criterion
// B06/B08 used; see `napi_controller_agent.rs:39-49` for the rule).
//
// `runnerAddResource` is deliberately **not** ported: adding a model / agent /
// team needs a live Rust object (a `Model`, an `AgentFactory`), which no JSON
// payload can carry, and the two payload-shaped adds already exist as
// `runnerAddCallbackTool` (tool) and the domain create faces. See 规范 §11.
//
// Resource `kind` vocabulary (the same words core's `list_*` use):
// `tool` / `model` / `agent` / `prompt` / `agentGroup` / `sysOperation` are
// get-able and removable; `mcpServer` is list-only (core exposes no
// single-server getter). `workflow` is not a kind at all — core's workflow-card
// registry is a permanent `ConfigError` stub.
// ------------------------------------------------------------

/// Standard payload error (missing / unusable argument).
unsafe fn resource_error(env: napi_env, message: &str) -> napi_value {
    napi_error_json(env, message, ERR_RUNNER_RESOURCE)
}

/// The kinds `runnerGetResource` / `runnerRemoveResource` accept.
fn is_known_resource_kind(kind: &str) -> bool {
    matches!(
        kind,
        "tool" | "model" | "agent" | "prompt" | "agentGroup" | "sysOperation"
    )
}

/// `runnerListResources() -> {tools,models,agents,prompts,agentGroups,mcpServers}`.
///
/// An inventory of the process-wide registry `Runner::global()` installs (the
/// one `agentAddTool` / `runnerAddCallbackTool` / `runnerSetConfig`'s agent set
/// write into). Every field is an array of ids (the names core keys by).
pub unsafe extern "C" fn runner_list_resources_cb(
    env: napi_env,
    _info: napi_callback_info,
) -> napi_value {
    let payload = TOKIO_RUNTIME.block_on(async {
        let runner = Runner::global();
        let guard = runner.read().await;
        serde_json::json!({
            "tools": guard.list_tools(),
            "models": guard.list_models(),
            "agents": guard.list_agents(),
            "prompts": guard.list_prompts(),
            "agentGroups": guard.list_agent_groups(),
            "mcpServers": guard.list_mcp_servers(),
        })
    });
    napi_ok_json(env, &payload)
}

/// `runnerGetResource(kind, id) -> {kind,id,found,detail}`.
///
/// `detail` is the resource's own metadata: a tool's `ToolCard`, an agent's or
/// team's card, a prompt template, a sys-operation card, or `{"name":…}` for a
/// model (core's `Model` is not serde-serializable — its `Arc<dyn …>` client is
/// not a JSON shape — so the model face reports its name only). Unknown `kind`
/// → `ERR_RUNNER_RESOURCE` (`121300`).
pub unsafe extern "C" fn runner_get_resource_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return resource_error(env, "runnerGetResource requires (kind, id)");
    }
    let kind = extract_string(env, argv[0]);
    let id = extract_string(env, argv[1]);
    if !is_known_resource_kind(&kind) {
        return resource_error(
            env,
            &format!("runnerGetResource: unknown kind '{kind}' (tool/model/agent/prompt/agentGroup/sysOperation)"),
        );
    }

    let detail = TOKIO_RUNTIME.block_on(async {
        let runner = Runner::global();
        let guard = runner.read().await;
        match kind.as_str() {
            "tool" => guard
                .get_tool(&id)
                .map(|t| serde_json::to_value(t.card()).unwrap_or(serde_json::Value::Null)),
            "model" => guard
                .get_model(&id)
                .map(|m| serde_json::json!({"name": m.model_name()})),
            "agent" => guard.get_agent_by_id(&id).map(|entry| {
                serde_json::to_value(&entry.card).unwrap_or(serde_json::Value::Null)
            }),
            "prompt" => guard
                .get_prompt(&id)
                .map(|p| serde_json::to_value(&*p).unwrap_or(serde_json::Value::Null)),
            "agentGroup" => guard.get_agent_group_by_id(&id).map(|entry| {
                serde_json::to_value(&entry.card).unwrap_or(serde_json::Value::Null)
            }),
            "sysOperation" => guard
                .get_sys_operation(&id)
                .map(|r| serde_json::to_value(&r.card).unwrap_or(serde_json::Value::Null)),
            _ => None,
        }
    });

    let payload = serde_json::json!({
        "kind": kind,
        "id": id,
        "found": detail.is_some(),
        "detail": detail,
    });
    napi_ok_json(env, &payload)
}

/// `runnerRemoveResource(kind, id) -> {kind,id,removed}`.
///
/// Removes an entry from the process-wide registry with **no tag constraint**
/// (empty query tags remove unconditionally) and `skip_missing_tag = true`, so a
/// missing id reports `removed:false` rather than an error — the same
/// idempotence `controllerDestroy` / `checkpointRelease` have. Unknown `kind` →
/// `ERR_RUNNER_RESOURCE` (`121300`).
pub unsafe extern "C" fn runner_remove_resource_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return resource_error(env, "runnerRemoveResource requires (kind, id)");
    }
    let kind = extract_string(env, argv[0]);
    let id = extract_string(env, argv[1]);
    if !is_known_resource_kind(&kind) {
        return resource_error(
            env,
            &format!("runnerRemoveResource: unknown kind '{kind}' (tool/model/agent/prompt/agentGroup/sysOperation)"),
        );
    }

    let removed = TOKIO_RUNTIME.block_on(async {
        let runner = Runner::global();
        let mut guard = runner.write().await;
        let no_tags: [String; 0] = [];
        let strategy = TagMatchStrategy::All;
        match kind.as_str() {
            "tool" => guard
                .remove_tool(&id, &no_tags, strategy, true)
                .map(|o| o.is_some())
                .unwrap_or(false),
            "model" => guard
                .remove_model(&id, &no_tags, strategy, true)
                .map(|o| o.is_some())
                .unwrap_or(false),
            "agent" => guard
                .remove_agent(&id, &no_tags, strategy, true)
                .map(|o| o.is_some())
                .unwrap_or(false),
            "prompt" => guard
                .remove_prompt(&id, &no_tags, strategy, true)
                .map(|o| o.is_some())
                .unwrap_or(false),
            "agentGroup" => guard
                .remove_agent_group(&id, &no_tags, strategy, true)
                .map(|o| o.is_some())
                .unwrap_or(false),
            "sysOperation" => guard
                .remove_sys_operation(&id, &no_tags, strategy, true)
                .map(|o| o.is_some())
                .unwrap_or(false),
            _ => false,
        }
    });

    let payload = serde_json::json!({"kind": kind, "id": id, "removed": removed});
    napi_ok_json(env, &payload)
}

/// `runnerGetConfig() -> JSON`.
///
/// The effective global `RunnerConfig` document (`Runner::get_config`),
/// serialized as-is. The read-back companion to `runnerSetConfig`; before any
/// `runnerSetConfig` it returns the process defaults, so a host can diff what
/// it set against what is live.
pub unsafe extern "C" fn runner_get_config_cb(env: napi_env, _info: napi_callback_info) -> napi_value {
    let config = Runner::get_config();
    let v = serde_json::to_value(&config).unwrap_or(serde_json::Value::Null);
    napi_ok_json(env, &v)
}
} // end mod napi_runner_surface (ohos-gated)

/// Build the runner property descriptors so `module_init` can register them.
/// Only meaningful under OHOS (the callbacks reference NAPI symbols).
#[cfg(target_env = "ohos")]
pub fn runner_property_descriptors() -> Vec<crate::napi_property_descriptor> {
    use std::os::raw::c_char;
    macro_rules! method {
        ($name_lit:literal, $cb:expr) => {
            crate::napi_property_descriptor {
                utf8name: concat!($name_lit, "\0").as_ptr() as *const c_char,
                name: std::ptr::null_mut(),
                method: Some($cb),
                getter: None,
                setter: None,
                value: std::ptr::null_mut(),
                attributes: 0,
                data: std::ptr::null_mut(),
            }
        };
    }
    vec![
        method!("runnerStart", napi_runner_surface::runner_start_cb),
        method!("runnerStop", napi_runner_surface::runner_stop_cb),
        method!(
            "runnerIsStarted",
            napi_runner_surface::runner_is_started_cb
        ),
        method!("runnerRelease", napi_runner_surface::runner_release_cb),
        method!("runnerSetConfig", napi_runner_surface::runner_set_config_cb),
        // B10 补面: `runnerSetConfig` 的对称读回（core `Runner::get_config`）。
        method!("runnerGetConfig", napi_runner_surface::runner_get_config_cb),
        method!("runnerRunAgent", napi_runner_surface::runner_run_agent_cb),
        method!(
            "runnerRunAgentStreaming",
            napi_runner_surface::runner_run_agent_streaming_cb
        ),
        method!(
            "runnerGenerateWorkflowKey",
            napi_runner_surface::runner_generate_workflow_key_cb
        ),
        method!(
            "runnerAddCallbackTool",
            napi_runner_surface::runner_add_callback_tool_cb
        ),
        // B09 — resource-registry introspection (read + remove).
        method!(
            "runnerListResources",
            napi_runner_surface::runner_list_resources_cb
        ),
        method!(
            "runnerGetResource",
            napi_runner_surface::runner_get_resource_cb
        ),
        method!(
            "runnerRemoveResource",
            napi_runner_surface::runner_remove_resource_cb
        ),
    ]
}
