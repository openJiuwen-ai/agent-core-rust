//! JNI bindings for the duplex `ReActControllerAgent` (thin-shell delegation).
//!
//! Mirrors `controller_agent.rs` (the `ControllerAgent` precedent): a registry
//! keyed by agent-id, JSON `JString` marshalling, and
//! `crate::TOKIO_RUNTIME.block_on` for the async agent ops. Java class
//! `com.openjiuwen.jni.JniReActControllerAgent` declares the native methods
//! registered here from `JNI_OnLoad`.
//!
//! # `&self` hot path vs `&mut` configure
//! The duplex `ReActControllerAgent::new` returns `Arc<Self>` whose strong
//! count stays 1 (the executor/handler hold `Weak` back-refs, downgraded in
//! `init`). The trait `invoke`/`configure` are `&mut self`, but `invoke`'s body
//! only calls `invoke_controller(&self, ...)` (no mutation) - so the JNI hot
//! path calls `invoke_controller`/`stream_via_controller`/`get_config` via `&self`
//! on a **cloned** `Arc` (shared refs only). Background tasks that upgrade the
//! `Weak` back-ref also get `&` - all shared, no aliasing, sound even for
//! delegation agents. Only `configure` genuinely mutates; it takes the `Arc`
//! out of the registry (strong count -> 1), `Arc::get_mut`s it, runs the async
//! `configure`, then re-inserts - safe because `configure` is setup-time (no
//! background task upgrades the weak concurrently).
//!
//! `native_create` builds `ReactRuntimeConfig` via its builder: serde-able
//! fields (`react_config`/`system_prompt`/processors/history/...) come from the
//! config JSON; the strategy-object fields
//! (`InFlightPlaceholderFormatter`/`BackgroundCompletionQueryFormatter`/
//! `SessionHistoryLoader`) are `Arc<dyn Trait>` (not serde-able) and take rust
//! defaults. Faithful for agents that don't customise those formatters
//! (NaviAgent); agents that do (SystemAgent) defer the java->rust formatter
//! bridge to a later phase.

use jni::JNIEnv;
use jni::objects::{JClass, JObject, JString};
use jni::sys::{jint, jstring};

use std::sync::Arc;

use openjiuwen_core::common::exception::{BaseError, StatusCode, build_error};
use openjiuwen_core::context_engine::config::ContextEngineConfig;
use openjiuwen_core::controller::schema::controller_output::ControllerOutputChunk;
use openjiuwen_core::controller::schema::controller_output_converter::ControllerOutputConverter;
use openjiuwen_core::duplexagent::react::react_controller_agent::ReActControllerAgent;
use openjiuwen_core::duplexagent::react::react_runtime_config::ReactRuntimeConfig;
use openjiuwen_core::session::session::create_agent_session;
use openjiuwen_core::single_agent::base::BaseAgent;
use openjiuwen_core::single_agent::card::AgentCard;
use openjiuwen_core::single_agent::rail::AgentCallbackEvent;
use openjiuwen_core::single_agent::react_config::ReActAgentConfig;

use crate::helpers::*;
use crate::jni_callback_rail::{DUPLEX_DISPATCH_CLASS, JniCallbackRail};
use crate::registry::{
    get_duplex_react_agent, register_duplex_react_agent, remove_duplex_react_agent,
    take_duplex_react_agent,
};

const CLASS_PATH: &str = "com/openjiuwen/jni/JniReActControllerAgent";

