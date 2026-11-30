//! JNI bridge for the duplex turn runtime (`JniDuplexTurnRuntime`, P5).
//!
//! All turn lifecycle/state lives in
//! `openjiuwen_core::runner::duplex_turns::DuplexTurnRegistry`. This module
//! supplies the executor that runs a turn through the live team handle and
//! marshals `TURN_*` events to Java.
//!
//! Unlike the react async runtime (`JniAgentTeamRuntime`), duplex turns share
//! the live team through a read lock (`HierarchicalTeam::invoke_shared`), so
//! several turns may be in flight for one session. Each turn gets its own
//! `session#turnId` team session, stamped into `message.conversation_id`; the
//! turn id is also stamped as `team.turnId` so P2P worker metadata can carry
//! it (P3/P4).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use async_trait::async_trait;
use jni::objects::{JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use serde_json::{json, Value};

use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::duplexagent::agent_registry::get_duplex_react_agent;
use openjiuwen_core::multi_agent::teams::AgentRuntime;
use openjiuwen_core::runner::duplex_agent_turns::{
    prepare_single_agent_turn, SingleAgentTurnExecutor,
};
use openjiuwen_core::runner::duplex_team::{
    cancel_duplex_workers_for_turn, forward_progress_event_to_team_events,
    set_global_progress_sink, supersede_duplex_turn, DuplexProgressSink,
};
use openjiuwen_core::runner::duplex_turns::{
    forward_turn_event_to_team_events, DuplexTurnConfig, DuplexTurnContext, DuplexTurnEventSink,
    DuplexTurnExecutor, DuplexTurnRegistry, DuplexTurnSnapshot, DuplexTurnStartRequest,
    SupersedeAck, SupersedeRequest, TurnCancelReason, TurnKind, TEAM_AGENT_SESSION_ID_KEY,
    TEAM_TURN_ID_KEY,
};

use crate::helpers::{extract_jstring, find_class, new_jstring};
use crate::jni_multi_agent::{get_entry, DuplexSupervisorHandle, TeamEntry};
use crate::TOKIO_RUNTIME;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniDuplexTurnRuntime";

// ---------------------------------------------------------------------------
// JSON helpers
// ---------------------------------------------------------------------------

fn respond(env: &mut JNIEnv, value: Value) -> jstring {
    let text = serde_json::to_string(&value).unwrap_or_else(|_| "{\"ok\":false}".to_string());
    new_jstring(env, &text)
}

fn ok_response(fields: Value) -> Value {
    let mut map = match fields {
        Value::Object(map) => map,
        other => {
            let mut map = serde_json::Map::new();
            map.insert("value".to_string(), other);
            map
        }
    };
    map.insert("ok".to_string(), json!(true));
    Value::Object(map)
}

fn error_response(code: &str, message: impl Into<String>) -> Value {
    json!({
        "ok": false,
        "error": {
            "code": code,
            "message": message.into(),
        },
    })
}

fn error_from_core(error: &BaseError) -> Value {
    let message = error.message();
    let code = message
        .split_once(':')
        .map(|(code, _)| code.trim())
        .unwrap_or(message);
    error_response(code, message)
}

fn snapshot_json(snapshot: &DuplexTurnSnapshot) -> Value {
    serde_json::to_value(snapshot).unwrap_or(Value::Null)
}

fn handle_from(raw: jlong) -> Option<u64> {
    if raw <= 0 {
        None
    } else {
        Some(raw as u64)
    }
}

// ---------------------------------------------------------------------------
// Turn executor
// ---------------------------------------------------------------------------

/// Steer inputs queued on this turn.
///
/// `send_input` only enqueues the text; `run_turn` drains the queue after its
/// current round and runs one merged follow-up round. The follow-up is a
/// normal supervisor invocation on the same turn/context, so it never races
/// the running round's controller stream or UA gate.
#[derive(Default)]
struct SteerCapture {
    pending: tokio::sync::Mutex<Vec<String>>,
}

impl SteerCapture {
    async fn push(&self, query: String) {
        self.pending.lock().await.push(query);
    }

    async fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.pending.lock().await)
    }
}

