//! 本地会话只持有尚未提交的输入。PCM、鉴权和宿主回调不进入会话历史。
use super::*;
use async_trait::async_trait;
use jni::objects::{JByteArray, JValue};
use openjiuwen_core::{
    duplexagent::{
        turns::{DuplexTurnContext, InputObserver, LocalInvocation, SingleAgentTurnExecutor},
        voice::{
            AudioSegment, AudioSegmentStore, CompactToolCallConfig, HttpAudioFcClient,
            HttpAudioFcConfig, InMemoryAudioSegmentStore, VoiceAgentTurnExecutor, VoiceToolResult,
            VoiceToolResultSummarizer, VoiceTurnListener,
        },
        SessionObserver,
    },
    models::{BaseMessage, ToolCall},
};

pub(super) struct Bindings {
    agent: Arc<DuplexReActAgent>,
    session_id: String,
    inputs: Mutex<HashMap<String, Arc<LocalInvocation>>>,
}

impl Bindings {
    pub(super) fn new(agent: Arc<DuplexReActAgent>, session_id: String) -> Self {
        Self {
            agent,
            session_id,
            inputs: Mutex::default(),
        }
    }

    pub(super) fn unbind(&self, id: &str) {
        let input = lock(&self.inputs).remove(id);
        drop(input);
    }

    pub(super) async fn evaluate(&self, input: Input) -> BridgeResult<Value> {
        let binding = lock(&self.inputs)
            .get(&input.input_id)
            .cloned()
            .filter(|b| b.input() == input)
            .ok_or("missing local input binding")?;
        encode(
            binding
                .evaluate()
                .await
                .map_err(|e| e.message().to_owned())?,
        )
    }

    pub(super) fn submit(&self, input: Input) -> BridgeResult<RequestReceipt> {
        let binding = {
            let mut pending = lock(&self.inputs);
            let current = pending
                .get(&input.input_id)
                .ok_or("missing local input binding")?;
            if current.input() != input {
                return Err("local input changed since binding".into());
            }
            pending
                .remove(&input.input_id)
                .ok_or("missing local input binding")?
        };
        binding.submit().map_err(|e| e.message().to_owned())
    }
}

