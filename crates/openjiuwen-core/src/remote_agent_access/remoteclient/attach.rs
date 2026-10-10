//! Unified remote A2A agent attach/detach entry — the `openjiuwen-core` side of
//! the SoftBus-discovery + HTTP-A2A solution (方案一 §4.3 items 1–2, minimal
//! cut). No Java gold: this module is new for the HarmonyOS SA flow. The capi
//! crate wraps these entry points as a thin C ABI; every parameter (endpoint,
//! TLS, auth, device id) arrives via [`RemoteA2aAttachConfig`], so this module
//! stays free of any SoftBus types.
//!
//! [`attach_remote_a2a_agent`] flow: proactively fetch the remote Agent Card
//! from the Well-Known URI ([`fetch_well_known_agent_card_with_tls`]) → build a
//! [`RemoteAgentDescriptor`] from the card → build the A2A client through
//! [`RemoteClientFactory::create`] (the bundled A2A provider path documented in
//! `jiuwen_a2a_remote_client_provider.rs`) → wrap it in a
//! [`StreamingRemoteAgent`] facade → [`register_remote_agent`]. Card fetched +
//! registered is the READY gate — no extra probing in this minimal cut.
//!
//! Dedup/update: a process-wide `device_id → agent_id` map (same
//! `OnceLock<Mutex<..>>` style as [`super::remote_agent_registry`]) lets a
//! repeated SoftBus rediscovery re-attach in place: the previous registration
//! is unregistered and stopped, and the rebuilt agent is registered under the
//! card-derived id. When the new card's identity changed, the new id wins and
//! the map is updated.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::a2a::client::discovery::card::well_known_agent_card_resolver::fetch_well_known_agent_card_with_tls;
use crate::a2a::url_utils::normalize_json_rpc_url;
use crate::common::exception::{build_error, BaseError, StatusCode};

use super::{
    get_remote_agent, register_remote_agent, unregister_remote_agent, A2aCapableRemoteAgent,
    ProtocolEnum, RemoteAgent, RemoteAgentDescriptor, RemoteClientFactory, StreamingRemoteAgent,
};

/// `kwargs` key carrying the fetched remote Agent Card JSON on the descriptor
/// (cached for later card → Ability/Tool adaptation). Distinct from `"card"`,
/// which [`super::A2aRemoteClient`] reads as the *local* client card.
pub const REMOTE_CARD_KWARGS_KEY: &str = "remote_agent_card";

/// Configuration for attaching a remote A2A agent discovered out-of-band
/// (SoftBus `OnDeviceFound` → SA resolves the endpoint → capi → here).
///
/// Wire keys are snake_case; `verify_ssl` / `ssl_cert` / `auth_headers` mirror
/// [`super::RemoteClientConfig`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteA2aAttachConfig {
    /// Remote A2A HTTP base address (e.g. `http://<ip>:<port>`). A full
    /// `/a2a/jsonrpc` url is accepted too — it is normalized.
    pub endpoint: String,
    /// Well-known card path relative to `endpoint`; `None`/blank falls back to
    /// `/.well-known/agent-card.json` at fetch time.
    #[serde(default)]
    pub card_path: Option<String>,
    /// SoftBus device identity used for dedup/update; `None` disables dedup.
    #[serde(default)]
    pub device_id: Option<String>,
    /// Explicit agent id; `None`/blank derives it from the fetched card's
    /// `name`, then from `device_id`.
    #[serde(default)]
    pub agent_id: Option<String>,
    /// Auth headers for the card fetch and every outbound A2A request — a JSON
    /// object of header → value, aligned with the well-known resolver builder's
    /// `auth_headers`.
    #[serde(default)]
    pub auth_headers: Option<Value>,
    /// Verify the remote certificate chain (default `true`, mirrors
    /// [`super::RemoteClientConfig::verify_ssl`]).
    #[serde(default = "default_verify_ssl")]
    pub verify_ssl: bool,
    /// Filesystem path to a PEM CA bundle (mirrors
    /// [`super::RemoteClientConfig::ssl_cert`]).
    #[serde(default)]
    pub ssl_cert: Option<String>,
    /// Card fetch timeout in seconds; `None`/`0` selects the resolver default.
    #[serde(default)]
    pub fetch_timeout_secs: Option<u64>,
}

fn default_verify_ssl() -> bool {
    true
}

impl Default for RemoteA2aAttachConfig {
    fn default() -> Self {
        Self {
            endpoint: String::new(),
            card_path: None,
            device_id: None,
            agent_id: None,
            auth_headers: None,
            verify_ssl: default_verify_ssl(),
            ssl_cert: None,
            fetch_timeout_secs: None,
        }
    }
}

