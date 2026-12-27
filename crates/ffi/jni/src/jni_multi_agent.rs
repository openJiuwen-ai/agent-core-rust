//! JNI bridge for the core multi-agent team runtime (`JniMultiAgent`).
//!
//! Exposes the Rust `HierarchicalMsgbusTeam` + `SupervisorAgent` master/slave
//! team (and `HandoffTeam` for parity/testing) to Java. Spec parsing and the
//! team lifecycle mirror `crates/ffi/napi/src/napi_multi_agent.rs`, but
//! this module does not depend on the NAPI crate.
//!
//! JSON contract:
//! - team spec: `{"apiVersion":1,"kind":"hierarchical"|"handoff","card":{...},"config":{...}}`
//! - member spec: {"kind":"react"|"supervisor", ...}
//! - responses: `{"result_type":"ok"|"result"|"streamed"|"error", ...}`
//!
//! Team execution uses standalone sessions (`team.invoke(message, None)`), so
//! multi-turn continuation is driven by `message.conversation_id`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use futures::StreamExt;
use jni::objects::{JClass, JObject, JString};
use jni::sys::{jlong, jstring};
use jni::JNIEnv;
use serde_json::{json, Value};

use openjiuwen_core::agents::{AgentCard, BaseAgent, ReActAgent, ReActConfig};
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::models::{ModelClientConfig, ModelRequestConfig};
use openjiuwen_core::multi_agent::team_runtime::TeamRuntime;
use openjiuwen_core::multi_agent::teams::hierarchical_msgbus::p2p_ability_manager::DEFAULT_MAX_PARALLEL_SUB_AGENTS;
use openjiuwen_core::multi_agent::teams::hierarchical_msgbus::supervisor_agent::DEFAULT_MAX_ITERATIONS;
use openjiuwen_core::multi_agent::teams::{
    AgentRuntime, HandoffTeam, HandoffTeamConfig, HierarchicalMsgbusTeam, HierarchicalTeamConfig,
    SupervisorAgent,
};
use openjiuwen_core::multi_agent::{BaseTeam, TeamCard};
use openjiuwen_core::tools::ToolCard;

use crate::helpers::{extract_jstring, new_jstring};
use crate::jni_stream_callback::JniStreamCallback;
use crate::TOKIO_RUNTIME;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniMultiAgent";
const API_VERSION: i64 = 1;

const ERR_HANDLE: i32 = 120600;
const ERR_PAYLOAD: i32 = 120601;
const ERR_BUSY: i32 = 120602;
const ERR_CREATE: i32 = 120603;

type Provider = Arc<dyn Fn() -> Box<dyn BaseAgent> + Send + Sync>;

// ---------------------------------------------------------------------------
// Spec model
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Member {
    card: AgentCard,
    provider: Provider,
}

#[derive(Clone)]
enum KindConfig {
    Handoff(HandoffTeamConfig),
    Hierarchical(HierarchicalTeamConfig),
}

#[derive(Clone)]
struct TeamSpec {
    kind: KindConfig,
    card: TeamCard,
    members: Vec<Member>,
    agent_runtime: AgentRuntime,
}

enum LiveTeam {
    Handoff(HandoffTeam),
    Msgbus(HierarchicalMsgbusTeam),
}

impl LiveTeam {
    fn as_base(&self) -> &dyn BaseTeam {
        match self {
            Self::Handoff(team) => team,
            Self::Msgbus(team) => team,
        }
    }

    fn as_base_mut(&mut self) -> &mut dyn BaseTeam {
        match self {
            Self::Handoff(team) => team,
            Self::Msgbus(team) => team,
        }
    }

    fn runtime(&self) -> &Arc<TeamRuntime> {
        self.as_base().runtime()
    }

    fn into_boxed(self) -> Box<dyn BaseTeam> {
        match self {
            Self::Handoff(team) => Box::new(team),
            Self::Msgbus(team) => Box::new(team),
        }
    }
}

pub(crate) struct TeamEntry {
    spec: Mutex<TeamSpec>,
    live: tokio::sync::RwLock<LiveTeam>,
    /// Serializes invoke/stream on one handle. Invoke also holds `live`;
    /// mutation faces use `try_write` and report `ERR_BUSY`.
    execution: tokio::sync::Mutex<()>,
}

