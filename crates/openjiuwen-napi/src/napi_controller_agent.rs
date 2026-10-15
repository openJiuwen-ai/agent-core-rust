//! ControllerAgent NAPI surface (M4): create a controller agent + drive its
//! invoke/stream lifecycle, mirroring `crates/openjiuwen-jni/src/controller_agent.rs`.
//!
//! ArkTS calls `createControllerAgent(id, name, description, configJson)` →
//! agent-id string, then `controllerInvoke`/`controllerStream`/
//! `controllerGetCard`/`controllerDestroy` against the id. The controller
//! agent is the multi-task, event-driven variant of a single agent — it
//! routes inputs through a `Controller` (event queue + task scheduler + task
//! executors) rather than a single ReAct loop.
//!
//! `createControllerAgent` parses a `ControllerConfig` plus an optional
//! `react_config` sub-object (`ReActAgentConfig`) and wires the built-in
//! `ReactTaskExecutor` for the default `"react"` task type — so `invoke`
//! runs a real ReAct loop on the no-matcher default path (mirrors jni
//! `ctrl_native_create`, `controller_agent.rs:84-127`). Without this, invoke
//! finds no executor and returns empty.
//!
//! # Relationship to `napi_runner`
//!
//! `napi_runner::runnerRunAgent`/`runnerRunAgentStreaming` ALREADY resolve
//! controller agents via `get_controller_agent` and reduce their
//! `ControllerOutput` to a `{output, result_type}` answer map. So the
//! controller-level `invoke`/`stream` here are a dedicated, named alias for
//! the same path — ArkTS callers can use either. The essential, MISSING
//! piece is `createControllerAgent`: without it `get_controller_agent` is
//! always `None`, so `runnerRunAgent` against a controller id returns
//! "Agent not found". `controllerStream` returns the raw chunk array (NOT
//! reduced) — the runner streaming path is the reduced variant.
//!
//! # Deferred: `setEventHandler` / `addTaskExecutor` (custom ArkTS callback)
//!
//! The jni crate exposes `setEventHandler(JniEventHandler)` and
//! `addTaskExecutor(JniTaskExecutor)` — Java interfaces wrapped as Rust
//! `EventHandler`/`TaskExecutor` trait impls whose methods call BACK into
//! Java. NAPI has no per-thread `attach` (cf. [[ohos-napi-tsfn-stream-callback]]),
//! so a callback into ArkTS must go through a `napi_threadsafe_function`,
//! whose `call_js_cb` runs ONLY on the ArkTS main thread when idle.
//!
//! The controller's `invoke`/`stream` run on the main thread via
//! `TOKIO_RUNTIME.block_on`; the task scheduler then drives executors on
//! tokio worker threads, and an executor that needs to call ArkTS would
//! enqueue a tsfn call and `await` its oneshot — but the main thread is
//! blocked in `block_on`, so `call_js_cb` never fires. **Deadlock** (same
//! constraint as M3's callback-tool-under-sync-invoke). These custom-callback
//! methods are therefore DEFERRED until the controller gains an async
//! (tsfn-push) execution path, mirroring the M3 stream path. ArkTS callers
//! should use the built-in `ReactTaskExecutor` (wired at create) and the
//! `addCallbackTool` bridge for tool logic; custom event-handler/task-
//! executor routing is out of scope for this milestone.

// `Arc` was consumed by an earlier draft of controller_agent_surface; the
// final surface owns the agent by value (`ControllerAgent::new` → register by
// value), so the import is gone.

use openjiuwen_core::controller::ControllerConfig;
use openjiuwen_core::controller::{ControllerOutput, ControllerOutputChunk, ControllerOutputPayload};
use openjiuwen_core::controller::DataFrame;
// `ControllerAgent`/`AgentCard`/`InputEvent`/`create_agent_session`/`ReactTaskExecutor`/
// `TaskExecutor` deps are consumed only by the ohos-gated surface.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::controller::{TaskExecutor, TaskExecutorDependencies};
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::controller::ReactTaskExecutor;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::controller::InputEvent;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::session::create_agent_session;
use openjiuwen_core::agents::AgentCard;
// `ControllerAgent` is consumed only by the ohos-gated `controller_create_cb`.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::agents::ControllerAgent;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::agents::ReActAgentConfig;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::agents::BaseAgent;