/// Runs one duplex turn through the live team handle. Read-locks the team so
/// concurrent turns share it; react teams are rejected before this point.
struct JniDuplexTurnExecutor {
    entry: Arc<TeamEntry>,
    supervisor: DuplexSupervisorHandle,
    timeout: Option<f64>,
    steer: Arc<SteerCapture>,
}

#[async_trait]
impl DuplexTurnExecutor for JniDuplexTurnExecutor {
    async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError> {
        let original_query = context
            .message
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let mut round = 0u32;
        let mut last_answer = self
            .entry
            .invoke_shared(turn_message(&context, None, round), self.timeout)
            .await;
        // Same-turn steer: run one merged follow-up round per batch of steer
        // texts. The follow-up is a normal supervisor invocation on the same
        // turn/context (the first round has returned), so it cannot race the
        // running round's controller stream or UA gate.
        loop {
            let steers = self.steer.take().await;
            if steers.is_empty() {
                break;
            }
            let steer_text = steers.join("；");
            let merged_query = if original_query.is_empty() {
                format!("（插话）{steer_text}。请在最终回答中涵盖插话内容，用一句简洁的中文回答。")
            } else {
                format!(
                    "（插话）{steer_text}。请在最终回答中同时涵盖原始请求“{original_query}”和插话内容，用一句简洁的中文回答。"
                )
            };
            round += 1;
            log::info!(
                "[duplex-turn] steer follow-up turn={} round={} steers={:?}",
                context.turn_id,
                round,
                steers
            );
            match self
                .entry
                .invoke_shared(
                    turn_message(&context, Some(merged_query), round),
                    self.timeout,
                )
                .await
            {
                Ok(answer) if has_visible_answer(&answer) && !is_handoff_result(&answer) => {
                    last_answer = Ok(answer);
                }
                Ok(answer) => {
                    // Handoff/blank follow-up: keep an earlier real answer.
                    if last_answer
                        .as_ref()
                        .map(|value| !has_visible_answer(value))
                        .unwrap_or(true)
                    {
                        last_answer = Ok(answer);
                    }
                }
                Err(error) => {
                    log::warn!(
                        "[duplex-turn] steer follow-up failed turn={}: {}",
                        context.turn_id,
                        error.message()
                    );
                    if last_answer.is_err() {
                        return Err(error);
                    }
                }
            }
        }
        match last_answer {
            // Never expose the internal sentinel to the host.
            Ok(value) if is_handoff_result(&value) => Ok(json!({
                "result_type": "answer",
                "output": "本轮未生成可播报的回答，请重试。",
            })),
            other => other,
        }
    }

    async fn send_input(
        &self,
        context: &DuplexTurnContext,
        message: Value,
    ) -> Result<(), BaseError> {
        let query = message
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if query.is_empty() {
            return Err(openjiuwen_core::common::exception::build_error(
                openjiuwen_core::common::exception::StatusCode::Error,
                "steer query is required",
            ));
        }
        self.steer.push(query.clone()).await;
        log::info!(
            "[duplex-turn] steer queued turn={} text={}",
            context.turn_id,
            query
        );
        Ok(())
    }

    async fn supersede_turn(
        &self,
        context: &DuplexTurnContext,
        request: SupersedeRequest,
    ) -> Result<SupersedeAck, BaseError> {
        Ok(supersede_duplex_turn(&self.supervisor.agent, &context.session_id, &request).await)
    }