impl TeamEntry {
    /// Run one team turn through the live instance.
    ///
    /// The async team runtime (`jni_agent_team_runtime`) is the only external
    /// caller: it owns the ledger/events, this method owns the team lock.
    pub(crate) async fn invoke(&self, message: Value) -> Result<Value, BaseError> {
        let _execution = self.execution.lock().await;
        let mut live = self.live.write().await;
        live.as_base_mut().invoke(message, None).await
    }

    pub(crate) fn team_id(&self) -> String {
        self.spec
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .card
            .id()
            .to_string()
    }

    /// 当前团队使用的单智能体执行方式。
    fn agent_runtime(&self) -> AgentRuntime {
        self.spec
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .agent_runtime
    }

    /// Release the team runtime's per-session binding after a cancelled turn.
    ///
    /// `with_standalone_invoke_context`'s async cleanup is skipped when its
    /// future is dropped (cancel), so the async runtime calls this explicitly
    /// once the run future is gone.
    pub(crate) async fn cleanup_session(&self, session_id: &str) {
        let live = self.live.read().await;
        let runtime = live.runtime();
        runtime.unbind_team_session(session_id);
        runtime.cleanup_session(session_id).await;
    }

    /// Supervisor id used for role classification in executor events.
    ///
    /// Hierarchical teams carry the supervisor card in their config. Handoff
    /// teams have no supervisor: fall back to the first member (or the team
    /// card) so every end callback still maps to a stable role.
    pub(crate) fn supervisor_id(&self) -> String {
        let spec = self
            .spec
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match &spec.kind {
            KindConfig::Hierarchical(config) => config.supervisor_agent.id().to_string(),
            KindConfig::Handoff(_) => spec
                .members
                .first()
                .map(|member| member.card.id().to_string())
                .unwrap_or_else(|| spec.card.id().to_string()),
        }
    }
}

lazy_static::lazy_static! {
    static ref TEAM_REGISTRY: Mutex<HashMap<u64, Arc<TeamEntry>>> = Mutex::new(HashMap::new());
}

static NEXT_TEAM_ID: AtomicU64 = AtomicU64::new(1);

pub(crate) fn get_entry(handle: u64) -> Option<Arc<TeamEntry>> {
    TEAM_REGISTRY
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&handle)
        .cloned()
}

fn handle_from(raw: jlong) -> Option<u64> {
    if raw <= 0 {
        None
    } else {
        Some(raw as u64)
    }
}

// ---------------------------------------------------------------------------
// Parsing / construction
// ---------------------------------------------------------------------------

fn check_api_version(value: &Value) -> Result<(), String> {
    match value.get("apiVersion") {
        None | Some(Value::Null) => Ok(()),
        Some(version) if version.as_i64() == Some(API_VERSION) => Ok(()),
        Some(version) => Err(format!("unsupported apiVersion: {version}")),
    }
}

fn parse_team_spec(raw: &str) -> Result<TeamSpec, String> {
    let value: Value =
        serde_json::from_str(raw).map_err(|e| format!("specJson is not valid JSON: {e}"))?;
    check_api_version(&value)?;
    let kind = value
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| "`kind` is required".to_string())?;
    let card_value = value
        .get("card")
        .ok_or_else(|| "`card` is required".to_string())?;
    let card: TeamCard = serde_json::from_value(card_value.clone())
        .map_err(|e| format!("`card` is invalid (needs id/name/description): {e}"))?;
    let agent_runtime = match value
        .get("agentRuntime")
        .or_else(|| value.get("agent_runtime"))
    {
        Some(raw) => serde_json::from_value::<AgentRuntime>(raw.clone())
            .map_err(|e| format!("`agentRuntime` is invalid: {e}"))?,
        None => AgentRuntime::React,
    };
    let config_value = value.get("config");

    let kind_config = match kind {
        "hierarchical" => {
            let config = config_value.ok_or_else(|| {
                "kind `hierarchical` requires `config.supervisor_agent`".to_string()
            })?;
            if config.get("supervisor_agent").is_none() {
                return Err("kind `hierarchical` requires `config.supervisor_agent`".to_string());
            }
            let mut config: HierarchicalTeamConfig = serde_json::from_value(config.clone())
                .map_err(|e| format!("`config` is invalid: {e}"))?;
            // The top-level `agentRuntime` is the authoritative switch; mirror
            // it into the core config so `HierarchicalTeam::agent_runtime()`
            // and future provider selection see one value.
            config.agent_runtime = agent_runtime;
            KindConfig::Hierarchical(config)
        }
        "handoff" => KindConfig::Handoff(match config_value {
            Some(config) => serde_json::from_value(config.clone())
                .map_err(|e| format!("handoff `config` is invalid: {e}"))?,
            None => HandoffTeamConfig::default(),
        }),
        "hierarchical_tools" => {
            return Err("kind `hierarchical_tools` is not supported by the JNI bridge".to_string())
        }
        other => {
            return Err(format!(
                "unknown kind `{other}` (expected `hierarchical` | `handoff`)"
            ))
        }
    };

    Ok(TeamSpec {
        kind: kind_config,
        card,
        members: Vec::new(),
        agent_runtime,
    })
}