// ============================================================
// Pure-logic helpers (host-testable — no NAPI FFI)
// ============================================================

/// Parse a config JSON into `(ControllerConfig, Option<ReActAgentConfig>)`.
///
/// The config JSON carries both `ControllerConfig` fields (flattened) and an
/// optional `react_config` sub-object (a `ReActAgentConfig`). Parse the value
/// once and derive both: `ControllerConfig` keeps its `PartialEq` derive
/// (ReActAgentConfig doesn't implement it), so `react_config` lives outside
/// it. Mirrors jni `ctrl_native_create` (`controller_agent.rs:84-100`).
/// Lenient — bad JSON → `(ControllerConfig::default(), None)`.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn parse_controller_config(
    config_str: &str,
) -> (ControllerConfig, Option<ReActAgentConfig>) {
    let config_value: serde_json::Value = if config_str.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_str(config_str).unwrap_or(serde_json::Value::Null)
    };
    let config: ControllerConfig =
        serde_json::from_value(config_value.clone()).unwrap_or_default();
    let react_config: Option<ReActAgentConfig> = config_value
        .get("react_config")
        .and_then(|v| serde_json::from_value(v.clone()).ok());
    (config, react_config)
}

/// The default task type the single-agent controller hard-codes for the
/// built-in ReAct executor (mirrors jni `controller_agent.rs:104`). Gold
/// `ControllerConfig` has no `default_task_type` (duplex owns it); the
/// single-agent controller hard-codes `"react"`.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) const DEFAULT_TASK_TYPE: &str = "react";

/// Build the task-executor builder closure that wires a `ReactTaskExecutor`
/// for the default task type. The builder clones the card + react config per
/// invocation (mirrors jni `ctrl_native_create:108-121`).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn react_executor_builder(
    card: AgentCard,
    react_config: ReActAgentConfig,
) -> Box<dyn Fn(TaskExecutorDependencies) -> Box<dyn TaskExecutor> + Send + Sync> {
    Box::new(move |deps| {
        Box::new(ReactTaskExecutor::new(
            card.clone(),
            react_config.clone(),
            deps.task_manager.clone(),
        )) as Box<dyn TaskExecutor>
    })
}

// ============================================================
// Controller answer extraction
//
// **NB5 从 `napi_runner` 搬来**：这三支原住在 runner 文件里，被 runner 的
// `runnerRunAgent`/`runnerRunAgentStreaming` 与**本文件的 `controllerExtractAnswer`/
// `controllerExtractChunkAnswer` 两个对外面**共同消费。放在 runner 里会造出一条
// `controller_agent → runner` 的刀间引用，而反向的 `runner → controller_agent` 同时
// 存在（runner 用 controller 注册表）——两条一起就得让两把刀的 feature 互相依赖，
// 把刀界拉平。搬进本文件后：机制跟着接口走（§7.2，两个对外面本就登记在
// controller_agent 刀下），且引用方向统一成 runner → controller_agent 单向。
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

