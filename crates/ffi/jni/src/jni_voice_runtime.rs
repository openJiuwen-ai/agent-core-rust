//! Java 提供 PCM、ASR 和 DVM 事件。Rust 处理轮次、模型和工具，按实例回送播报事件。

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use jni::objects::{GlobalRef, JByteArray, JClass, JObject, JString, JValue};
use jni::sys::{jint, jlong, jstring};
use jni::JNIEnv;
use serde_json::{json, Value};

use openjiuwen_core::duplexagent::agent_registry::get_duplex_react_agent;
use openjiuwen_core::duplexagent::voice::{
    AsrFinal, AsrRejection, AudioFrame, AudioSegmentStore, CompactToolCallConfig,
    DuplexVoiceConfig, DuplexVoicePort, InMemoryAudioSegmentStore, TtsPort, VoiceInterruptSink,
    VoiceResult, VoiceRuntimeState, VoiceSessionStatus, VoiceState, VoiceToolResult,
    VoiceToolResultSummarizer, VoiceTurnListener,
};
use openjiuwen_core::runner::voice::{
    HttpAudioFcClient, HttpAudioFcConfig, VoiceAgentTurnExecutor, VoiceTurnRuntime,
    VoiceTurnRuntimeConfig, VoiceTurnRuntimeDeps,
};

use crate::helpers::{extract_jstring, find_class, new_jstring};

const CLASS_PATH: &str = "com/openjiuwen/jni/JniVoiceRuntime";

// 在加载库的线程上保留类引用。Tokio 的工作线程没有调用方的类加载器。
// 每次调用都释放局部引用，避免长期运行的会话耗尽 JNI 引用表。
static VOICE_JAVA: OnceLock<(jni::JavaVM, GlobalRef)> = OnceLock::new();