async fn parse_member_spec(raw: &str) -> Result<Member, String> {
    let value: Value =
        serde_json::from_str(raw).map_err(|e| format!("memberJson is not valid JSON: {e}"))?;
    check_api_version(&value)?;
    let kind = value
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| "`kind` is required".to_string())?;
    let card_value = value
        .get("card")
        .ok_or_else(|| "`card` is required".to_string())?;
    let card: AgentCard = serde_json::from_value(card_value.clone())
        .map_err(|e| format!("`card` is invalid (needs id/name/description): {e}"))?;

    match kind {
        "react" => {
            let config: Option<ReActConfig> = match value.get("config") {
                Some(config) => Some(
                    serde_json::from_value(config.clone())
                        .map_err(|e| format!("`config` is not a ReActConfig: {e}"))?,
                ),
                None => None,
            };
            let tool_cards: Vec<ToolCard> = match value.get("toolCards") {
                Some(cards) => serde_json::from_value(cards.clone())
                    .map_err(|e| format!("`toolCards` is not a list of ToolCard: {e}"))?,
                None => Vec::new(),
            };
            let provider_card = card.clone();
            let provider: Provider = Arc::new(move || {
                let mut agent = ReActAgent::new(provider_card.clone());
                if let Some(config) = &config {
                    agent.configure(config.clone());
                }
                for tool_card in &tool_cards {
                    agent.ability_manager_mut().add(tool_card.clone());
                }
                Box::new(agent)
            });
            Ok(Member { card, provider })
        }
        "supervisor" => {
            let fields = parse_supervisor_fields(&value, "supervisor")?;
            let (card, provider) = SupervisorAgent::create(
                fields.agents,
                fields.model.model_client,
                fields.model.model_request,
                card,
                &fields.model.system_prompt,
                fields.model.max_iterations,
                fields.max_parallel_sub_agents,
            )
            .map_err(|e| format!("supervisor provider could not be built: {}", e.message()))?;
            Ok(Member { card, provider })
        }
        other => Err(format!(
            "unknown member kind `{other}` (expected `react` | `supervisor`)"
        )),
    }
}

struct ModelFields {
    model_client: ModelClientConfig,
    model_request: ModelRequestConfig,
    system_prompt: String,
    max_iterations: u32,
}

fn parse_model_fields(value: &Value, kind: &str) -> Result<ModelFields, String> {
    let model_client: ModelClientConfig = serde_json::from_value(
        value
            .get("modelClient")
            .ok_or_else(|| format!("`modelClient` is required for kind `{kind}`"))?
            .clone(),
    )
    .map_err(|e| format!("`modelClient` is invalid: {e}"))?;
    let model_request: ModelRequestConfig = serde_json::from_value(
        value
            .get("modelRequest")
            .ok_or_else(|| format!("`modelRequest` is required for kind `{kind}`"))?
            .clone(),
    )
    .map_err(|e| format!("`modelRequest` is invalid: {e}"))?;
    let system_prompt = value
        .get("systemPrompt")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let max_iterations = value
        .get("maxIterations")
        .and_then(Value::as_u64)
        .map(|n| n as u32)
        .unwrap_or(DEFAULT_MAX_ITERATIONS);
    Ok(ModelFields {
        model_client,
        model_request,
        system_prompt,
        max_iterations,
    })
}

struct SupervisorFields {
    agents: Vec<AgentCard>,
    model: ModelFields,
    max_parallel_sub_agents: usize,
}