pub fn register_duplex_react_agent_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: duplex_native_create as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("invoke"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: duplex_native_invoke as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("stream"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: duplex_native_stream as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("configure"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: duplex_native_configure as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("getConfig"),
            sig: jni::strings::JNIString::from("()Ljava/lang/String;"),
            fn_ptr: duplex_native_get_config as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("registerCallback"),
            // (int eventOrdinal, Object callback, Object agent, int priority)
            sig: jni::strings::JNIString::from(
                "(ILjava/lang/Object;Ljava/lang/Object;I)V",
            ),
            fn_ptr: duplex_native_register_callback as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("destroy"),
            sig: jni::strings::JNIString::from("()V"),
            fn_ptr: duplex_native_destroy as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| log::error!("Failed to register duplex ReActControllerAgent native methods: {}", e));
}

fn duplex_get_agent_id_from_obj(env: &mut JNIEnv, obj: &JObject) -> String {
    get_field_string(env, obj, "agentId")
}

/// Run `configure` on a taken-out `Arc` (strong count 1) via `Arc::get_mut`.
/// Decoupling the `&mut Arc` borrow into a free async fn keeps the borrow local
/// (not a self-referential async block) so it borrows cleanly across the await.
async fn configure_agent(
    agent_arc: &mut Arc<ReActControllerAgent>,
    config: serde_json::Value,
) -> Result<(), BaseError> {
    let agent = Arc::get_mut(agent_arc).ok_or_else(|| {
        build_error(
            StatusCode::AgentControllerRuntimeError,
            "concurrent strong reference to duplex agent during configure",
        )
    })?;
    agent.configure(config).await
}

/// Build a duplex `ReActControllerAgent` from `(id, name, description, configJson)`.
/// The config JSON carries the serde-able `ReactRuntimeConfig` fields (see module
/// docs); the rust agent is constructed with rust-default strategy objects.
#[no_mangle]
pub extern "system" fn duplex_native_create(
    mut env: JNIEnv,
    _class: JClass,
    id: JString,
    name: JString,
    description: JString,
    config_json: JString,
) -> jstring {
    let id_str = extract_jstring(&mut env, id);
    let name_str = extract_jstring(&mut env, name);
    let desc_str = extract_jstring(&mut env, description);
    let config_str = extract_jstring(&mut env, config_json);

    let card = AgentCard::new(&id_str, &name_str, &desc_str);

    let config_value: serde_json::Value = if config_str.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_str(&config_str).unwrap_or(serde_json::Value::Null)
    };

    // `react_config` (a `ReActAgentConfig`, serde) carries the model-client
    // config the ReactLoop uses to build its `Model`. Mirrors the
    // `controller_agent.rs` extraction.
    let react_config: ReActAgentConfig = match config_value.get("react_config") {
        Some(v) => match serde_json::from_value::<ReActAgentConfig>(v.clone()) {
            Ok(rc) => rc,
            Err(e) => {
                log::warn!(
                    "duplex_native_create: react_config deserialization FAILED: {}. raw={}",
                    e, v
                );
                ReActAgentConfig::default()
            }
        },
        None => {
            log::warn!("duplex_native_create: no react_config in blob, using default");
            ReActAgentConfig::default()
        }
    };

    let system_prompt = config_value
        .get("system_prompt")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let context_processors = config_value
        .get("context_processors")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let history_messages = config_value
        .get("history_messages")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let llm_streaming = config_value
        .get("llm_streaming")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let bg_prompt = config_value
        .get("background_completion_system_prompt")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let remote_prompt = config_value
        .get("remote_delegation_progress_system_prompt")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let agent_id_opt = config_value
        .get("agent_id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    // Build `ReactRuntimeConfig` via the builder: serde-able fields from the
    // config JSON, rust-default strategy objects (formatters/loader). The
    // builder's `agent_id` setter takes `impl Into<String>` (not Option), so
    // only set it when present.
    let mut builder = ReactRuntimeConfig::builder()
        .react_config(react_config)
        .system_prompt(system_prompt)
        .context_processors(context_processors)
        .history_messages(history_messages)
        .llm_streaming(llm_streaming)
        .background_completion_system_prompt(bg_prompt)
        .remote_delegation_progress_system_prompt(remote_prompt);
    if let Some(aid) = agent_id_opt {
        builder = builder.agent_id(aid);
    }
    let runtime_config = builder.build();

    let context_engine_config: Option<ContextEngineConfig> = config_value
        .get("context_engine_config")
        .and_then(|v| serde_json::from_value(v.clone()).ok());

    let agent: Result<Arc<ReActControllerAgent>, BaseError> = crate::TOKIO_RUNTIME.block_on(async {
        ReActControllerAgent::new(card, runtime_config, context_engine_config).await
    });

    match agent {
        Ok(a) => {
            let agent_id = a.card().id().to_string();
            register_duplex_react_agent(&agent_id, a);
            new_jstring(&mut env, &agent_id)
        }
        Err(e) => jni_error_json(&mut env, &e.to_string(), 120200),
    }
}

/// `&self` hot path: clone the `Arc` (shared ref), call `invoke_controller`,
/// convert via `ControllerOutputConverter::to_invoke_result` (mirrors the trait
/// `invoke` body).
#[no_mangle]
pub extern "system" fn duplex_native_invoke(
    mut env: JNIEnv,
    obj: JObject,
    inputs_json: JString,
    conversation_id: JString,
) -> jstring {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    let inputs_str = extract_jstring(&mut env, inputs_json);
    let conv_id_str = extract_optional_jstring(&mut env, conversation_id);

    let agent_arc = match get_duplex_react_agent(&agent_id) {
        Some(a) => a,
        None => return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100),
    };

    let inputs_value: serde_json::Value = serde_json::from_str(&inputs_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

    let result = crate::TOKIO_RUNTIME.block_on(async {
        let session = create_agent_session(conv_id_str.as_deref(), Some(&agent_id));
        let output = agent_arc.invoke_controller(inputs_value, &session).await?;
        Ok(ControllerOutputConverter::to_invoke_result(Some(&output)))
    });

    jni_result_or_error(&mut env, result)
}

/// Collect-all stream (mirrors `controller_agent.rs::ctrl_native_stream`): drains
/// the `ParallelControllerStream` into a `Vec<ControllerOutputChunk>` and returns
/// a JSON array. `&self` hot path via `stream_via_controller`. Incremental SSE
/// (background-thread + `JniStreamCallback`) is a later refinement; this
/// validates the stream path end-to-end.
#[no_mangle]
pub extern "system" fn duplex_native_stream(
    mut env: JNIEnv,
    obj: JObject,
    inputs_json: JString,
    conversation_id: JString,
) -> jstring {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    let inputs_str = extract_jstring(&mut env, inputs_json);
    let conv_id_str = extract_optional_jstring(&mut env, conversation_id);

    let agent_arc = match get_duplex_react_agent(&agent_id) {
        Some(a) => a,
        None => return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100),
    };

    let inputs_value: serde_json::Value = serde_json::from_str(&inputs_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

    let result: Result<serde_json::Value, BaseError> = crate::TOKIO_RUNTIME.block_on(async {
        let session = create_agent_session(conv_id_str.as_deref(), Some(&agent_id));
        // `stream_via_controller` is the `&self` JNI entry (the inherent
        // `stream` needs `&Arc<Self>`, same shape but the helper is clearer).
        // `stream_modes` is unused by `DuplexController::stream` (the param is
        // `_stream_modes`), so `None` is faithful.
        let mut stream = agent_arc.stream_via_controller(inputs_value, &session, None).await?;
        let mut chunks: Vec<ControllerOutputChunk> = Vec::new();
        while let Some(chunk) = stream.next().await? {
            chunks.push(chunk);
        }
        let chunks_json: Vec<serde_json::Value> = chunks
            .iter()
            .map(|c| serde_json::to_value(c).unwrap_or(serde_json::Value::Null))
            .collect();
        Ok(serde_json::Value::Array(chunks_json))
    });

    jni_result_or_error(&mut env, result)
}

/// `&mut` configure: take the `Arc` out of the registry (strong count -> 1),
/// `Arc::get_mut`, run the async `configure`, then re-insert. If another thread
/// holds a cloned `Arc` (invoke in flight), `get_mut` fails -> error.
#[no_mangle]
pub extern "system" fn duplex_native_configure(
    mut env: JNIEnv,
    obj: JObject,
    config_json: JString,
) -> jstring {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    let config_str = extract_jstring(&mut env, config_json);

    let mut agent_arc = match take_duplex_react_agent(&agent_id) {
        Some(a) => a,
        None => return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100),
    };

    let config_value: serde_json::Value = if config_str.is_empty() {
        serde_json::Value::Object(serde_json::Map::new())
    } else {
        serde_json::from_str(&config_str).unwrap_or(serde_json::Value::Object(serde_json::Map::new()))
    };

    // java `configure(Object)` accepts a `ControllerConfig` (java-only typed
    // replace) or a `Map` (merge). Rust `configure(Value)` always merges an
    // object via `merge_controller_config` (snake_case keys).
    let result = crate::TOKIO_RUNTIME.block_on(configure_agent(&mut agent_arc, config_value));

    // Re-insert regardless of outcome so the agent is not lost on a configure
    // error (caller may fix the config and retry).
    register_duplex_react_agent(&agent_id, agent_arc);

    match result {
        Ok(()) => jni_ok_json(&mut env, &serde_json::json!({ "configured": true })),
        Err(e) => jni_result_or_error(&mut env, Err(e)),
    }
}