fn in_java<T>(run: impl FnOnce(&mut JNIEnv, &JClass<'_>) -> jni::errors::Result<T>) -> Option<T> {
    let (vm, global) = VOICE_JAVA.get()?;
    let mut env = vm.attach_current_thread_as_daemon().ok()?;
    let class: &JClass = global.as_obj().into();
    match env.with_local_frame(16, |env| run(env, class)) {
        Ok(result) => Some(result),
        Err(e) => {
            let _ = env.exception_clear();
            log::warn!("voice runtime callback failed: {e}");
            None
        }
    }
}

fn emit_event(handle: jlong, event: Value) {
    in_java(|env, class| {
        let payload = JObject::from(env.new_string(event.to_string())?);
        env.call_static_method(
            class,
            "dispatchEvent",
            "(JLjava/lang/String;)V",
            &[JValue::Long(handle), JValue::Object(&payload)],
        )?;
        Ok(())
    });
}

fn emit_error(handle: jlong, message: impl Into<String>) {
    emit_event(handle, json!({"type":"ERROR","message":message.into()}));
}

struct JavaCallbacks(jlong);

impl TtsPort for JavaCallbacks {
    fn speak(&self, text: &str) -> VoiceResult<()> {
        emit_event(self.0, json!({"type": "TTS_SPEAK", "text": text}));
        Ok(())
    }

    fn stop(&self) -> VoiceResult<()> {
        emit_event(self.0, json!({"type": "TTS_STOP"}));
        Ok(())
    }
}

/// DVM 传输由 Java 持有；core 只通过该端口回灌助手文本。

impl DuplexVoicePort for JavaCallbacks {
    fn start(&self, _config: DuplexVoiceConfig) -> VoiceResult<()> {
        Ok(())
    }

    fn push_audio(&self, _frame: &AudioFrame) -> VoiceResult<()> {
        Ok(())
    }

    fn feed_text(&self, text: &str) -> VoiceResult<()> {
        emit_event(self.0, json!({"type": "DVM_FEED_TEXT", "text": text}));
        Ok(())
    }

    fn stop_text_feed(&self) -> VoiceResult<()> {
        emit_event(self.0, json!({"type": "DVM_TEXT_END"}));
        Ok(())
    }

    fn finish(&self) -> VoiceResult<()> {
        Ok(())
    }

    fn status(&self) -> VoiceResult<VoiceSessionStatus> {
        Ok(VoiceSessionStatus::default())
    }
}

impl VoiceInterruptSink for JavaCallbacks {
    fn on_interrupt(&self, session_id: &str, reason: &str) {
        emit_event(
            self.0,
            json!({
                "type": "INTERRUPT",
                "sessionId": session_id,
                "reason": reason,
            }),
        );
    }
}

impl VoiceTurnListener for JavaCallbacks {
    fn on_state(&self, state: VoiceRuntimeState) {
        emit_event(self.0, json!({"type": "STATE", "state": state_name(state)}));
    }

    fn on_reply(&self, turn_id: &str, text: &str) {
        emit_event(
            self.0,
            json!({
                "type": "REPLY",
                "turnId": turn_id,
                "text": text,
                "outcome": "answer",
            }),
        );
    }

    fn on_reject(&self, turn_id: &str, reason: &str) {
        emit_event(
            self.0,
            json!({
                "type": "REJECT",
                "turnId": turn_id,
                "reason": reason,
                "outcome": "reject",
            }),
        );
    }

    fn on_error(&self, message: &str) {
        emit_error(self.0, message);
    }

    fn on_tool_call(&self, turn_id: &str, calls: &[openjiuwen_core::models::ToolCall]) {
        emit_event(
            self.0,
            json!({
                "type": "TOOL_CALL",
                "turnId": turn_id,
                "calls": calls,
            }),
        );
    }

    fn on_tool_result(
        &self,
        turn_id: &str,
        results: &[openjiuwen_core::duplexagent::voice::VoiceToolResult],
    ) {
        emit_event(
            self.0,
            json!({
                "type": "TOOL_RESULT",
                "turnId": turn_id,
                "results": results,
            }),
        );
    }
}

impl VoiceToolResultSummarizer for JavaCallbacks {
    fn summarize(&self, results: &[VoiceToolResult]) -> Option<String> {
        let text: String = in_java(|env, class| {
            let payload = JObject::from(env.new_string(json!(results).to_string())?);
            let response = env
                .call_static_method(
                    class,
                    "dispatchToolResultSummary",
                    "(Ljava/lang/String;)Ljava/lang/String;",
                    &[JValue::Object(&payload)],
                )?
                .l()?;
            if response.is_null() {
                return Ok(String::new());
            }
            let text: String = env.get_string(&JString::from(response))?.into();
            Ok(text)
        })?;
        (!text.trim().is_empty()).then_some(text)
    }
}

fn state_name(state: VoiceRuntimeState) -> &'static str {
    match state {
        VoiceRuntimeState::Idle => "idle",
        VoiceRuntimeState::Listening => "listening",
        VoiceRuntimeState::Thinking => "thinking",
        VoiceRuntimeState::Speaking => "speaking",
    }
}

struct VoiceEntry {
    runtime: Arc<VoiceTurnRuntime>,
}

static ENTRIES: OnceLock<Mutex<HashMap<jlong, Arc<VoiceEntry>>>> = OnceLock::new();
static NEXT_HANDLE: AtomicI64 = AtomicI64::new(1);
static NEXT_UTTERANCE: AtomicI64 = AtomicI64::new(1);

fn entries() -> &'static Mutex<HashMap<jlong, Arc<VoiceEntry>>> {
    ENTRIES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn entry(handle: jlong) -> Option<Arc<VoiceEntry>> {
    entries()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&handle)
        .cloned()
}

fn required_str<'a>(
    object: &'a serde_json::Map<String, Value>,
    key: &str,
) -> Result<&'a str, String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("config.{key} is required"))
}