fn parse_supervisor_fields(value: &Value, kind: &str) -> Result<SupervisorFields, String> {
    let agents: Vec<AgentCard> = serde_json::from_value(
        value
            .get("agents")
            .ok_or_else(|| format!("`agents` is required for kind `{kind}`"))?
            .clone(),
    )
    .map_err(|e| format!("`agents` must be a list of agent cards: {e}"))?;
    let model = parse_model_fields(value, kind)?;
    let max_parallel_sub_agents = value
        .get("maxParallelSubAgents")
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .unwrap_or(DEFAULT_MAX_PARALLEL_SUB_AGENTS);
    Ok(SupervisorFields {
        agents,
        model,
        max_parallel_sub_agents,
    })
}

fn build_team(spec: &TeamSpec) -> LiveTeam {
    match &spec.kind {
        KindConfig::Handoff(config) => {
            LiveTeam::Handoff(HandoffTeam::new(spec.card.clone(), Some(config.clone())))
        }
        KindConfig::Hierarchical(config) => LiveTeam::Msgbus(HierarchicalMsgbusTeam::new(
            spec.card.clone(),
            config.clone(),
        )),
    }
}

async fn add_member(team: &mut LiveTeam, member: &Member) -> Result<(), BaseError> {
    match team {
        // HandoffTeam's `add_agent` is inherent: it also stores the provider for
        // `run_chain`/`_ensure_internal_agents`.
        LiveTeam::Handoff(team) => {
            team.add_agent(member.card.clone(), member.provider.clone())
                .await
        }
        // HierarchicalMsgbusTeam overrides the trait's two-arg `add_agent`.
        LiveTeam::Msgbus(team) => {
            BaseTeam::add_agent(team, member.card.clone(), member.provider.clone()).await
        }
    }
}

async fn materialize(spec: &TeamSpec) -> Result<LiveTeam, BaseError> {
    let mut team = build_team(spec);
    for member in &spec.members {
        add_member(&mut team, member).await?;
    }
    Ok(team)
}

// ---------------------------------------------------------------------------
// JSON envelopes
// ---------------------------------------------------------------------------

fn respond(env: &mut JNIEnv, value: Value) -> jstring {
    let text = serde_json::to_string(&value).unwrap_or_else(|_| {
        "{\"result_type\":\"error\",\"code\":120601,\"message\":\"serialize failed\"}".to_string()
    });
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
    map.insert("result_type".to_string(), json!("ok"));
    Value::Object(map)
}

fn error_response(code: i32, message: impl Into<String>) -> Value {
    json!({
        "result_type": "error",
        "code": code,
        "message": message.into(),
    })
}

fn base_error_response(error: &BaseError) -> Value {
    let mut dict = error.to_dict();
    if let Some(map) = dict.as_object_mut() {
        map.insert("result_type".to_string(), json!("error"));
    }
    dict
}

fn handle_error() -> Value {
    error_response(ERR_HANDLE, "unknown or destroyed team handle")
}

// ---------------------------------------------------------------------------
// Native methods
// ---------------------------------------------------------------------------

/// `nativeApiVersion() -> String`
#[no_mangle]
pub extern "system" fn multi_agent_native_api_version(mut env: JNIEnv, _class: JClass) -> jstring {
    respond(
        &mut env,
        json!({"result_type": "ok", "apiVersion": API_VERSION}),
    )
}

/// `nativeAgentRuntime(long handle) -> String`
#[no_mangle]
pub extern "system" fn multi_agent_native_agent_runtime(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    let Some(handle) = handle_from(handle) else {
        return respond(&mut env, handle_error());
    };
    let Some(entry) = get_entry(handle) else {
        return respond(&mut env, handle_error());
    };
    respond(
        &mut env,
        ok_response(json!({ "agentRuntime": entry.agent_runtime().as_str() })),
    )
}

/// `nativeCreate(String specJson) -> String`
#[no_mangle]
pub extern "system" fn multi_agent_native_create(
    mut env: JNIEnv,
    _class: JClass,
    spec_json: JString,
) -> jstring {
    let raw = extract_jstring(&mut env, spec_json);
    let spec = match parse_team_spec(&raw) {
        Ok(spec) => spec,
        Err(message) => return respond(&mut env, error_response(ERR_CREATE, message)),
    };
    let handle = NEXT_TEAM_ID.fetch_add(1, Ordering::SeqCst);
    let entry = Arc::new(TeamEntry {
        spec: Mutex::new(spec.clone()),
        live: tokio::sync::RwLock::new(build_team(&spec)),
        execution: tokio::sync::Mutex::new(()),
    });
    TEAM_REGISTRY
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(handle, entry);
    respond(&mut env, ok_response(json!({ "handle": handle })))
}