// ============================================================
// Host tests — pure logic (config parsing + executor builder wiring
// + controller answer extraction)
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_controller_config_empty_is_default() {
        let (cfg, rc) = parse_controller_config("");
        assert_eq!(cfg, ControllerConfig::default());
        assert!(rc.is_none());
    }

    #[test]
    fn parse_controller_config_bad_json_is_default() {
        let (cfg, rc) = parse_controller_config("not json");
        assert_eq!(cfg, ControllerConfig::default());
        assert!(rc.is_none());
    }

    #[test]
    fn parse_controller_config_extracts_react_config() {
        // A ControllerConfig with a nested react_config sub-object: the
        // flattened fields populate ControllerConfig, and react_config is
        // pulled out separately (it isn't a field of ControllerConfig).
        let json = serde_json::json!({
            "max_concurrent_tasks": 5,
            "react_config": { "max_iterations": 3 }
        })
        .to_string();
        let (cfg, rc) = parse_controller_config(&json);
        assert_eq!(cfg.max_concurrent_tasks, 5);
        assert!(rc.is_some(), "react_config must be extracted");
        assert_eq!(rc.unwrap().max_iterations, 3);
    }

    #[test]
    fn default_task_type_is_react() {
        // The single-agent controller hard-codes "react" for the built-in
        // ReAct executor. Gold ControllerConfig has no default_task_type.
        assert_eq!(DEFAULT_TASK_TYPE, "react");
    }

    // ---- controller answer extraction (moved from `napi_runner` at NB5) ----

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
}

// ============================================================
// OHOS-gated NAPI surface
// ============================================================

#[cfg(target_env = "ohos")]
mod controller_agent_surface {
#![allow(dead_code)]

use super::*;
use crate::napi_registry_controller::{get_controller_agent, register_controller_agent, remove_controller_agent};
use crate::{
    napi_get_cb_info, napi_status, napi_callback_info, napi_env, napi_value,
};
use crate::napi_helpers::{extract_optional_string, extract_string, napi_error_json, napi_ok_json, napi_result_or_error, new_string};
use crate::TOKIO_RUNTIME;

// B-class boundary code (spec §7): single home is `napi_error_codes`.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use crate::napi_error_codes::ERR_AGENT_NOT_FOUND;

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

/// `createControllerAgent(id, name, description, configJson) -> agentId`.
///
/// Builds a `ControllerAgent`, wires the built-in `ReactTaskExecutor` for the
/// default `"react"` task type (so `invoke` runs a real ReAct loop on the
/// no-matcher default path), and registers it under its card id. Returns the
/// agent id (the same id ArkTS passed in — core's `AgentCard::new` takes it
/// verbatim). Mirrors jni `ctrl_native_create` (`controller_agent.rs:84-131`).
pub unsafe extern "C" fn controller_create_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return napi_error_json(
            env,
            "createControllerAgent requires (id, name, description, configJson?)",
            ERR_AGENT_NOT_FOUND,
        );
    }
    let id = extract_string(env, argv[0]);
    let name = extract_string(env, argv[1]);
    let desc = extract_string(env, argv[2]);
    let config_str = if argc >= 4 { extract_string(env, argv[3]) } else { String::new() };

    let card = AgentCard::new(&id, &name, &desc);
    let (config, react_config) = parse_controller_config(&config_str);
    let agent = ControllerAgent::new(card.clone(), config);

    // Wire the built-in ReAct task executor for the default task type so
    // invoke runs a real ReAct loop. Without this, invoke finds no executor
    // and returns empty.
    if let Some(rc) = react_config {
        let builder = react_executor_builder(card.clone(), rc);
        let default_task_type = DEFAULT_TASK_TYPE.to_string();
        TOKIO_RUNTIME.block_on(async {
            agent.add_task_executor(&default_task_type, builder).await;
        });
    }

    let agent_id = agent.card().id().to_string();
    register_controller_agent(&agent_id, agent);
    new_string(env, &agent_id)
}