impl RemoteA2aAttachConfig {
    /// Config for `endpoint` with every other field at its documented default.
    pub fn new(endpoint: impl Into<String>) -> Self {
        Self {
            endpoint: endpoint.into(),
            ..Self::default()
        }
    }
}

/// Attach bookkeeping: SoftBus `device_id → agent_id` plus the set of agent ids
/// registered through this module (the process-wide registry also holds
/// JNI-mirrored agents, which are not tracked here).
#[derive(Default)]
struct AttachState {
    device_agents: HashMap<String, String>,
    attached: HashSet<String>,
    /// agent_id → fetched Agent Card JSON (线 C: the exposure path re-reads the
    /// cached card to build local ability metadata without a network round-trip).
    cards: HashMap<String, Value>,
}

fn attach_state() -> &'static Mutex<AttachState> {
    static STATE: OnceLock<Mutex<AttachState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(AttachState::default()))
}

/// 线 C lifecycle hook for remote-ability exposure bookkeeping. The exposure
/// registry lives in `duplexagent` (the one-way dependency rule forbids
/// `remote_agent_access` from naming it); the host installs this hook and
/// attach/detach drive it. Mirrors [`set_final_output_flush_hook`] (process-wide,
/// idempotent; first installation wins).
#[async_trait::async_trait]
pub trait RemoteAbilityLifecycle: Send + Sync {
    /// Cascade-remove every exposure of `agent_id` (detach path) — best-effort
    /// per local agent.
    async fn on_remote_detached(&self, agent_id: &str);

    /// Refresh exposures after an in-place update: `old_agent_id` is the
    /// previously registered id (`Some` only on the dedup/update branch), the
    /// new card may carry a changed identity (`new_agent_id` wins).
    async fn on_remote_updated(
        &self,
        old_agent_id: Option<&str>,
        new_agent_id: &str,
        card: &Value,
    );
}

static REMOTE_ABILITY_LIFECYCLE_HOOK: OnceLock<Arc<dyn RemoteAbilityLifecycle>> = OnceLock::new();

/// Install the remote-ability lifecycle hook (idempotent; first installation
/// wins — mirrors [`set_final_output_flush_hook`]).
pub fn set_remote_ability_lifecycle_hook(hook: Arc<dyn RemoteAbilityLifecycle>) {
    let _ = REMOTE_ABILITY_LIFECYCLE_HOOK.set(hook);
}

/// The Agent Card JSON cached at attach time, for the 线 C exposure path.
pub fn attached_remote_card(agent_id: &str) -> Option<Value> {
    let key = agent_id.trim();
    if key.is_empty() {
        return None;
    }
    attach_state()
        .lock()
        .ok()
        .and_then(|state| state.cards.get(key).cloned())
}

/// Test-only seed for the card cache (the exposure tests attach no network).
#[cfg(test)]
pub(crate) fn seed_attached_card_for_test(agent_id: &str, card: Value) {
    if let Ok(mut state) = attach_state().lock() {
        state.attached.insert(agent_id.to_string());
        state.cards.insert(agent_id.to_string(), card);
    }
}