    async fn cancel_turn(&self, context: &DuplexTurnContext, reason: TurnCancelReason) {
        match reason {
            TurnCancelReason::Explicit => {
                let cancelled = cancel_duplex_workers_for_turn(&context.turn_id).await;
                log::info!(
                    "[duplex-turn] cancelled {} worker(s) for turn {}",
                    cancelled,
                    context.turn_id
                );
            }
            TurnCancelReason::Superseded => {
                // M1: leave the workers running; M2 routes their results as
                // merge/U* instead of dropping them.
                log::info!(
                    "[duplex-turn] superseded turn {}; workers detached",
                    context.turn_id
                );
            }
        }
    }
}

/// Build a team message for this turn, optionally replacing the query (the
/// steer follow-up round keeps the same turn session / agent session / turn
/// id so worker results and context stay scoped to the same turn).
fn turn_message(context: &DuplexTurnContext, query: Option<String>, round: u32) -> Value {
    let mut message = context.message.clone();
    if let Some(query) = query {
        match message.as_object_mut() {
            Some(object) => {
                object.insert("query".to_string(), Value::String(query));
            }
            None => message = json!({"query": query}),
        }
    }
    if let Some(object) = message.as_object_mut() {
        // Each round needs a fresh team session: the team runtime cleans up
        // the previous round's session on invoke end. The supervisor's agent
        // session (below) stays the base session, so history is shared.
        let conversation_id = if round == 0 {
            context.turn_session_id.clone()
        } else {
            format!("{}-r{round}", context.turn_session_id)
        };
        object.insert(
            "conversation_id".to_string(),
            Value::String(conversation_id),
        );
        object.insert(
            TEAM_AGENT_SESSION_ID_KEY.to_string(),
            Value::String(context.session_id.clone()),
        );
        object.insert(
            TEAM_TURN_ID_KEY.to_string(),
            Value::String(context.turn_id.clone()),
        );
    }
    message
}

/// Whether an invoke result carries user-visible answer text.
fn has_visible_answer(value: &Value) -> bool {
    match value {
        Value::String(text) => !text.trim().is_empty(),
        Value::Array(items) => items.iter().any(has_visible_answer),
        Value::Object(map) => {
            for key in ["output", "response", "answer", "text", "content"] {
                if let Some(found) = map.get(key) {
                    if has_visible_answer(found) {
                        return true;
                    }
                }
            }
            false
        }
        _ => false,
    }
}

/// Whether an invoke result is the internal non-settling handoff sentinel.
fn is_handoff_result(value: &Value) -> bool {
    fn walk(value: &Value, depth: u8) -> bool {
        if depth > 8 {
            return false;
        }
        match value {
            Value::String(text) => text.eq_ignore_ascii_case("background_delegation_handoff"),
            Value::Array(items) => items.iter().any(|item| walk(item, depth + 1)),
            Value::Object(map) => {
                if map
                    .get("result_type")
                    .and_then(Value::as_str)
                    .map(|text| text.eq_ignore_ascii_case("background_delegation_handoff"))
                    .unwrap_or(false)
                {
                    return true;
                }
                map.values().any(|item| walk(item, depth + 1))
            }
            _ => false,
        }
    }
    walk(value, 0)
}

// ---------------------------------------------------------------------------
// Native methods
// ---------------------------------------------------------------------------