/// `nativeAddAgent(long handle, String memberJson) -> String`
#[no_mangle]
pub extern "system" fn multi_agent_native_add_agent(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    member_json: JString,
) -> jstring {
    let Some(handle) = handle_from(handle) else {
        return respond(&mut env, handle_error());
    };
    let Some(entry) = get_entry(handle) else {
        return respond(&mut env, handle_error());
    };
    let raw = extract_jstring(&mut env, member_json);
    let member = match TOKIO_RUNTIME.block_on(parse_member_spec(&raw)) {
        Ok(member) => member,
        Err(message) => return respond(&mut env, error_response(ERR_PAYLOAD, message)),
    };

    let result = {
        let Ok(mut live) = entry.live.try_write() else {
            return respond(
                &mut env,
                error_response(ERR_BUSY, "team is executing; retry addAgent later"),
            );
        };
        TOKIO_RUNTIME.block_on(add_member(&mut live, &member))
    };

    match result {
        Ok(()) => {
            {
                let mut spec = entry
                    .spec
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if !spec
                    .card
                    .agent_cards
                    .iter()
                    .any(|card| card.id() == member.card.id())
                {
                    spec.card.agent_cards.push(member.card.clone());
                }
                spec.members.push(member);
            }
            respond(&mut env, ok_response(json!({})))
        }
        Err(error) => respond(&mut env, base_error_response(&error)),
    }
}

/// `nativeInvoke(long handle, String messageJson) -> String`
#[no_mangle]
pub extern "system" fn multi_agent_native_invoke(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    message_json: JString,
) -> jstring {
    let Some(handle) = handle_from(handle) else {
        return respond(&mut env, handle_error());
    };
    let Some(entry) = get_entry(handle) else {
        return respond(&mut env, handle_error());
    };
    let raw = extract_jstring(&mut env, message_json);
    let message: Value = match serde_json::from_str(&raw) {
        Ok(message) => message,
        Err(error) => {
            return respond(
                &mut env,
                error_response(ERR_PAYLOAD, format!("messageJson is invalid: {error}")),
            )
        }
    };

    let result = TOKIO_RUNTIME.block_on(async {
        let _execution = entry.execution.lock().await;
        let mut live = entry.live.write().await;
        live.as_base_mut().invoke(message, None).await
    });

    match result {
        Ok(value) => respond(&mut env, json!({"result_type": "result", "result": value})),
        Err(error) => respond(&mut env, base_error_response(&error)),
    }
}

/// `nativeStream(long handle, String messageJson, JniStreamCallback cb) -> String`
#[no_mangle]
pub extern "system" fn multi_agent_native_stream(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    message_json: JString,
    callback: JObject,
) -> jstring {
    let Some(handle) = handle_from(handle) else {
        return respond(&mut env, handle_error());
    };
    let Some(entry) = get_entry(handle) else {
        return respond(&mut env, handle_error());
    };
    let raw = extract_jstring(&mut env, message_json);
    let message: Value = match serde_json::from_str(&raw) {
        Ok(message) => message,
        Err(error) => {
            return respond(
                &mut env,
                error_response(ERR_PAYLOAD, format!("messageJson is invalid: {error}")),
            )
        }
    };
    if callback.is_null() {
        return respond(
            &mut env,
            error_response(ERR_PAYLOAD, "JniStreamCallback is required"),
        );
    }
    let callback_ref = match env.new_global_ref(&callback) {
        Ok(callback_ref) => callback_ref,
        Err(error) => {
            return respond(
                &mut env,
                error_response(
                    ERR_PAYLOAD,
                    format!("failed to hold stream callback: {error}"),
                ),
            )
        }
    };
    let stream_callback = JniStreamCallback::new(callback_ref);

    let spec = entry
        .spec
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();

    let result = TOKIO_RUNTIME.block_on(async {
        let _execution = entry.execution.lock().await;
        let team = match materialize(&spec).await {
            Ok(team) => team,
            Err(error) => {
                let payload =
                    serde_json::to_string(&error.to_dict()).unwrap_or_else(|_| "{}".to_string());
                let _ = stream_callback.send_event("stream_error", &payload);
                let _ = stream_callback.send_event("stream_end", "{}");
                return Err(error);
            }
        };

        let mut frames = team.into_boxed().stream(message, None);
        while let Some(frame) = frames.next().await {
            let frame_type = frame
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let payload = frame
                .get("payload")
                .map(|value| value.to_string())
                .unwrap_or_else(|| "{}".to_string());
            if let Err(error) = stream_callback.send_event(&frame_type, &payload) {
                log::warn!("multi-agent stream callback failed: {}", error.message());
            }
        }
        let _ = stream_callback.send_event("stream_end", "{}");

        // The stream rebuilt a temporary team, so the global agent registry now
        // points at its providers. Restore the live team's registrations.
        let live = entry.live.read().await;
        for member in &spec.members {
            let _ = live
                .runtime()
                .register_agent(member.card.clone(), member.provider.clone())
                .await;
        }
        Ok(())
    });

    match result {
        Ok(()) => respond(&mut env, json!({"result_type": "streamed"})),
        Err(error) => respond(&mut env, base_error_response(&error)),
    }
}