fn parse_fc_config(value: &Value) -> Result<HttpAudioFcConfig, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "config must be a JSON object".to_string())?;
    let mut config = HttpAudioFcConfig::new(
        required_str(object, "fcEndpoint")?,
        object.get("fcApiKey").and_then(Value::as_str).unwrap_or(""),
        required_str(object, "fcModel")?,
        required_str(object, "fcSystemPrompt")?,
    );
    if let Some(tools_json) = object.get("fcToolsJson").and_then(Value::as_str) {
        if !tools_json.trim().is_empty() {
            config.tools = Some(
                serde_json::from_str(tools_json)
                    .map_err(|error| format!("config.fcToolsJson is invalid: {error}"))?,
            );
        }
    }
    if let Some(prefix) = object.get("fcUserTextPrefix").and_then(Value::as_str) {
        config.user_text_prefix = prefix.to_string();
    }
    if let Some(prompt) = object.get("fcFinalAnswerPrompt").and_then(Value::as_str) {
        config.final_answer_system_prompt = prompt.to_string();
    }
    if let Some(timeout) = object.get("fcTimeoutMs").and_then(Value::as_u64) {
        config.timeout_ms = timeout;
    }
    if let Some(temperature) = object.get("fcTemperature").and_then(Value::as_f64) {
        config.temperature = temperature as f32;
    }
    if let Some(max_tokens) = object.get("fcMaxTokens").and_then(Value::as_u64) {
        config.max_tokens = Some(max_tokens.min(u32::MAX as u64) as u32);
    }
    config.include_history_in_audio = object
        .get("includeHistoryInAudio")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    config.answer_after_tools = object
        .get("fcAnswerAfterTools")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    config.text_fallback_on_audio_reject = object
        .get("textFallbackOnAudioReject")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if let Some(path) = object.get("debugAudioPath").and_then(Value::as_str) {
        if !path.trim().is_empty() {
            config.debug_audio_path = Some(path.to_string());
        }
    }
    if let Some(tool_calls) = object.get("toolCallConfig") {
        config.tool_call_config =
            serde_json::from_value::<CompactToolCallConfig>(tool_calls.clone())
                .map_err(|error| format!("config.toolCallConfig is invalid: {error}"))?;
    }
    Ok(config)
}

fn respond(env: &mut JNIEnv, value: Value) -> jstring {
    new_jstring(
        env,
        &serde_json::to_string(&value).unwrap_or_else(|_| "{\"ok\":false}".to_string()),
    )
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
    map.insert("ok".to_string(), Value::Bool(true));
    Value::Object(map)
}

fn error_response(message: impl Into<String>) -> Value {
    json!({"ok": false, "error": {"message": message.into()}})
}

/// `nativeCreate(String agentId, String sessionId, String configJson)`.
extern "system" fn voice_runtime_native_create(
    mut env: JNIEnv,
    _class: JClass,
    agent_id: JString,
    session_id: JString,
    config_json: JString,
) -> jstring {
    let agent_id = extract_jstring(&mut env, agent_id);
    let session_id = extract_jstring(&mut env, session_id);
    let raw_config = extract_jstring(&mut env, config_json);
    if agent_id.trim().is_empty() || session_id.trim().is_empty() {
        return respond(
            &mut env,
            error_response("agentId and sessionId are required"),
        );
    }
    let config_value: Value = match serde_json::from_str(&raw_config) {
        Ok(value) => value,
        Err(error) => {
            return respond(
                &mut env,
                error_response(format!("configJson is invalid: {error}")),
            )
        }
    };
    let fc_config = match parse_fc_config(&config_value) {
        Ok(config) => config,
        Err(error) => return respond(&mut env, error_response(error)),
    };
    let Some(agent) = get_duplex_react_agent(&agent_id) else {
        return respond(
            &mut env,
            error_response(format!("unknown agentId: {agent_id}")),
        );
    };

    let fc = match HttpAudioFcClient::new(fc_config) {
        Ok(client) => Arc::new(client),
        Err(error) => return respond(&mut env, error_response(error.message())),
    };
    let segments: Arc<dyn AudioSegmentStore> = Arc::new(InMemoryAudioSegmentStore::default());
    let max_tool_rounds = config_value
        .get("maxToolRounds")
        .and_then(Value::as_u64)
        .unwrap_or(3)
        .max(1) as usize;
    let handle = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    let callbacks = Arc::new(JavaCallbacks(handle));
    let listener: Arc<dyn VoiceTurnListener> = callbacks.clone();
    let summarizer: Arc<dyn VoiceToolResultSummarizer> = callbacks.clone();
    let session_fc = Arc::clone(&fc);
    let executor = Arc::new(
        VoiceAgentTurnExecutor::new(agent, fc, segments.clone(), max_tool_rounds)
            .with_listener(Arc::clone(&listener))
            .with_summarizer(Arc::clone(&summarizer)),
    );

    let merge_window_ms = config_value
        .get("mergeWindowMs")
        .and_then(Value::as_u64)
        .unwrap_or(4_000);
    let max_utterance_bytes = config_value
        .get("maxUtteranceBytes")
        .and_then(Value::as_u64)
        .unwrap_or(16_000 * 2 * 15)
        .min(usize::MAX as u64) as usize;
    let runtime = Arc::new(VoiceTurnRuntime::new(VoiceTurnRuntimeDeps {
        session_id,
        executor: executor.clone(),
        segments,
        tts: callbacks.clone(),
        interrupt_sink: callbacks.clone(),
        voice: Some(callbacks),
        asr: None,
        listener: Some(listener),
        summarizer: Some(summarizer),
        fc: Some(session_fc),
        max_tool_rounds,
        config: VoiceTurnRuntimeConfig {
            // DVM 传输由 Java 持有；core 只需要一个已启用的 DVM 端口来
            // 接收 feed_text 事件，endpoint 不参与路由。
            duplex_config: Some(DuplexVoiceConfig {
                endpoint: "host-managed".to_string(),
                token: None,
                sample_rate_hz: 16_000,
                frame_ms: 240,
            }),
            merge_window_ms,
            max_utterance_bytes,
            ..VoiceTurnRuntimeConfig::default()
        },
    }));

    entries()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(handle, Arc::new(VoiceEntry { runtime }));
    respond(&mut env, ok_response(json!({"handle": handle})))
}