/// Attach a remote A2A agent: fetch its Agent Card, build the client, and
/// register the facade in the process-wide remote-agent registry. Returns the
/// resolved agent id.
///
/// Failure classes carry the endpoint: a fetch failure is
/// [`StatusCode::SysOperationError`] (network/transport), a malformed or
/// unusable card is [`StatusCode::SysOperationCardParamError`]
/// (parse/validation). When `device_id` re-attaches, the previous registration
/// is swapped out only after the new client built successfully, so a failed
/// update keeps the old agent registered.
pub async fn attach_remote_a2a_agent(config: RemoteA2aAttachConfig) -> Result<String, BaseError> {
    let endpoint = config.endpoint.trim().to_string();
    if endpoint.is_empty() {
        return Err(build_error(
            StatusCode::ParamError,
            "remote a2a attach: endpoint is required",
        ));
    }

    let body = fetch_well_known_agent_card_with_tls(
        &endpoint,
        config.card_path.as_deref(),
        config.auth_headers.as_ref(),
        config.fetch_timeout_secs.unwrap_or(0),
        config.verify_ssl,
        config.ssl_cert.as_deref(),
    )
    .await
    .map_err(|e| {
        build_error(
            StatusCode::SysOperationError,
            format!(
                "remote a2a attach: agent card fetch failed, endpoint={endpoint}, error={}",
                e.message()
            ),
        )
    })?;
    let card: Value = serde_json::from_str(&body).map_err(|e| {
        build_error(
            StatusCode::SysOperationCardParamError,
            format!("remote a2a attach: invalid agent card, endpoint={endpoint}, error={e}"),
        )
    })?;
    if !card.is_object() {
        return Err(build_error(
            StatusCode::SysOperationCardParamError,
            format!("remote a2a attach: agent card is not a JSON object, endpoint={endpoint}"),
        ));
    }

    let agent_id = resolve_agent_id(&config, &card)?;

    let previous_agent_id = device_key(&config).and_then(|device_id| {
        attach_state()
            .lock()
            .ok()
            .and_then(|state| state.device_agents.get(device_id).cloned())
    });

    // The descriptor does not model TLS/auth, so this is
    // `RemoteAgent::build_client`'s body with the attach config's verify_ssl /
    // ssl_cert / auth_headers overlaid onto the derived client config.
    let descriptor = build_remote_agent_descriptor(&config, &card, &agent_id);
    let agent_name = card_str(&card, "name").unwrap_or(&agent_id).to_string();
    let mut remote_agent = RemoteAgent::new(descriptor);
    let mut client_config = remote_agent.descriptor.to_client_config(&agent_name);
    client_config.auth_headers = auth_headers_map(config.auth_headers.as_ref());
    client_config.verify_ssl = config.verify_ssl;
    client_config.ssl_cert = config.ssl_cert.clone();
    let client = RemoteClientFactory::create(client_config)?;
    remote_agent.client = Some(client.clone());

    if let Some(old_id) = previous_agent_id.as_deref() {
        if let Some(old) = get_remote_agent(old_id) {
            // Best-effort stop, mirrors `StreamingRemoteAgent::stop` semantics.
            let _ = old.stop().await;
        }
        unregister_remote_agent(old_id);
    }
    let facade: Arc<dyn A2aCapableRemoteAgent> = Arc::new(StreamingRemoteAgent::new(
        agent_id.clone(),
        card_streaming_enabled(&card),
        client,
    ));
    register_remote_agent(&agent_id, facade);
    if let Ok(mut state) = attach_state().lock() {
        if let Some(old_id) = previous_agent_id.as_deref() {
            if old_id != agent_id {
                state.attached.remove(old_id);
            }
        }
        if let Some(device_id) = device_key(&config) {
            state
                .device_agents
                .insert(device_id.to_string(), agent_id.clone());
        }
        state.attached.insert(agent_id.clone());
        state.cards.insert(agent_id.clone(), card.clone());
    }
    // 线 C update 联动: refresh the exposed ability metadata with the new card.
    if previous_agent_id.is_some() {
        if let Some(hook) = REMOTE_ABILITY_LIFECYCLE_HOOK.get() {
            hook.on_remote_updated(previous_agent_id.as_deref(), &agent_id, &card)
                .await;
        }
    }
    Ok(agent_id)
}

/// Detach a remote A2A agent: remove it from the process-wide registry, stop
/// its facade best-effort, and drop any `device_id` mapping. A blank id is a
/// [`StatusCode::ParamError`]; an unregistered id is a NotFound-class
/// [`StatusCode::AgentGroupAgentNotFound`].
pub async fn detach_remote_a2a_agent(agent_id: &str) -> Result<(), BaseError> {
    let id = agent_id.trim();
    if id.is_empty() {
        return Err(build_error(
            StatusCode::ParamError,
            "remote a2a detach: agent_id is required",
        ));
    }
    let Some(agent) = get_remote_agent(id) else {
        return Err(build_error(
            StatusCode::AgentGroupAgentNotFound,
            format!("remote a2a detach: agent '{id}' is not registered"),
        ));
    };
    // 线 C: pull the exposed metadata out of every local ability manager BEFORE
    // unregistering, so the LLM stops seeing the capability first.
    if let Some(hook) = REMOTE_ABILITY_LIFECYCLE_HOOK.get() {
        hook.on_remote_detached(id).await;
    }
    unregister_remote_agent(id);
    let _ = agent.stop().await;
    if let Ok(mut state) = attach_state().lock() {
        state.attached.remove(id);
        state.cards.remove(id);
        state.device_agents.retain(|_, v| v.as_str() != id);
    }
    Ok(())
}

/// Agent ids registered through [`attach_remote_a2a_agent`] (sorted; agents
/// mirrored into the registry by the JNI host are not listed).
pub fn attached_remote_agent_ids() -> Vec<String> {
    let mut ids: Vec<String> = attach_state()
        .lock()
        .map(|state| state.attached.iter().cloned().collect())
        .unwrap_or_default();
    ids.sort();
    ids
}