pub(super) extern "system" fn history_store(
    mut env: JNIEnv,
    _: JClass,
    handle: JString,
    store: JObject,
    resolver: JObject,
) {
    guarded(&mut env, |env| {
        let id = extract_jstring(env, handle);
        let agent =
            crate::duplex_react_agent::get_duplex_react_agent(&id).ok_or("closed duplex agent")?;
        if store.is_null() {
            return Err("missing checkpointer".into());
        }
        let target = crate::jni_checkpointer::JniKvStoreCheckpointer::for_agent(env, &store)
            .map_err(|e| e.to_string())?;
        let texts = retain(env, resolver)?;
        if let Err(e) = agent.with_history_store(target, move |scope, user| {
            resolve_user_text(&texts, scope, user)
        }) {
            env.throw_new("java/lang/IllegalStateException", e.message())
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    });
}

fn resolve_user_text(texts: &JavaRef, scope: &Scope, user: &Message) -> PortResult<Option<String>> {
    let scope = serde_json::to_string(scope).map_err(|e| PortError::invalid(e.to_string()))?;
    let row = serde_json::to_string(user).map_err(|e| PortError::invalid(e.to_string()))?;
    java(|env, _| {
        let s = JObject::from(env.new_string(scope)?);
        let m = JObject::from(env.new_string(row)?);
        let result = env
            .call_method(
                texts.inner.as_obj(),
                "apply",
                "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
                &[JValue::Object(&s), JValue::Object(&m)],
            )?
            .l()?;
        if result.is_null() {
            return Ok(None);
        }
        let text: String = env.get_string(&JString::from(result))?.into();
        Ok(Some(text))
    })
    .map_err(PortError::invalid)
}

struct Callback {
    observer: Arc<JavaRef>,
    rejector: Option<Host>,
}

impl Callback {
    fn send(&self, event: Value) -> PortResult<Option<String>> {
        java(|env, _| {
            let arg = JObject::from(env.new_string(event.to_string())?);
            let value = env
                .call_method(
                    self.observer.inner.as_obj(),
                    "apply",
                    "(Ljava/lang/Object;)Ljava/lang/Object;",
                    &[JValue::Object(&arg)],
                )?
                .l()?;
            if value.is_null() {
                return Ok(None);
            }
            let reply: String = env.get_string(&JString::from(value))?.into();
            Ok(Some(reply))
        })
        .map_err(PortError::invalid)
    }
}

#[async_trait]
impl SessionObserver for Callback {
    fn on_sealed(&self, view: &View, cursor: u64, reason: &str, text: &str) -> PortResult<()> {
        let tools = view
            .environment
            .get("committedToolCount")
            .is_some_and(|n| n != "0");
        self.send(
            json!({"event":"seal", "source":view.source, "cursor":cursor,
            "reason":reason, "text":text, "hasTools":tools,
            "matcher":view.environment.get("committedMatcher")}),
        )
        .map(|_| ())
    }
}

impl InputObserver for Callback {
    fn rejection_matcher(&self) -> Option<&dyn Matcher> {
        self.rejector.as_ref().map(|host| host as &dyn Matcher)
    }

    fn match_tools(&self, batch: &[BaseMessage]) -> PortResult<Option<String>> {
        let results: Vec<_> = batch
            .iter()
            .map(|m| VoiceToolResult {
                call_id: m.tool_call_id.clone().unwrap_or_default(),
                name: m.name.clone().unwrap_or_default(),
                output: m.content_str(),
            })
            .collect();
        self.send(json!({"event":"batch", "results":results}))
    }
}

impl VoiceTurnListener for Callback {
    fn on_tool_call(&self, _id: &str, calls: &[ToolCall]) {
        let _ = self.send(json!({"event":"calls", "calls":calls}));
    }

    fn on_tool_result(&self, _id: &str, results: &[VoiceToolResult]) {
        let _ = self.send(json!({"event":"result", "results":results}));
    }
}

impl VoiceToolResultSummarizer for Callback {
    fn summarize(&self, results: &[VoiceToolResult]) -> Option<String> {
        self.send(json!({"event":"batch","results":results}))
            .ok()
            .flatten()
    }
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

fn audio_executor(
    agent: Arc<DuplexReActAgent>,
    key: &str,
    config: Value,
    pcm: Vec<u8>,
    callback: &Arc<Callback>,
) -> Result<VoiceAgentTurnExecutor, String> {
    let rate = config["sampleRateHz"].as_u64().unwrap_or(16000);
    let channels = config["channels"].as_u64().unwrap_or(1);
    let audio = AudioSegment::new(
        pcm,
        rate.try_into().map_err(|_| "Invalid sample rate")?,
        channels.try_into().map_err(|_| "Invalid channel count")?,
    );
    let store = Arc::new(InMemoryAudioSegmentStore::default());
    store.put(key, audio);
    let mut fc =
        HttpAudioFcClient::new(parse_fc_config(&config)?).map_err(|e| e.message().to_owned())?;
    if let Some(tool) = config.get("interruptibleTool").and_then(Value::as_str) {
        fc = fc.with_interruptible_tool(tool);
    }
    let limit = config["maxToolRounds"].as_u64().unwrap_or(3).max(1) as usize;
    Ok(
        VoiceAgentTurnExecutor::new(agent, Arc::new(fc), store, limit)
            .with_listener(callback.clone())
            .with_summarizer(callback.clone()),
    )
}

pub(super) extern "system" fn bind(
    mut env: JNIEnv,
    _: JClass,
    key: jlong,
    input: JString,
    message: JString,
    pcm: JByteArray,
    config: JString,
    observer: JObject,
    matcher: JObject,
) -> jstring {
    guarded(&mut env, |env| {
        let opened = get::<Opened>(key)?;
        let local = opened.local.as_ref().ok_or("expected local session")?;
        let id = extract_jstring(env, input);
        if id.trim().is_empty() {
            return Err("turn ID is required".into());
        }
        let mut data = params(env, message)?;
        if !data.is_object() {
            return Err("expected an input object".into());
        }
        let callback = Arc::new(Callback {
            observer: retain(env, observer)?,
            rejector: Host::optional(env, matcher)?,
        });
        let agent = local.agent.clone();
        let mut context = DuplexTurnContext::new(&id, &local.session_id, Value::Null)
            .with_observer(callback.clone());
        let binding = if pcm.is_null() {
            context.message = data;
            SingleAgentTurnExecutor::new(agent).bind(&opened.session, &context)
        } else {
            let options = params(env, config)?;
            let bytes = env.convert_byte_array(&pcm).map_err(|_| "invalid PCM")?;
            let utterance = data["utterance_id"]
                .as_str()
                .unwrap_or(&id)
                .trim()
                .to_owned();
            if utterance.is_empty() {
                return Err("utterance_id is required".into());
            }
            data["utterance_id"] = json!(utterance);
            data["transcript"] = data["query"].clone();
            context.message = data;
            audio_executor(agent, &utterance, options, bytes, &callback)?
                .bind(&opened.session, &context)
        }
        .map_err(|e| e.message().to_owned())?;
        let input = binding.input();
        let encoded = serde_json::to_string(&input).map_err(|e| e.to_string())?;
        let value = env.new_string(encoded).map_err(|e| e.to_string())?;
        lock(&local.inputs).insert(input.input_id, Arc::new(binding));
        Ok(value.into_raw())
    })
}