/// `nativeListAgents(long handle) -> String`
#[no_mangle]
pub extern "system" fn multi_agent_native_list_agents(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    let Some(handle) = handle_from(handle) else {
        return respond(&mut env, handle_error());
    };
    let Some(entry) = get_entry(handle) else {
        return respond(&mut env, handle_error());
    };
    let spec = entry
        .spec
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let agents: Vec<String> = spec
        .members
        .iter()
        .map(|member| member.card.id().to_string())
        .collect();
    respond(&mut env, ok_response(json!({ "agents": agents })))
}

/// `nativeGetCard(long handle) -> String`
#[no_mangle]
pub extern "system" fn multi_agent_native_get_card(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    let Some(handle) = handle_from(handle) else {
        return respond(&mut env, handle_error());
    };
    let Some(entry) = get_entry(handle) else {
        return respond(&mut env, handle_error());
    };
    let spec = entry
        .spec
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let card = serde_json::to_value(&spec.card).unwrap_or(Value::Null);
    respond(&mut env, ok_response(json!({ "card": card })))
}

/// `nativeDestroy(long handle) -> String`
#[no_mangle]
pub extern "system" fn multi_agent_native_destroy(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    let Some(handle) = handle_from(handle) else {
        return respond(&mut env, ok_response(json!({"removed": false})));
    };
    let removed = TEAM_REGISTRY
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(&handle)
        .is_some();
    respond(&mut env, ok_response(json!({ "removed": removed })))
}

// ---------------------------------------------------------------------------
// Registration
// ---------------------------------------------------------------------------