/// The agent id currently bound to a SoftBus `device_id`, if any.
pub fn attached_agent_id_by_device(device_id: &str) -> Option<String> {
    let key = device_id.trim();
    if key.is_empty() {
        return None;
    }
    attach_state()
        .lock()
        .ok()
        .and_then(|state| state.device_agents.get(key).cloned())
}

/// The normalized, non-blank `device_id`, when present.
fn device_key(config: &RemoteA2aAttachConfig) -> Option<&str> {
    config
        .device_id
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
}

fn card_str<'a>(card: &'a Value, key: &str) -> Option<&'a str> {
    card.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Agent id resolution: explicit config id > card `name` > `device_id`.
fn resolve_agent_id(config: &RemoteA2aAttachConfig, card: &Value) -> Result<String, BaseError> {
    if let Some(id) = config
        .agent_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Ok(id.to_string());
    }
    if let Some(name) = card_str(card, "name") {
        return Ok(name.to_string());
    }
    if let Some(device_id) = device_key(config) {
        return Ok(device_id.to_string());
    }
    Err(build_error(
        StatusCode::SysOperationCardParamError,
        format!(
            "remote a2a attach: cannot determine agent_id (card carries no name), endpoint={}",
            config.endpoint.trim()
        ),
    ))
}

/// The card's `capabilities.streaming` flag; absent → `true` (mirrors the
/// `A2aClientConfig` streaming default).
fn card_streaming_enabled(card: &Value) -> bool {
    card.get("capabilities")
        .and_then(|c| c.get("streaming"))
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

/// Convert the JSON-object `auth_headers` into the string map
/// [`super::RemoteClientConfig::auth_headers`] expects; non-string values are
/// dropped (mirrors the well-known resolver's header filtering).
fn auth_headers_map(auth_headers: Option<&Value>) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Some(obj) = auth_headers.and_then(Value::as_object) {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                map.insert(k.clone(), s.to_string());
            }
        }
    }
    map
}