/// `nativeStart(long handle)`.
extern "system" fn voice_runtime_native_start(_env: JNIEnv, _class: JClass, handle: jlong) {
    let Some(entry) = entry(handle) else {
        emit_error(handle, format!("unknown voice runtime handle: {handle}"));
        return;
    };
    let _guard = crate::TOKIO_RUNTIME.enter();
    if let Err(error) = entry.runtime.start_session() {
        emit_error(handle, error.message());
    }
}

/// `nativeStop(long handle)`.
extern "system" fn voice_runtime_native_stop(_env: JNIEnv, _class: JClass, handle: jlong) {
    let Some(entry) = entry(handle) else {
        emit_error(handle, format!("unknown voice runtime handle: {handle}"));
        return;
    };
    let _guard = crate::TOKIO_RUNTIME.enter();
    if let Err(error) = entry.runtime.stop_session() {
        emit_error(handle, error.message());
    }
}

/// `nativePushAudio(long handle, byte[] pcm16, int sampleRateHz, int channels)`.
extern "system" fn voice_runtime_native_push_audio(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    pcm16: JByteArray,
    sample_rate_hz: jint,
    channels: jint,
) {
    let Some(entry) = entry(handle) else {
        emit_error(handle, format!("unknown voice runtime handle: {handle}"));
        return;
    };
    if pcm16.is_null() || sample_rate_hz <= 0 || !(1..=u16::MAX as i32).contains(&channels) {
        emit_error(handle, "invalid PCM format");
        return;
    }
    let bytes = match env.convert_byte_array(&pcm16) {
        Ok(bytes) => bytes,
        Err(error) => {
            let _ = env.exception_clear();
            emit_error(handle, format!("read audio frame failed: {error}"));
            return;
        }
    };
    if bytes.len() % (2 * channels as usize) != 0 {
        emit_error(handle, "incomplete PCM16 frame");
        return;
    }
    let frame = AudioFrame::new(bytes, sample_rate_hz as u32, channels as u16);
    if let Err(error) = entry.runtime.on_audio_frame(&frame) {
        emit_error(handle, error.message());
    }
}

/// `nativeAsrSpeechStarted(long handle)`.
extern "system" fn voice_runtime_native_asr_speech_started(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    if let Some(entry) = entry(handle) {
        entry.runtime.on_asr_speech_started();
    } else {
        emit_error(handle, format!("unknown voice runtime handle: {handle}"));
    }
}