/// Register `JniMultiAgent` natives — called from `JNI_OnLoad`.
pub fn register_multi_agent_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeApiVersion"),
            sig: jni::strings::JNIString::from("()Ljava/lang/String;"),
            fn_ptr: multi_agent_native_api_version as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: multi_agent_native_create as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeAgentRuntime"),
            sig: jni::strings::JNIString::from("(J)Ljava/lang/String;"),
            fn_ptr: multi_agent_native_agent_runtime as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeAddAgent"),
            sig: jni::strings::JNIString::from("(JLjava/lang/String;)Ljava/lang/String;"),
            fn_ptr: multi_agent_native_add_agent as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeInvoke"),
            sig: jni::strings::JNIString::from("(JLjava/lang/String;)Ljava/lang/String;"),
            fn_ptr: multi_agent_native_invoke as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeStream"),
            sig: jni::strings::JNIString::from(
                "(JLjava/lang/String;Lcom/openjiuwen/jni/JniStreamCallback;)Ljava/lang/String;",
            ),
            fn_ptr: multi_agent_native_stream as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeListAgents"),
            sig: jni::strings::JNIString::from("(J)Ljava/lang/String;"),
            fn_ptr: multi_agent_native_list_agents as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGetCard"),
            sig: jni::strings::JNIString::from("(J)Ljava/lang/String;"),
            fn_ptr: multi_agent_native_get_card as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeDestroy"),
            sig: jni::strings::JNIString::from("(J)Ljava/lang/String;"),
            fn_ptr: multi_agent_native_destroy as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|error| {
            log::error!("Failed to register JniMultiAgent native methods: {}", error)
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use openjiuwen_core::agents::AbilityManager;

    fn react_member_json(tool_names: &[&str]) -> String {
        let tool_cards: Vec<Value> = tool_names
            .iter()
            .map(|name| {
                json!({
                    "id": name,
                    "name": name,
                    "description": format!("{name} tool"),
                    "input_params": {"type": "object", "properties": {}}
                })
            })
            .collect();
        json!({
            "apiVersion": 1,
            "kind": "react",
            "card": {"id": "worker", "name": "worker", "description": "worker"},
            "toolCards": tool_cards
        })
        .to_string()
    }

    #[test]
    fn hierarchical_team_requires_supervisor() {
        let error = match parse_team_spec(
            r#"{"kind":"hierarchical","card":{"id":"t","name":"t","description":"t"},"config":{}}"#,
        ) {
            Ok(_) => panic!("missing supervisor must fail"),
            Err(error) => error,
        };
        assert!(error.contains("supervisor_agent"));
    }

    #[test]
    fn hierarchical_tools_is_rejected() {
        let error = match parse_team_spec(
            r#"{"kind":"hierarchical_tools","card":{"id":"t","name":"t","description":"t"},"config":{}}"#,
        ) {
            Ok(_) => panic!("hierarchical_tools is not exposed"),
            Err(error) => error,
        };
        assert!(error.contains("not supported"));
    }

    #[test]
    fn handoff_team_config_is_optional() {
        let spec =
            parse_team_spec(r#"{"kind":"handoff","card":{"id":"t","name":"t","description":"t"}}"#)
                .expect("handoff spec");
        assert!(matches!(spec.kind, KindConfig::Handoff(_)));
    }

    #[tokio::test]
    async fn react_tool_cards_are_added_to_the_ability_manager() {
        let member = parse_member_spec(&react_member_json(&["carStatus", "carControl"]))
            .await
            .expect("react member");
        let agent = (member.provider)();
        let names: Vec<String> = agent
            .ability_manager()
            .list_tool_info()
            .into_iter()
            .map(|info| info.name)
            .collect();
        assert!(names.contains(&"carStatus".to_string()));
        assert!(names.contains(&"carControl".to_string()));
    }

    #[tokio::test]
    async fn supervisor_member_requires_model_config() {
        let error = match parse_member_spec(
            r#"{"kind":"supervisor","card":{"id":"s","name":"s","description":"s"},"agents":[]}"#,
        )
        .await
        {
            Ok(_) => panic!("missing model config must fail"),
            Err(error) => error,
        };
        assert!(error.contains("modelClient"));
    }

    #[test]
    fn unsupported_api_version_is_rejected() {
        let error = match parse_team_spec(
            r#"{"apiVersion":2,"kind":"handoff","card":{"id":"t","name":"t","description":"t"}}"#,
        ) {
            Ok(_) => panic!("api version 2 must fail"),
            Err(error) => error,
        };
        assert!(error.contains("unsupported apiVersion"));
    }

    #[test]
    fn agent_runtime_defaults_to_react() {
        let spec = parse_team_spec(
            r#"{"kind":"hierarchical","card":{"id":"t","name":"t","description":"t"},"config":{"supervisor_agent":{"id":"s","name":"s","description":"s"}}}"#,
        )
        .expect("hierarchical spec");
        assert_eq!(spec.agent_runtime, AgentRuntime::React);
        match &spec.kind {
            KindConfig::Hierarchical(config) => {
                assert_eq!(config.agent_runtime, AgentRuntime::React)
            }
            _ => panic!("expected hierarchical"),
        }
    }

    #[test]
    fn removed_team_runtime_is_rejected_instead_of_falling_back() {
        let error = parse_team_spec(
            r#"{"kind":"hierarchical","agentRuntime":"duplex","card":{"id":"t","name":"t","description":"t"}}"#,
        )
        .err()
        .expect("removed runtime should be rejected");
        assert!(error.contains("agentRuntime"));
    }
    #[test]
    fn unsupported_agent_runtime_is_rejected() {
        let error = match parse_team_spec(
            r#"{"kind":"hierarchical","agentRuntime":"grpc","card":{"id":"t","name":"t","description":"t"},"config":{"supervisor_agent":{"id":"s","name":"s","description":"s"}}}"#,
        ) {
            Ok(_) => panic!("unsupported runtime must fail"),
            Err(error) => error,
        };
        assert!(error.contains("agentRuntime"));
    }
}