/// `controllerInvoke(agentId, inputsJson, conversationId?) -> JSON string`.
///
/// Drives `agent.invoke(inputs, Some(session))` → the raw `ControllerOutput`
/// JSON (NOT reduced to `{output, result_type}`). ArkTS callers wanting the
/// reduced answer map should use `runnerRunAgent` instead (which resolves
/// controller agents first and applies `extract_controller_answer`). This
/// method is the raw passthrough, mirroring jni `ctrl_native_invoke`
/// (`controller_agent.rs:135-157`) — but returning the unreduced output so
/// ArkTS can inspect the full chunk structure.
pub unsafe extern "C" fn controller_invoke_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "controllerInvoke requires (agentId, inputsJson, conversationId?)",
            ERR_AGENT_NOT_FOUND,
        );
    }
    let agent_id = extract_string(env, argv[0]);
    let inputs_str = extract_string(env, argv[1]);
    let conv_id = if argc >= 3 { extract_optional_string(env, argv[2]) } else { None };

    let inputs_value: serde_json::Value = serde_json::from_str(&inputs_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

    let Some(arc) = get_controller_agent(&agent_id) else {
        return napi_error_json(
            env,
            &format!("Agent {} not found", agent_id),
            ERR_AGENT_NOT_FOUND,
        );
    };

    let result = TOKIO_RUNTIME.block_on(async {
        let mut agent = arc.lock().await;
        let session = create_agent_session(conv_id.as_deref(), Some(&agent_id));
        agent.invoke(inputs_value, Some(session)).await
    });
    napi_result_or_error(env, result)
}

/// `controllerStream(agentId, inputsJson, conversationId?) -> JSON string`
/// (a JSON ARRAY of raw `ControllerOutputChunk` — NOT reduced, NOT a tsfn
/// live push). Mirrors jni `ctrl_native_stream` (`controller_agent.rs:159-191`).
/// For a reduced array use `runnerRunAgentStreaming`; for a live tsfn push
/// use `stream` (M3, react agents only).
pub unsafe extern "C" fn controller_stream_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "controllerStream requires (agentId, inputsJson, conversationId?)",
            ERR_AGENT_NOT_FOUND,
        );
    }
    let agent_id = extract_string(env, argv[0]);
    let inputs_str = extract_string(env, argv[1]);
    let conv_id = if argc >= 3 { extract_optional_string(env, argv[2]) } else { None };

    let inputs_value: serde_json::Value = serde_json::from_str(&inputs_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

    let input_event = if let Some(query) = inputs_value.get("query").and_then(|q| q.as_str()) {
        InputEvent::from_text(query)
    } else {
        InputEvent::from_json(inputs_value)
    };

    let Some(arc) = get_controller_agent(&agent_id) else {
        return napi_error_json(
            env,
            &format!("Agent {} not found", agent_id),
            ERR_AGENT_NOT_FOUND,
        );
    };

    let result = TOKIO_RUNTIME.block_on(async {
        let agent = arc.lock().await;
        let session = create_agent_session(conv_id.as_deref(), Some(&agent_id));
        let (chunks, _session) = agent.controller().stream(input_event, session).await?;
        let chunks_json: Vec<serde_json::Value> = chunks
            .iter()
            .map(|chunk| serde_json::to_value(chunk).unwrap_or(serde_json::Value::Null))
            .collect();
        Ok(serde_json::Value::Array(chunks_json))
    });
    napi_result_or_error(env, result)
}

/// `controllerGetCard(agentId) -> JSON string`.
///
/// Returns `{"id","name","description"}`; on agent-not-found returns `{}`
/// (empty object — NOT an error; getCard is non-fatal). Mirrors jni
/// `ctrl_native_get_card` (`controller_agent.rs:193-211`). Uses
/// `blocking_lock` (sync — no runtime needed).
pub unsafe extern "C" fn controller_get_card_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return new_string(env, "{}");
    }
    let agent_id = extract_string(env, argv[0]);
    let Some(arc) = get_controller_agent(&agent_id) else {
        return new_string(env, "{}");
    };
    let agent = arc.blocking_lock();
    let card = agent.card();
    let card_json = serde_json::json!({
        "id": card.id(),
        "name": card.name(),
        "description": card.description(),
    });
    crate::napi_helpers::napi_ok_json(env, &card_json)
}