/// `nativeStartTurn(long teamHandle, String sessionId, String messageJson)`.
#[no_mangle]
pub extern "system" fn duplex_turn_native_start(
    mut env: JNIEnv,
    _class: JClass,
    team_handle: jlong,
    session_id: JString,
    message_json: JString,
) -> jstring {
    let session_id = extract_jstring(&mut env, session_id);
    if session_id.trim().is_empty() {
        return respond(
            &mut env,
            error_response("TURN_INVALID_REQUEST", "sessionId is required"),
        );
    }
    let raw = extract_jstring(&mut env, message_json);
    let message: Value = match serde_json::from_str(&raw) {
        Ok(message) => message,
        Err(error) => {
            return respond(
                &mut env,
                error_response(
                    "TURN_INVALID_REQUEST",
                    format!("messageJson is invalid: {error}"),
                ),
            )
        }
    };
    if !message.is_object() {
        return respond(
            &mut env,
            error_response("TURN_INVALID_REQUEST", "messageJson must be a JSON object"),
        );
    }
    let Some(handle) = handle_from(team_handle) else {
        return respond(
            &mut env,
            error_response("TURN_INVALID_REQUEST", "unknown team handle"),
        );
    };
    let Some(entry) = get_entry(handle) else {
        return respond(
            &mut env,
            error_response("TURN_INVALID_REQUEST", "unknown team handle"),
        );
    };
    if entry.agent_runtime() != AgentRuntime::Duplex {
        return respond(
            &mut env,
            error_response(
                "TEAM_DUPLEX_DISABLED",
                "team was not created with agentRuntime=duplex",
            ),
        );
    }
    let Some(supervisor) = entry.duplex_supervisor() else {
        return respond(
            &mut env,
            error_response(
                "TEAM_DUPLEX_DISABLED",
                "team has no duplex_supervisor member",
            ),
        );
    };

    let executor = Arc::new(JniDuplexTurnExecutor {
        entry: Arc::clone(&entry),
        supervisor,
        timeout: None,
        steer: Arc::new(SteerCapture::default()),
    });
    let request = DuplexTurnStartRequest {
        session_id,
        message,
        turn_id: None,
        kind: TurnKind::Foreground,
        config: Some(Arc::new(entry.duplex_config())),
    };
    let registry = DuplexTurnRegistry::global();
    match TOKIO_RUNTIME.block_on(async move { registry.start_turn(executor, request) }) {
        Ok(snapshot) => respond(&mut env, ok_response(snapshot_json(&snapshot))),
        Err(error) => respond(&mut env, error_from_core(&error)),
    }
}

/// `nativeSendInput(String turnId, String messageJson)`.
#[no_mangle]
pub extern "system" fn duplex_turn_native_send_input(
    mut env: JNIEnv,
    _class: JClass,
    turn_id: JString,
    message_json: JString,
) -> jstring {
    let turn_id = extract_jstring(&mut env, turn_id);
    let raw = extract_jstring(&mut env, message_json);
    let message: Value = match serde_json::from_str(&raw) {
        Ok(message) => message,
        Err(error) => {
            return respond(
                &mut env,
                error_response(
                    "TURN_INVALID_REQUEST",
                    format!("messageJson is invalid: {error}"),
                ),
            )
        }
    };
    if !message.is_object() {
        return respond(
            &mut env,
            error_response("TURN_INVALID_REQUEST", "messageJson must be a JSON object"),
        );
    }
    let registry = DuplexTurnRegistry::global();
    match TOKIO_RUNTIME.block_on(async move { registry.send_input(&turn_id, message).await }) {
        Ok(()) => respond(&mut env, ok_response(json!({}))),
        Err(error) => respond(&mut env, error_from_core(&error)),
    }
}

/// `nativeCancelTurn(String turnId) -> boolean`.
#[no_mangle]
pub extern "system" fn duplex_turn_native_cancel(
    mut env: JNIEnv,
    _class: JClass,
    turn_id: JString,
) -> jboolean {
    let turn_id = extract_jstring(&mut env, turn_id);
    let registry = DuplexTurnRegistry::global();
    let lookup = turn_id.clone();
    match TOKIO_RUNTIME.block_on(async move { registry.cancel_turn(&lookup).await }) {
        Ok(true) => JNI_TRUE,
        Ok(false) => JNI_FALSE,
        Err(error) => {
            log::warn!("[duplex-turn] cancel {turn_id} failed: {}", error.message());
            JNI_FALSE
        }
    }
}