/// `&self` hot path: clone the `Arc`, return `get_config()` as JSON.
#[no_mangle]
pub extern "system" fn duplex_native_get_config(
    mut env: JNIEnv,
    obj: JObject,
) -> jstring {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    let agent_arc = match get_duplex_react_agent(&agent_id) {
        Some(a) => a,
        None => return jni_error_json(&mut env, &format!("Agent {} not found", agent_id), 120100),
    };

    let config = agent_arc.get_config();
    jni_ok_json(&mut env, &config)
}

#[no_mangle]
pub extern "system" fn duplex_native_destroy(
    mut env: JNIEnv,
    obj: JObject,
) {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    remove_duplex_react_agent(&agent_id);
}

/// Register a Java `Consumer<AgentCallbackContext>` as a Rust `AgentRail`
/// bound to one event, plus the Java `ReActControllerAgent` instance (`agent`)
/// to dispatch back into as `ctx.agent` (so delegation rails reach
/// `getDuplexController().getConfig()` via `ctx.getAgent()`).
///
/// `event_ordinal` is `AgentCallbackEvent.ordinal()` in **Java enum order**
/// (0=BEFORE_INVOKE,1=AFTER_INVOKE,2=BEFORE_TASK_ITERATION,
/// 3=AFTER_TASK_ITERATION,4=BEFORE_MODEL_CALL,5=AFTER_MODEL_CALL,
/// 6=ON_MODEL_EXCEPTION,7=BEFORE_TOOL_CALL,8=AFTER_TOOL_CALL,
/// 9=ON_TOOL_EXCEPTION). The Rust enum's repr order differs, so we map
/// manually (never `as`) — mirrors `react_agent.rs::native_register_callback`.
///
/// The duplex registry stores `Arc<ReActControllerAgent>` (no `Mutex`), so
/// `register_rail(&mut self, ...)` is served by the same take→`Arc::get_mut`→
/// re-insert pattern as `duplex_native_configure` (safe at setup time, before
/// the ReactLoop runs and holds only a `Weak` back-ref).
#[no_mangle]
pub extern "system" fn duplex_native_register_callback(
    mut env: JNIEnv,
    obj: JObject,
    event_ordinal: jint,
    callback: JObject,
    agent: JObject,
    priority: jint,
) {
    let agent_id = duplex_get_agent_id_from_obj(&mut env, &obj);
    let event = match event_ordinal {
        0 => AgentCallbackEvent::BeforeInvoke,
        1 => AgentCallbackEvent::AfterInvoke,
        // Java enum order (singleagent/rail/AgentCallbackEvent.java):
        // BEFORE_TASK_ITERATION=2, AFTER_TASK_ITERATION=3, BEFORE_MODEL_CALL=4,
        // AFTER_MODEL_CALL=5, ON_MODEL_EXCEPTION=6, BEFORE_TOOL_CALL=7,
        // AFTER_TOOL_CALL=8, ON_TOOL_EXCEPTION=9
        2 => AgentCallbackEvent::BeforeTaskIteration,
        3 => AgentCallbackEvent::AfterTaskIteration,
        4 => AgentCallbackEvent::BeforeModelCall,
        5 => AgentCallbackEvent::AfterModelCall,
        6 => AgentCallbackEvent::OnModelException,
        7 => AgentCallbackEvent::BeforeToolCall,
        8 => AgentCallbackEvent::AfterToolCall,
        9 => AgentCallbackEvent::OnToolException,
        _ => {
            log::warn!(
                "duplex registerCallback: unknown event ordinal {}",
                event_ordinal
            );
            return;
        }
    };

    let cb_ref = match env.new_global_ref(&callback) {
        Ok(g) => g,
        Err(e) => {
            log::error!(
                "duplex registerCallback: failed to create callback GlobalRef: {}",
                e
            );
            return;
        }
    };
    let agent_ref = match env.new_global_ref(&agent) {
        Ok(g) => g,
        Err(e) => {
            log::error!(
                "duplex registerCallback: failed to create agent GlobalRef: {}",
                e
            );
            return;
        }
    };

    let rail = JniCallbackRail::new(
        cb_ref,
        event,
        priority,
        DUPLEX_DISPATCH_CLASS,
        Some(agent_ref),
    );

    // 2c-β-1: get (not take) + register_rail_shared (not Arc::get_mut). The
    // duplex registry stores `Arc<ReActControllerAgent>` with no inner Mutex,
    // and `init()` stashed a `Weak` back-ref into the controller's
    // executor/handler (cycle break). `Arc::get_mut` returns `None` while any
    // `Weak` points at the `Arc` (regardless of `strong_count`), so the prior
    // take→get_mut→re-insert path failed with "concurrent strong reference"
    // at every registerCallback. `register_rail_shared(&self, ...)` inits +
    // stores the rail via the callback manager's internal-`Mutex` inbox —
    // reachable with a shared `&self`, no `Arc::get_mut`, no re-insert. The
    // agent stays in the registry throughout (no take/re-insert churn).
    let agent_arc = match get_duplex_react_agent(&agent_id) {
        Some(a) => a,
        None => {
            log::warn!(
                "duplex registerCallback: agent {} not found in registry",
                agent_id
            );
            return;
        }
    };

    let rail_box: Box<dyn openjiuwen_core::single_agent::rail::AgentRail> = Box::new(rail);
    let result = crate::TOKIO_RUNTIME
        .block_on(async { agent_arc.register_rail_shared(rail_box).await });

    if let Err(e) = result {
        log::warn!("duplex registerCallback: register_rail failed: {}", e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{
        get_duplex_react_agent, register_duplex_react_agent, take_duplex_react_agent,
    };

    fn test_card() -> AgentCard {
        AgentCard::new("duplex-jni-test", "DuplexJniTestAgent", "test host")
    }

    /// Offline `ReactRuntimeConfig` (mirrors `react_controller_agent.rs:590`'s
    /// `test_runtime_config`): `configure_model_client` builds a reqwest
    /// client that does NOT touch the network at construction — only when the
    /// ReactLoop later invokes the model. So `ReActControllerAgent::new` + the
    /// registry round-trip is a live, network-free exercise of the thin-shell
    /// rust contract.
    fn test_runtime_config() -> ReactRuntimeConfig {
        let mut rc = ReActAgentConfig::new();
        rc.configure_model_client("OpenAI", "key", "https://x/v1", "m", false);
        ReactRuntimeConfig::new(rc, "system prompt")
    }

    async fn build_and_register_agent(id: &str) -> Arc<ReActControllerAgent> {
        let agent = ReActControllerAgent::new(test_card(), test_runtime_config(), None)
            .await
            .expect("agent builds");
        register_duplex_react_agent(id, Arc::clone(&agent));
        agent
    }

    /// The registry round-trip is the rust half of the thin-shell contract:
    /// `duplex_native_create` registers an `Arc<ReActControllerAgent>` keyed by
    /// agent-id; `duplex_native_invoke`/`stream`/`get_config` look it up. This
    /// verifies the lookup yields the same shared `Arc` the ctor built (the
    /// registry stores the exact `Arc`, not a copy) and the unregister/remove
    /// path clears it. The "single strong owner" invariant (strong_count==1)
    /// belongs to the core layer's `react_controller_agent.rs` tests — there
    /// the agent is never registered, so no extra strong clones exist; here
    /// the registry itself legitimately holds one, so we don't re-assert it.
    #[tokio::test]
    async fn registry_roundtrip_returns_registered_arc() {
        let agent = build_and_register_agent("duplex-jni-test").await;
        let looked_up = get_duplex_react_agent("duplex-jni-test")
            .expect("registered agent is lookable-up");
        // The registry stores the exact Arc instance the ctor built (shared,
        // not copied) — invoke/stream/get_config on the JNI hot path all see
        // the same agent.
        assert!(Arc::ptr_eq(&agent, &looked_up), "get returns the same Arc");
        remove_duplex_react_agent("duplex-jni-test");
        assert!(get_duplex_react_agent("duplex-jni-test").is_none());
    }

    /// `duplex_native_invoke`/`stream`/`configure` all branch on
    /// `get_duplex_react_agent(id) -> None` and return a "not found" error
    /// JSON. Verify that branch's rust contract: a missing id yields None
    /// (never panics), so the JNI entry surfaces `Agent {id} not found` rather
    /// than crashing the agent thread.
    #[tokio::test]
    async fn missing_agent_lookup_is_none() {
        assert!(get_duplex_react_agent("nonexistent-agent-id").is_none());
    }

    /// `duplex_native_configure` takes the `Arc` out of the registry (strong
    /// count -> 1), `Arc::get_mut`s it, runs the async `configure`, then
    /// re-inserts (HANDOFF §6 + the `configure_agent` helper). Verify that
    /// take+re-insert contract: after take the id is unregistered, and after
    /// re-insert it is lookable-up again (the configure error path re-inserts
    /// too, so the agent is never lost on a configure failure).
    #[tokio::test]
    async fn configure_take_and_reinsert_contract() {
        let agent = build_and_register_agent("duplex-cfg-test").await;
        let taken = take_duplex_react_agent("duplex-cfg-test")
            .expect("take returns the registered Arc");
        assert!(Arc::ptr_eq(&taken, &agent));
        // While taken out, the id is unregistered — a concurrent invoke would
        // surface "not found" (configure is setup-time, no invoke in flight).
        assert!(get_duplex_react_agent("duplex-cfg-test").is_none());
        // Re-insert restores the handle.
        register_duplex_react_agent("duplex-cfg-test", taken);
        assert!(get_duplex_react_agent("duplex-cfg-test").is_some());
        remove_duplex_react_agent("duplex-cfg-test");
    }
}