/// `nativeAsrFinal(long handle, String utteranceId, String text, String rejectionType)`.
extern "system" fn voice_runtime_native_asr_final(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    utterance_id: JString,
    text: JString,
    rejection_type: JString,
) {
    let Some(entry) = entry(handle) else {
        emit_error(handle, format!("unknown voice runtime handle: {handle}"));
        return;
    };
    let mut utterance_id = extract_jstring(&mut env, utterance_id);
    if utterance_id.trim().is_empty() {
        utterance_id = format!(
            "voice-utt-{}",
            NEXT_UTTERANCE.fetch_add(1, Ordering::SeqCst)
        );
    }
    let text = extract_jstring(&mut env, text);
    let rejection = match extract_jstring(&mut env, rejection_type)
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "reject" => Some(AsrRejection::Reject { confidence: None }),
        "multiturn" => Some(AsrRejection::MultiTurn { confidence: None }),
        _ => None,
    };
    let _guard = crate::TOKIO_RUNTIME.enter();
    if let Err(error) = entry.runtime.on_asr_final(AsrFinal {
        utterance_id,
        text,
        rejection,
    }) {
        emit_error(handle, error.message());
    }
}

/// `nativeVoiceState(long handle, String state)`.
extern "system" fn voice_runtime_native_voice_state(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    state: JString,
) {
    let Some(entry) = entry(handle) else {
        emit_error(handle, format!("unknown voice runtime handle: {handle}"));
        return;
    };
    let state = extract_jstring(&mut env, state);
    let state = match state.trim().to_ascii_lowercase().as_str() {
        "idle" => VoiceState::Idle,
        "listen" | "listening" => VoiceState::Listen,
        "interrupt" => VoiceState::Interrupt,
        "speak" | "speaking" => VoiceState::Speak,
        other => {
            log::warn!("[voice-runtime] unknown voice state: {other}");
            return;
        }
    };
    entry.runtime.on_voice_state(state);
}

/// `nativeState(long handle)`.
extern "system" fn voice_runtime_native_state(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    match entry(handle) {
        Some(entry) => {
            let state = entry.runtime.state();
            respond(&mut env, ok_response(json!({"state": state_name(state)})))
        }
        None => respond(
            &mut env,
            error_response(format!("unknown voice runtime handle: {handle}")),
        ),
    }
}

/// `nativeDestroy(long handle)`.
extern "system" fn voice_runtime_native_destroy(_env: JNIEnv, _class: JClass, handle: jlong) {
    entries()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(&handle);
}

/// Register `JniVoiceRuntime` natives — called from `JNI_OnLoad`.
/// 为启用 Duplex 的 JNI 档位注册语音接口，保留 JavaVM 供异步回调使用。
pub(super) fn register_voice_runtime_methods(env: &mut JNIEnv) {
    let Ok(vm) = env.get_java_vm() else {
        log::error!("cannot initialize JniVoiceRuntime without a JavaVM");
        return;
    };
    let Ok(class) = find_class(env, CLASS_PATH) else {
        log::error!("JniVoiceRuntime is missing");
        return;
    };
    let Ok(global) = env.new_global_ref(&class) else {
        let _ = env.exception_clear();
        log::error!("cannot retain JniVoiceRuntime");
        return;
    };
    let _ = VOICE_JAVA.set((vm, global));
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: voice_runtime_native_create as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStart"),
            sig: jni::strings::JNIString::from("(J)V"),
            fn_ptr: voice_runtime_native_start as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStop"),
            sig: jni::strings::JNIString::from("(J)V"),
            fn_ptr: voice_runtime_native_stop as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativePushAudio"),
            sig: jni::strings::JNIString::from("(J[BII)V"),
            fn_ptr: voice_runtime_native_push_audio as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeAsrSpeechStarted"),
            sig: jni::strings::JNIString::from("(J)V"),
            fn_ptr: voice_runtime_native_asr_speech_started as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeAsrFinal"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            ),
            fn_ptr: voice_runtime_native_asr_final as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeVoiceState"),
            sig: jni::strings::JNIString::from("(JLjava/lang/String;)V"),
            fn_ptr: voice_runtime_native_voice_state as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeState"),
            sig: jni::strings::JNIString::from("(J)Ljava/lang/String;"),
            fn_ptr: voice_runtime_native_state as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeDestroy"),
            sig: jni::strings::JNIString::from("(J)V"),
            fn_ptr: voice_runtime_native_destroy as *mut std::ffi::c_void,
        },
    ];
    env.register_native_methods(class, &methods)
        .unwrap_or_else(|error| {
            let _ = env.exception_clear();
            log::error!("Failed to register JniVoiceRuntime native methods: {error}")
        });
}