/// `nativeTurnStatus(String turnId) -> String`.
#[no_mangle]
pub extern "system" fn duplex_turn_native_status(
    mut env: JNIEnv,
    _class: JClass,
    turn_id: JString,
) -> jstring {
    let turn_id = extract_jstring(&mut env, turn_id);
    match DuplexTurnRegistry::global().turn_status(&turn_id) {
        Some(snapshot) => respond(&mut env, ok_response(snapshot_json(&snapshot))),
        None => respond(
            &mut env,
            error_response("TURN_NOT_FOUND", format!("unknown turnId: {turn_id}")),
        ),
    }
}

/// `nativeListTurns(String sessionId) -> String`.
#[no_mangle]
pub extern "system" fn duplex_turn_native_list(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
) -> jstring {
    let session_id = extract_jstring(&mut env, session_id);
    let turns: Vec<Value> = DuplexTurnRegistry::global()
        .list_turns(Some(&session_id))
        .iter()
        .map(snapshot_json)
        .collect();
    respond(&mut env, ok_response(json!({ "turns": turns })))
}

/// `nativeTurnSweep() -> int`. The registry sweeps against its own clock.
#[no_mangle]
pub extern "system" fn duplex_turn_native_sweep(_env: JNIEnv, _class: JClass) -> jint {
    DuplexTurnRegistry::global().sweep().min(jint::MAX as usize) as jint
}

/// `nativeSetListenerEnabled(boolean enabled)`.
#[no_mangle]
pub extern "system" fn duplex_turn_native_set_listener_enabled(
    _env: JNIEnv,
    _class: JClass,
    enabled: jboolean,
) {
    turn_sink()
        .java_enabled
        .store(enabled != JNI_FALSE, Ordering::SeqCst);
}

// ---------------------------------------------------------------------------
// Single-agent turn runtime
// ---------------------------------------------------------------------------

/// Agent id → live `Arc` address. The address disambiguates a recreated agent
/// with the same card id (Android Activity recreation) so the rail is
/// registered on the new instance instead of being skipped by id alone.
fn prepared_agents() -> &'static Mutex<HashMap<String, usize>> {
    static PREPARED: OnceLock<Mutex<HashMap<String, usize>>> = OnceLock::new();
    PREPARED.get_or_init(|| Mutex::new(HashMap::new()))
}

fn ensure_agent_prepared(
    agent_id: &str,
    agent: &Arc<openjiuwen_core::duplexagent::DuplexReActAgent>,
) -> Result<(), BaseError> {
    let address = Arc::as_ptr(agent) as usize;
    let already = prepared_agents()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(agent_id)
        .copied()
        == Some(address);
    if already {
        return Ok(());
    }
    TOKIO_RUNTIME.block_on(prepare_single_agent_turn(agent))?;
    prepared_agents()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(agent_id.to_string(), address);
    log::info!("[duplex-turn] single-agent turn runtime prepared agent={agent_id}");
    Ok(())
}

/// `nativePrepareAgentTurn(String agentId)`.
///
/// Registers the late-result merge rail on a live single duplex agent. Call
/// once after the agent is created and before the first turn.
#[no_mangle]
pub extern "system" fn duplex_turn_native_prepare_agent(
    mut env: JNIEnv,
    _class: JClass,
    agent_id: JString,
) -> jstring {
    let agent_id = extract_jstring(&mut env, agent_id);
    if agent_id.trim().is_empty() {
        return respond(
            &mut env,
            error_response("TURN_INVALID_REQUEST", "agentId is required"),
        );
    }
    let Some(agent) = get_duplex_react_agent(&agent_id) else {
        return respond(
            &mut env,
            error_response(
                "TURN_INVALID_REQUEST",
                format!("unknown agentId: {agent_id}"),
            ),
        );
    };
    match ensure_agent_prepared(&agent_id, &agent) {
        Ok(()) => respond(&mut env, ok_response(json!({"agentId": agent_id}))),
        Err(error) => respond(&mut env, error_from_core(&error)),
    }
}