/// `controllerDestroy(agentId) -> void`. Idempotent (remove is idempotent).
/// Mirrors jni `ctrl_native_destroy` (`controller_agent.rs:213-217`).
pub unsafe extern "C" fn controller_destroy_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        let agent_id = extract_string(env, argv[0]);
        let _ = remove_controller_agent(&agent_id);
    }
    let mut undef: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut undef);
    undef
}

// ------------------------------------------------------------
// B09 — the answer reducer.
//
// `controllerInvoke` hands back the RAW `ControllerOutput` JSON and
// `controllerStream` a raw chunk array; `runnerRunAgent` /
// `runnerRunAgentStreaming` reduce those to `{output, result_type}` internally.
// These two faces expose that same reducer — core's chunk-walking logic
// (`task_completion` payloads, prefer a Json DataFrame carrying `output`, else
// the first non-blank Text DataFrame) is not something a host can faithfully
// reimplement, so it crosses the boundary instead of being re-derived per host.
//
// Both are **total functions**: unparsable / answer-less input degrades to the
// same terminal value the internal reducer returns (`{output:"", result_type:
// "answer"}` for a whole output, `null` for one chunk that carries no answer) —
// there is no failure mode left to mint a B-class code for.
// ------------------------------------------------------------

/// `controllerExtractAnswer(outputJson) -> {output,result_type}`.
///
/// Reduces a raw `ControllerOutput` JSON (as returned by `controllerInvoke`) to
/// the answer map, using the identical logic `runnerRunAgent` applies.
pub unsafe extern "C" fn controller_extract_answer_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return new_string(env, r#"{"output":"","result_type":"answer"}"#);
    }
    let raw = extract_string(env, argv[0]);
    // Unparsable input becomes `Value::Null`, which the reducer already treats
    // as "no answer" — no separate error path needed.
    let value: serde_json::Value = serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null);
    napi_ok_json(env, &extract_controller_answer(&value))
}

/// `controllerExtractChunkAnswer(chunkJson) -> answerJson | null`.
///
/// Per-chunk sibling of [`controller_extract_answer_cb`]: reduces ONE raw
/// `ControllerOutputChunk` JSON (an element of `controllerStream`'s array) and
/// returns `null` when that chunk carries no answer (so a host can filter the
/// stream the way the internal reducer does).
pub unsafe extern "C" fn controller_extract_chunk_answer_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return new_string(env, "null");
    }
    let raw = extract_string(env, argv[0]);
    let Ok(chunk) = serde_json::from_str::<openjiuwen_core::controller::ControllerOutputChunk>(&raw)
    else {
        return new_string(env, "null");
    };
    napi_ok_json(
        env,
        &extract_controller_chunk_answer(&chunk),
    )
}
} // end mod controller_agent_surface (ohos-gated)

/// Build the controller-agent property descriptors so `module_init` can
/// register them. Only meaningful under OHOS.
#[cfg(target_env = "ohos")]
pub fn controller_agent_property_descriptors() -> Vec<crate::napi_property_descriptor> {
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
        // B01: `createControllerAgent` → `controllerCreate` (spec §3, `controller` 域 —
        // 与既有 controllerInvoke/Stream/GetCard/Destroy 并齐).
        method!(
            "controllerCreate",
            controller_agent_surface::controller_create_cb
        ),
        method!(
            "controllerInvoke",
            controller_agent_surface::controller_invoke_cb
        ),
        method!(
            "controllerStream",
            controller_agent_surface::controller_stream_cb
        ),
        method!(
            "controllerGetCard",
            controller_agent_surface::controller_get_card_cb
        ),
        method!(
            "controllerDestroy",
            controller_agent_surface::controller_destroy_cb
        ),
        // B09 — the answer reducer (whole output / single chunk).
        method!(
            "controllerExtractAnswer",
            controller_agent_surface::controller_extract_answer_cb
        ),
        method!(
            "controllerExtractChunkAnswer",
            controller_agent_surface::controller_extract_chunk_answer_cb
        ),
    ]
}