/// Build the descriptor from the fetched card + config. Empty `type_` lets
/// `RemoteClientFactory::create` resolve by protocol name (`"a2a"` → the
/// bundled A2A provider). The url is normalized to the full JSON-RPC url with
/// a trailing slash, mirroring the adapter's interface-url normalization.
fn build_remote_agent_descriptor(
    config: &RemoteA2aAttachConfig,
    card: &Value,
    agent_id: &str,
) -> RemoteAgentDescriptor {
    let mut kwargs = HashMap::new();
    kwargs.insert(REMOTE_CARD_KWARGS_KEY.to_string(), card.clone());
    RemoteAgentDescriptor {
        agent_id: agent_id.to_string(),
        version: card_str(card, "version").unwrap_or("v1").to_string(),
        description: card_str(card, "description").unwrap_or("").to_string(),
        topic: String::new(),
        protocol: ProtocolEnum::A2a,
        type_: String::new(),
        url: format!("{}/", normalize_json_rpc_url(config.endpoint.trim())),
        kwargs,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use serde_json::Value;

    use super::*;
    use crate::remote_agent_access::remoteclient::{RemoteInvokeResult, RemoteStreamFrame};

    struct FakeAgent;

    #[async_trait::async_trait]
    impl A2aCapableRemoteAgent for FakeAgent {
        fn agent_id(&self) -> &str {
            "attach-test-detach"
        }
        fn is_streaming_enabled(&self) -> bool {
            true
        }
        async fn invoke(
            &self,
            _inputs: HashMap<String, Value>,
            _timeout_seconds: f64,
        ) -> Result<RemoteInvokeResult, BaseError> {
            Ok(HashMap::new())
        }
        async fn invoke_streaming(
            &self,
            _inputs: HashMap<String, Value>,
            _sink: futures::channel::mpsc::Sender<RemoteStreamFrame>,
        ) -> Result<RemoteInvokeResult, BaseError> {
            Ok(HashMap::new())
        }
        async fn cancel_remote_task(&self, _task_id: &str) -> Result<bool, BaseError> {
            Ok(false)
        }
        async fn stop(&self) -> Result<(), BaseError> {
            Ok(())
        }
    }

    #[test]
    fn config_defaults_match_remote_client_config() {
        let c = RemoteA2aAttachConfig::new("http://h:1");
        assert!(c.verify_ssl, "verify_ssl defaults to true (java parity)");
        assert!(c.card_path.is_none());
        assert!(c.device_id.is_none());
        assert!(c.agent_id.is_none());
        assert!(c.auth_headers.is_none());
        assert!(c.ssl_cert.is_none());
        assert!(c.fetch_timeout_secs.is_none());
    }

    #[test]
    fn resolve_agent_id_prefers_explicit_then_card_name_then_device() {
        let card = serde_json::json!({"name": "navi"});
        let mut c = RemoteA2aAttachConfig::new("http://h:1");
        c.device_id = Some("dev-1".into());
        assert_eq!(resolve_agent_id(&c, &card).unwrap(), "navi");
        c.agent_id = Some("explicit".into());
        assert_eq!(resolve_agent_id(&c, &card).unwrap(), "explicit");
        let no_name = serde_json::json!({"version": "1.0"});
        assert_eq!(resolve_agent_id(&c, &no_name).unwrap(), "explicit");
        c.agent_id = None;
        assert_eq!(resolve_agent_id(&c, &no_name).unwrap(), "dev-1");
        c.device_id = None;
        assert!(resolve_agent_id(&c, &no_name).is_err());
    }

    #[test]
    fn descriptor_uses_card_fields_and_normalized_url() {
        let card = serde_json::json!({
            "name": "navi", "description": "点餐助手", "version": "2.0",
        });
        let c = RemoteA2aAttachConfig::new("http://h:1");
        let d = build_remote_agent_descriptor(&c, &card, "navi");
        assert_eq!(d.agent_id, "navi");
        assert_eq!(d.version, "2.0");
        assert_eq!(d.description, "点餐助手");
        assert_eq!(d.protocol, ProtocolEnum::A2a);
        assert!(d.type_.is_empty());
        assert_eq!(d.url, "http://h:1/a2a/jsonrpc/");
        assert_eq!(d.kwargs.get(REMOTE_CARD_KWARGS_KEY), Some(&card));
    }

    #[test]
    fn descriptor_defaults_version_and_keeps_jsonrpc_url() {
        let card = serde_json::json!({"name": "navi"});
        let c = RemoteA2aAttachConfig::new("http://h:1/a2a/jsonrpc/");
        let d = build_remote_agent_descriptor(&c, &card, "navi");
        assert_eq!(d.version, "v1");
        assert_eq!(d.url, "http://h:1/a2a/jsonrpc/");
    }

    #[test]
    fn auth_headers_map_keeps_string_values_only() {
        let v = serde_json::json!({"Authorization": "Bearer t", "x": 1, "y": null});
        let m = auth_headers_map(Some(&v));
        assert_eq!(m.len(), 1);
        assert_eq!(
            m.get("Authorization").map(String::as_str),
            Some("Bearer t")
        );
        assert!(auth_headers_map(None).is_empty());
        assert!(auth_headers_map(Some(&serde_json::json!("not-an-object"))).is_empty());
    }

    #[test]
    fn card_streaming_enabled_defaults_true() {
        assert!(card_streaming_enabled(&serde_json::json!({})));
        assert!(!card_streaming_enabled(
            &serde_json::json!({"capabilities": {"streaming": false}})
        ));
        assert!(card_streaming_enabled(
            &serde_json::json!({"capabilities": {"streaming": true}})
        ));
    }

    #[tokio::test]
    async fn attach_rejects_blank_endpoint_before_network() {
        let err = attach_remote_a2a_agent(RemoteA2aAttachConfig::new("   "))
            .await
            .unwrap_err();
        assert_eq!(err.status(), StatusCode::ParamError);
    }

    #[tokio::test]
    async fn detach_unknown_agent_is_not_found() {
        let err = detach_remote_a2a_agent("attach-test-missing-agent")
            .await
            .unwrap_err();
        assert_eq!(err.status(), StatusCode::AgentGroupAgentNotFound);
    }

    #[tokio::test]
    async fn detach_unregisters_and_clears_device_mapping() {
        // Insert state as a successful attach would (no network involved).
        let agent: Arc<dyn A2aCapableRemoteAgent> = Arc::new(FakeAgent);
        register_remote_agent("attach-test-detach", agent);
        if let Ok(mut state) = attach_state().lock() {
            state
                .device_agents
                .insert("attach-test-dev".into(), "attach-test-detach".into());
            state.attached.insert("attach-test-detach".into());
        }
        assert_eq!(
            attached_agent_id_by_device("attach-test-dev").as_deref(),
            Some("attach-test-detach")
        );
        detach_remote_a2a_agent("attach-test-detach").await.unwrap();
        assert!(get_remote_agent("attach-test-detach").is_none());
        assert!(attached_agent_id_by_device("attach-test-dev").is_none());
        assert!(!attached_remote_agent_ids().contains(&"attach-test-detach".to_string()));
        // Double detach is a NotFound-class error.
        assert!(detach_remote_a2a_agent("attach-test-detach").await.is_err());
    }
}