/// `nativeStartAgentTurn(String agentId, String sessionId, String messageJson,
/// String turnId)`.
///
/// Admits one foreground turn on a **single** duplex agent. All turns of one
/// conversation share the agent's base session; a newer turn supersedes the
/// current one. `turnId` is optional (the registry generates `turn_N` when
/// blank); hosts should pass the id they use as the local-async merge group.
#[no_mangle]
pub extern "system" fn duplex_turn_native_start_agent(
    mut env: JNIEnv,
    _class: JClass,
    agent_id: JString,
    session_id: JString,
    message_json: JString,
    turn_id: JString,
) -> jstring {
    let agent_id = extract_jstring(&mut env, agent_id);
    let session_id = extract_jstring(&mut env, session_id);
    if agent_id.trim().is_empty() || session_id.trim().is_empty() {
        return respond(
            &mut env,
            error_response("TURN_INVALID_REQUEST", "agentId and sessionId are required"),
        );
    }
    let raw = extract_jstring(&mut env, message_json);
    let message: Value = match serde_json::from_str(&raw) {
        Ok(message) => message,
        Err(error) => {
            return respond(
                &mut env,
                error_response(
                    "TURN_INVALID_REQUEST",
                    format!("messageJson is invalid: {error}"),
                ),
            )
        }
    };
    if !message.is_object() {
        return respond(
            &mut env,
            error_response("TURN_INVALID_REQUEST", "messageJson must be a JSON object"),
        );
    }
    let requested_turn_id = extract_jstring(&mut env, turn_id);
    let requested_turn_id = requested_turn_id.trim();
    let Some(agent) = get_duplex_react_agent(&agent_id) else {
        return respond(
            &mut env,
            error_response(
                "TURN_INVALID_REQUEST",
                format!("unknown agentId: {agent_id}"),
            ),
        );
    };
    if let Err(error) = ensure_agent_prepared(&agent_id, &agent) {
        return respond(&mut env, error_from_core(&error));
    }

    let executor = Arc::new(SingleAgentTurnExecutor::new(agent));
    let mut turn_config = DuplexTurnConfig::default();
    if let Some(window) = message.get("merge_window_ms").and_then(Value::as_u64) {
        turn_config.merge_window_ms = window;
    }
    let request = DuplexTurnStartRequest {
        session_id,
        message,
        turn_id: (!requested_turn_id.is_empty()).then(|| requested_turn_id.to_string()),
        kind: TurnKind::Foreground,
        config: Some(Arc::new(turn_config)),
    };
    match TOKIO_RUNTIME
        .block_on(async move { DuplexTurnRegistry::global().start_turn(executor, request) })
    {
        Ok(snapshot) => respond(&mut env, ok_response(snapshot_json(&snapshot))),
        Err(error) => respond(&mut env, error_from_core(&error)),
    }
}

// ---------------------------------------------------------------------------
// Event delivery (Rust -> Java)
// ---------------------------------------------------------------------------

struct JavaTurnEventSink {
    java_enabled: AtomicBool,
}

static TURN_SINK: OnceLock<Arc<JavaTurnEventSink>> = OnceLock::new();

fn turn_sink() -> &'static Arc<JavaTurnEventSink> {
    TURN_SINK.get_or_init(|| {
        let sink = Arc::new(JavaTurnEventSink {
            java_enabled: AtomicBool::new(false),
        });
        // Route turn events through this sink (it also forwards to the team
        // callback framework, mirroring the core bridge sink).
        DuplexTurnRegistry::global().set_event_sink(Some(sink.clone()));
        sink
    })
}

#[async_trait]
impl DuplexTurnEventSink for JavaTurnEventSink {
    async fn emit(&self, event: Value) {
        // Keep the team callback framework in the loop.
        forward_turn_event_to_team_events(&event).await;
        if self.java_enabled.load(Ordering::SeqCst) {
            dispatch_to_java(&event);
        }
    }
}

/// Progress sink installed for all duplex workers: keep the team callback
/// framework path and mirror `AGENT_PROGRESS` to the Java listener.
struct JavaProgressSink;

#[async_trait]
impl DuplexProgressSink for JavaProgressSink {
    async fn emit(&self, event: Value) {
        forward_progress_event_to_team_events(&event).await;
        if turn_sink().java_enabled.load(Ordering::SeqCst) {
            dispatch_to_java(&event);
        }
    }
}

fn dispatch_to_java(event: &Value) {
    let payload = event.to_string();
    let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
    if vm_ptr.is_null() {
        return;
    }
    let vm = match unsafe { jni::JavaVM::from_raw(vm_ptr) } {
        Ok(vm) => vm,
        Err(error) => {
            log::warn!("[duplex-turn] failed to reconstruct JavaVM: {}", error);
            return;
        }
    };
    let mut env = match vm.attach_current_thread_permanently() {
        Ok(env) => env,
        Err(error) => {
            log::warn!("[duplex-turn] failed to attach JVM thread: {}", error);
            return;
        }
    };
    let class = match find_class(&mut env, CLASS_PATH) {
        Ok(class) => class,
        Err(error) => {
            let _ = env.exception_clear();
            log::warn!("[duplex-turn] class {} not found: {}", CLASS_PATH, error);
            return;
        }
    };
    let event_jstr = match env.new_string(&payload) {
        Ok(value) => value,
        Err(error) => {
            log::warn!("[duplex-turn] failed to create event string: {}", error);
            return;
        }
    };
    let event_obj = JObject::from(event_jstr);
    if let Err(error) = env.call_static_method(
        class,
        "dispatchEvent",
        "(Ljava/lang/String;)V",
        &[JValue::Object(&event_obj)],
    ) {
        let _ = env.exception_clear();
        log::warn!("[duplex-turn] dispatchEvent failed: {}", error);
    }
}

// ---------------------------------------------------------------------------
// Registration
// ---------------------------------------------------------------------------

/// Register `JniDuplexTurnRuntime` natives — called from `JNI_OnLoad`.
pub fn register_duplex_turn_methods(env: &mut JNIEnv) {
    // Install the sinks eagerly so TURN_*/AGENT_PROGRESS events reach
    // TeamEvents even before a Java listener is registered.
    let _ = turn_sink();
    set_global_progress_sink(Some(Arc::new(JavaProgressSink)));

    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStartTurn"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: duplex_turn_native_start as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSendInput"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: duplex_turn_native_send_input as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCancelTurn"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Z"),
            fn_ptr: duplex_turn_native_cancel as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeTurnStatus"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: duplex_turn_native_status as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeListTurns"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: duplex_turn_native_list as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeTurnSweep"),
            sig: jni::strings::JNIString::from("()I"),
            fn_ptr: duplex_turn_native_sweep as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSetListenerEnabled"),
            sig: jni::strings::JNIString::from("(Z)V"),
            fn_ptr: duplex_turn_native_set_listener_enabled as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativePrepareAgentTurn"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: duplex_turn_native_prepare_agent as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStartAgentTurn"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: duplex_turn_native_start_agent as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|error| {
            log::error!(
                "Failed to register JniDuplexTurnRuntime native methods: {}",
                error
            )
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn steer_capture_queues_and_drains_text() {
        let capture = SteerCapture::default();
        capture.push("set AC to 24".to_string()).await;
        capture.push("open the window".to_string()).await;
        assert_eq!(
            capture.take().await,
            vec!["set AC to 24".to_string(), "open the window".to_string()]
        );
        assert!(capture.take().await.is_empty());
    }

    #[test]
    fn handoff_detection_is_recursive() {
        assert!(is_handoff_result(
            &json!({"result_type": "background_delegation_handoff"})
        ));
        assert!(is_handoff_result(&json!({
            "output": {"result_type": "BACKGROUND_DELEGATION_HANDOFF"}
        })));
        assert!(!is_handoff_result(
            &json!({"result_type": "answer", "output": "done"})
        ));
    }
}
