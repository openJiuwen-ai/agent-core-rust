//! TaiChu host prompt-hook bridge.
//!
//! PORT NOTE (jiuwen-core): this module is kept verbatim from the TaiChu
//! repo. It compiles only inside the TaiChu host, where the `agent-session`
//! and `taichu-plugin` crates exist (`host-bridge` feature upstream). This
//! repository does not carry those crates, so the `host-bridge` feature is a
//! non-buildable marker here and the module is excluded from compilation;
//! it is retained as the reference implementation for wiring toollery into
//! a host's `AgentSession::prompt` lifecycle.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use agent_session::session::{AgentSession, ToolleryHook, ToolleryHookOutcome};
use serde::{Deserialize, Serialize};

pub trait ToolSearchCaller: Send + Sync {
    fn name(&self) -> &str;
    fn tool_search(
        &self,
        input_json: &str,
    ) -> Result<String, Box<dyn std::error::Error + Send + Sync>>;
}

pub struct PluginManagerToolSearchCaller {
    name: String,
    manager: Arc<taichu_plugin::PluginManager>,
    host_services: taichu_plugin::PluginHostServices,
    instance: Mutex<Option<taichu_plugin::LoadedPlugin>>,
}

impl PluginManagerToolSearchCaller {
    pub fn new(
        name: impl Into<String>,
        manager: Arc<taichu_plugin::PluginManager>,
        host_services: taichu_plugin::PluginHostServices,
    ) -> Self {
        Self {
            name: name.into(),
            manager,
            host_services,
            instance: Mutex::new(None),
        }
    }
}

impl ToolSearchCaller for PluginManagerToolSearchCaller {
    fn name(&self) -> &str {
        &self.name
    }

    fn tool_search(
        &self,
        input_json: &str,
    ) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        let mut instance = self.instance.lock().map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::Other,
                "tool_search plugin instance lock poisoned",
            )
        })?;
        if instance.is_none() {
            let plugin = if let Some(plugin) =
                self.manager
                    .create_builtin_instance("tool_search")
                    .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?
            {
                plugin
            } else {
                let library = self.manager.registry().tool_search().ok_or_else(|| {
                    std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        "plugin slot `tool_search` is not loaded",
                    )
                })?;
                taichu_plugin::create_plugin_instance(library)
                    .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?
            };
            plugin
                .bind_host_services(&self.host_services)
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?;
            *instance = Some(plugin);
        }
        let plugin = instance
            .as_ref()
            .and_then(|plugin| plugin.as_tool_search())
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "loaded plugin is not a tool_search plugin",
                )
            })?;
        plugin
            .tool_search(input_json)
            .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ToolSearchRequest {
    schema_version: u32,
    op: String,
    session_id: String,
    workspace_dir: String,
    manuals_dir: Option<String>,
    persistence_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    config: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mode_override: Option<String>,
    tool_domains: ToolDomainsWire,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    query: Option<ToolSearchQuery>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    capabilities: Option<ToolSearchCapabilities>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ToolSearchQuery {
    query_text: String,
    agent_role: String,
    runs_on: Vec<String>,
    session_context_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ToolSearchCapabilities {
    active_tools: Vec<String>,
    visible_skills: Vec<String>,
    agent_role: String,
    parent_session_id: Option<String>,
    device_type: String,
    runs_on: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct ToolDomainsWire {
    pub basic_tool: bool,
    pub grep: bool,
    pub bash: bool,
    pub web: bool,
    pub device: bool,
    pub cron: bool,
    pub skills: bool,
    pub agent: bool,
}

impl Default for ToolDomainsWire {
    fn default() -> Self {
        Self {
            basic_tool: true,
            grep: true,
            bash: true,
            web: true,
            device: true,
            cron: true,
            skills: true,
            agent: true,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct ToolSearchResponse {
    ok: bool,
    #[allow(dead_code)]
    mode: Option<String>,
    decision: Option<serde_json::Value>,
    #[serde(default)]
    diagnostic: Option<serde_json::Value>,
    apply: Option<ToolleryApplyPlan>,
    error: Option<String>,
    #[serde(default)]
    always_on_skills: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct ToolleryApplyPlan {
    skill_filter: Option<Vec<String>>,
    #[allow(dead_code)]
    active_tools: Option<Vec<String>>,
    #[serde(default)]
    restore_after_prompt: bool,
}

#[derive(Clone, Default)]
pub struct ToolSearchPromptHookConfig {
    pub manuals_dir: Option<PathBuf>,
    pub persistence_dir: Option<PathBuf>,
    pub config: Option<serde_json::Value>,
    pub config_resolver: Option<ToolleryConfigResolver>,
    pub config_file: Option<PathBuf>,
    pub mode_override: Option<String>,
    tool_domains: ToolDomainsWire,
}

#[derive(Debug, Clone)]
pub struct ToolleryConfigResolveContext {
    pub session_id: String,
    pub workspace_dir: PathBuf,
    pub user_id: Option<String>,
}

pub type ToolleryConfigResolver =
    Arc<dyn Fn(&ToolleryConfigResolveContext) -> Option<serde_json::Value> + Send + Sync>;

impl ToolSearchPromptHookConfig {
    pub fn with_tool_domains(
        mut self,
        basic_tool: bool,
        grep: bool,
        bash: bool,
        web: bool,
        device: bool,
        cron: bool,
        skills: bool,
        agent: bool,
    ) -> Self {
        self.tool_domains = ToolDomainsWire {
            basic_tool,
            grep,
            bash,
            web,
            device,
            cron,
            skills,
            agent,
        };
        self
    }

    fn resolved_config(&self, ctx: &ToolleryConfigResolveContext) -> Option<serde_json::Value> {
        self.config_resolver
            .as_ref()
            .and_then(|resolve| resolve(ctx))
            .or_else(|| self.config.clone())
            .or_else(|| toollery_config_from_taichu_json(self.config_file.as_deref()))
    }
}

pub struct ToolSearchPromptHook {
    plugin: Arc<dyn ToolSearchCaller>,
    config: ToolSearchPromptHookConfig,
    session_user_ids: Mutex<HashMap<String, String>>,
    initialized_sessions: tokio::sync::Mutex<HashMap<String, String>>,
}

impl ToolSearchPromptHook {
    pub fn new(plugin: Arc<dyn ToolSearchCaller>, config: ToolSearchPromptHookConfig) -> Self {
        Self {
            plugin,
            config,
            session_user_ids: Mutex::new(HashMap::new()),
            initialized_sessions: tokio::sync::Mutex::new(HashMap::new()),
        }
    }

    fn config_resolve_context(
        &self,
        session_id: &str,
        workspace_dir: &Path,
        user_id: Option<&str>,
    ) -> ToolleryConfigResolveContext {
        let mut session_user_ids = self
            .session_user_ids
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let user_id = user_id
            .map(str::trim)
            .filter(|user_id| !user_id.is_empty())
            .map(|user_id| {
                session_user_ids.insert(session_id.to_string(), user_id.to_string());
                user_id.to_string()
            })
            .or_else(|| session_user_ids.get(session_id).cloned());
        ToolleryConfigResolveContext {
            session_id: session_id.to_string(),
            workspace_dir: workspace_dir.to_path_buf(),
            user_id,
        }
    }

    async fn call_plugin(&self, op: &'static str, input: String) -> Result<String, String> {
        let plugin = self.plugin.clone();
        tokio::task::spawn_blocking(move || {
            plugin
                .tool_search(&input)
                .map_err(|error| error.to_string())
        })
        .await
        .map_err(|error| format!("tool_search {op} task failed: {error}"))?
    }

    async fn ensure_session(&self, session: &Arc<AgentSession>) {
        let req = self.request(session, "init_session", None).await;
        let session_id = req.session_id.clone();
        let init_fingerprint = init_request_fingerprint(&req);
        {
            let initialized = self.initialized_sessions.lock().await;
            if initialized
                .get(&session_id)
                .is_some_and(|fingerprint| fingerprint == &init_fingerprint)
            {
                return;
            }
        }

        let Ok(input) = serde_json::to_string(&req) else {
            return;
        };
        match self.call_plugin("init_session", input).await {
            Ok(output) => match serde_json::from_str::<ToolSearchResponse>(&output) {
                Ok(response) if response.ok => {
                    self.initialized_sessions
                        .lock()
                        .await
                        .insert(session_id, init_fingerprint);
                }
                Ok(response) => {
                    tracing::warn!(
                        plugin = %self.plugin.name(),
                        error = response.error.as_deref().unwrap_or("unknown"),
                        "tool_search init_session failed"
                    );
                }
                Err(error) => {
                    tracing::warn!(plugin = %self.plugin.name(), %error, "invalid tool_search init response");
                }
            },
            Err(error) => {
                tracing::warn!(plugin = %self.plugin.name(), %error, "tool_search init_session call failed");
            }
        }
    }

    async fn request(
        &self,
        session: &Arc<AgentSession>,
        op: &str,
        query_text: Option<String>,
    ) -> ToolSearchRequest {
        let session_id = session.session_id().await;
        let workspace_dir = session.workspace_dir().await;
        let resolve_ctx = self.config_resolve_context(&session_id, &workspace_dir, None);
        let persistence_dir = self
            .config
            .persistence_dir
            .clone()
            .unwrap_or_else(|| workspace_dir.join(".taichu").join("toollery"));
        let device_type = session.device_type().await;
        let runs_on = match device_type.as_str() {
            "phone" | "mobile" => vec!["phone".to_string()],
            "cloud" => vec!["cloud".to_string()],
            _ => vec!["pc".to_string()],
        };
        let (agent_role, parent_session_id) = session
            .interaction_log_handle()
            .await
            .map(|(_, _, _, _, role, parent)| (role, parent))
            .unwrap_or_else(|| ("main".to_string(), None));
        let capabilities = ToolSearchCapabilities {
            active_tools: session.get_active_tool_names().await,
            visible_skills: session.get_visible_skill_names().await,
            agent_role: agent_role.clone(),
            parent_session_id,
            device_type,
            runs_on: runs_on.clone(),
        };

        let resolved_config = self.config.resolved_config(&resolve_ctx);
        let config_disables_toollery = resolved_config
            .as_ref()
            .is_some_and(is_disabled_toollery_config);
        let mode_override = if config_disables_toollery {
            Some("Disabled".to_string())
        } else {
            self.config.mode_override.clone()
        };

        ToolSearchRequest {
            schema_version: 1,
            op: op.to_string(),
            session_id,
            workspace_dir: workspace_dir.to_string_lossy().to_string(),
            manuals_dir: self
                .config
                .manuals_dir
                .as_ref()
                .map(|path| path.to_string_lossy().to_string()),
            persistence_dir: Some(persistence_dir.to_string_lossy().to_string()),
            config: if config_disables_toollery {
                None
            } else {
                resolved_config
            },
            mode_override,
            tool_domains: self.config.tool_domains,
            query: query_text.map(|query_text| ToolSearchQuery {
                query_text,
                agent_role,
                runs_on,
                session_context_hint: None,
            }),
            capabilities: Some(capabilities),
        }
    }
}

fn toollery_config_from_taichu_json(
    config_file: Option<&std::path::Path>,
) -> Option<serde_json::Value> {
    let path = config_file?;
    let content = std::fs::read_to_string(path).ok()?;
    let config: serde_json::Value = serde_json::from_str(&content).ok()?;
    if config.get("embedding").is_some() {
        return Some(
            embedding_config_from_value(&config).unwrap_or_else(disabled_toollery_config_json),
        );
    }
    None
}

fn disabled_toollery_config_json() -> serde_json::Value {
    serde_json::json!({ "mode": "Disabled" })
}

fn is_disabled_toollery_config(config: &serde_json::Value) -> bool {
    config
        .get("mode")
        .and_then(|value| value.as_str())
        .is_some_and(|mode| mode.eq_ignore_ascii_case("disabled"))
}

fn log_toollery_diagnostic(diagnostic: &serde_json::Value) {
    let skip_reason = diagnostic
        .get("skip_reason")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let index_ready = diagnostic
        .get("index_ready")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let manual_count = diagnostic
        .get("manual_count")
        .and_then(|value| value.as_u64())
        .unwrap_or(0);
    let proxy_doc_count = diagnostic
        .get("proxy_doc_count")
        .and_then(|value| value.as_u64())
        .unwrap_or(0);
    let error_kind = diagnostic
        .get("error_kind")
        .and_then(|value| value.as_str())
        .unwrap_or("none");
    tracing::warn!(
        skip_reason = %skip_reason,
        index_ready,
        manual_count,
        proxy_doc_count,
        error_kind,
        "tool_search decision skipped"
    );
}

fn init_request_fingerprint(req: &ToolSearchRequest) -> String {
    serde_json::to_string(&serde_json::json!({
        "config": &req.config,
        "mode_override": &req.mode_override,
    }))
    .unwrap_or_default()
}

fn embedding_config_from_value(config: &serde_json::Value) -> Option<serde_json::Value> {
    let embedding = config.get("embedding")?;
    if embedding.is_null() {
        return None;
    }
    if embedding.get("kind").and_then(|value| value.as_str()) == Some("Host") {
        let provider_id = embedding
            .get("provider_id")
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let backend_id = embedding
            .get("backend_id")
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let dimension = embedding
            .get("dimension")
            .and_then(|value| value.as_u64())
            .and_then(|value| usize::try_from(value).ok())
            .filter(|value| *value > 0);
        let max_batch_size = embedding
            .get("max_batch_size")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        return Some(serde_json::json!({
            "embedding": {
                "kind": "Host",
                "provider_id": provider_id,
                "backend_id": backend_id,
                "dimension": dimension,
                "max_batch_size": max_batch_size,
            }
        }));
    }
    let base_url = embedding
        .get("base_url")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())?;
    let model = embedding
        .get("model")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())?;
    let api_key = embedding
        .get("api_key")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty());

    let mut embedding_json = serde_json::json!({
        "base_url": base_url,
        "model": model,
    });
    if let Some(api_key) = api_key {
        embedding_json["api_key"] = serde_json::Value::String(api_key.to_string());
    }
    Some(serde_json::json!({ "embedding": embedding_json }))
}

#[async_trait::async_trait]
impl ToolleryHook for ToolSearchPromptHook {
    fn enables_dynamic_capability_selection(
        &self,
        session_id: &str,
        workspace_dir: &Path,
        user_id: &str,
    ) -> bool {
        let resolve_ctx =
            self.config_resolve_context(session_id, workspace_dir, Some(user_id));
        let config_disables_toollery = self
            .config
            .resolved_config(&resolve_ctx)
            .as_ref()
            .is_some_and(is_disabled_toollery_config);
        let override_disables_toollery = self
            .config
            .mode_override
            .as_deref()
            .is_some_and(|mode| mode.eq_ignore_ascii_case("disabled"));

        !config_disables_toollery && !override_disables_toollery
    }

    async fn before_prompt(&self, session: &Arc<AgentSession>, text: &str) -> ToolleryHookOutcome {
        self.ensure_session(session).await;

        let req = self
            .request(session, "decide", Some(text.to_string()))
            .await;
        let Ok(input) = serde_json::to_string(&req) else {
            return ToolleryHookOutcome::noop();
        };
        let output = match self.call_plugin("decide", input).await {
            Ok(output) => output,
            Err(error) => {
                tracing::warn!(plugin = %self.plugin.name(), %error, "tool_search decide call failed");
                return ToolleryHookOutcome::noop();
            }
        };
        let response = match serde_json::from_str::<ToolSearchResponse>(&output) {
            Ok(response) => response,
            Err(error) => {
                tracing::warn!(plugin = %self.plugin.name(), %error, "invalid tool_search decide response");
                return ToolleryHookOutcome::noop();
            }
        };
        if !response.ok {
            tracing::warn!(
                plugin = %self.plugin.name(),
                error = response.error.as_deref().unwrap_or("unknown"),
                "tool_search decide failed"
            );
            return ToolleryHookOutcome::noop();
        }

        if let Some(decision) = response.decision.as_ref() {
            if let Some((_, _, emitter, sid, role, parent)) = session.interaction_log_handle().await
            {
                let record = agent_session::interaction_log::build_toollery_decision_record(
                    &sid,
                    &role,
                    parent.as_deref(),
                    decision,
                );
                emitter.emit_json_record_or_warn(record).await;
            }
        } else if let Some(diagnostic) = response.diagnostic.as_ref() {
            log_toollery_diagnostic(diagnostic);
            if let Some((_, _, emitter, sid, role, parent)) = session.interaction_log_handle().await
            {
                let record = agent_session::interaction_log::build_toollery_debug_record(
                    &sid,
                    &role,
                    parent.as_deref(),
                    diagnostic,
                );
                emitter.emit_json_record_or_warn(record).await;
            }
        }

        session.set_toollery_always_on_skills(response.always_on_skills).await;
        let Some(apply) = response.apply else {
            return ToolleryHookOutcome::noop();
        };

        session
            .apply_toollery_capability_selection(
                apply
                    .skill_filter
                    .map(|skills| skills.into_iter().collect()),
                None,
            )
                .await;

        ToolleryHookOutcome {
            restore_active_tools: None,
            clear_skill_filter: apply.restore_after_prompt,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct UnusedToolSearchCaller;

    impl ToolSearchCaller for UnusedToolSearchCaller {
        fn name(&self) -> &str {
            "unused-test-caller"
        }

        fn tool_search(
            &self,
            _input_json: &str,
        ) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
            panic!("config context test must not call tool_search")
        }
    }

    fn temp_config_file(name: &str, content: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "taichu-toollery-plugin-{name}-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("time")
                .as_nanos()
        ));
        std::fs::write(&path, content).expect("write config");
        path
    }

    #[test]
    fn top_level_embedding_config_beats_legacy_provider_config() {
        let path = temp_config_file(
            "embedding-priority",
            r#"{
                "provider_proxy_generation_enabled": true,
                "embedding": {
                    "base_url": "https://embed.example/v1",
                    "model": "embed-model",
                    "api_key": "embed-key"
                },
                "providers": [{
                    "name": "legacy",
                    "base_url": "https://legacy.example/v1",
                    "api_key": "legacy-key"
                }]
            }"#,
        );

        let config = toollery_config_from_taichu_json(Some(path.as_path())).expect("config");
        let embedding = config.get("embedding").expect("embedding");
        assert_eq!(embedding["base_url"], "https://embed.example/v1");
        assert_eq!(embedding["model"], "embed-model");
        assert_eq!(embedding["api_key"], "embed-key");
        assert!(
            config.get("provider_proxy_generation_enabled").is_none(),
            "runtime feature switches must not be projected from .taichu.json"
        );

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn host_embedding_config_preserves_explicit_identity() {
        let path = temp_config_file(
            "host-embedding",
            r#"{
                "embedding": {
                    "kind": "Host",
                    "provider_id": "huawei-label-analyzer",
                    "backend_id": "doc-embedding-v1",
                    "dimension": 2,
                    "max_batch_size": 64
                }
            }"#,
        );

        let config = toollery_config_from_taichu_json(Some(path.as_path())).expect("config");
        assert_eq!(config["embedding"]["kind"], "Host");
        assert_eq!(
            config["embedding"]["provider_id"],
            "huawei-label-analyzer"
        );
        assert_eq!(config["embedding"]["backend_id"], "doc-embedding-v1");
        assert_eq!(config["embedding"]["dimension"], 2);
        assert_eq!(config["embedding"]["max_batch_size"], 64);

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn host_embedding_config_with_missing_identity_stays_explicitly_host() {
        let path = temp_config_file(
            "host-embedding-missing-identity",
            r#"{
                "embedding": {
                    "kind": "Host",
                    "provider_id": "private-provider-id"
                }
            }"#,
        );

        let config = toollery_config_from_taichu_json(Some(path.as_path())).expect("config");
        assert_eq!(config["embedding"]["kind"], "Host");
        assert_eq!(config["embedding"]["provider_id"], "private-provider-id");
        assert!(config["embedding"]["backend_id"].is_null());
        assert!(config["embedding"]["dimension"].is_null());
        assert!(config.get("mode").is_none());

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn legacy_provider_config_does_not_create_toollery_embedding_config() {
        let path = temp_config_file(
            "legacy-provider",
            r#"{
                "providers": [{
                    "name": "legacy",
                    "base_url": "https://legacy.example/v1",
                    "api_key": "legacy-key"
                }]
            }"#,
        );

        assert_eq!(toollery_config_from_taichu_json(Some(path.as_path())), None);

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn dynamic_resolver_beats_config_file_fallback() {
        let path = temp_config_file(
            "resolver-priority",
            r#"{"providers":[{"name":"legacy","base_url":"https://legacy.example/v1","api_key":"legacy-key"}]}"#,
        );
        let hook_config = ToolSearchPromptHookConfig {
            config_file: Some(path.clone()),
            config_resolver: Some(Arc::new(|ctx: &ToolleryConfigResolveContext| {
                assert_eq!(ctx.session_id, "session-1");
                Some(serde_json::json!({
                    "embedding": {
                        "base_url": "https://user.example/v1",
                        "model": "user-embed",
                        "api_key": "user-key"
                    }
                }))
            })),
            ..ToolSearchPromptHookConfig::default()
        };
        let ctx = ToolleryConfigResolveContext {
            session_id: "session-1".to_string(),
            workspace_dir: PathBuf::from("/tmp/workspace"),
            user_id: None,
        };

        let config = hook_config.resolved_config(&ctx).expect("config");
        let embedding = config.get("embedding").expect("embedding");
        assert_eq!(embedding["base_url"], "https://user.example/v1");
        assert_eq!(embedding["model"], "user-embed");
        assert_eq!(embedding["api_key"], "user-key");

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn dynamic_resolver_beats_static_config_fallback() {
        let hook_config = ToolSearchPromptHookConfig {
            config: Some(serde_json::json!({
                "embedding": {
                    "base_url": "https://static.example/v1",
                    "model": "static-embed"
                }
            })),
            config_resolver: Some(Arc::new(|_ctx: &ToolleryConfigResolveContext| {
                Some(serde_json::json!({
                    "embedding": {
                        "base_url": "https://volatile.example/v1",
                        "model": "volatile-embed",
                        "api_key": "volatile-key"
                    }
                }))
            })),
            ..ToolSearchPromptHookConfig::default()
        };
        let ctx = ToolleryConfigResolveContext {
            session_id: "session-1".to_string(),
            workspace_dir: PathBuf::from("/tmp/workspace"),
            user_id: None,
        };

        let config = hook_config.resolved_config(&ctx).expect("config");
        let embedding = config.get("embedding").expect("embedding");
        assert_eq!(embedding["base_url"], "https://volatile.example/v1");
        assert_eq!(embedding["model"], "volatile-embed");
        assert_eq!(embedding["api_key"], "volatile-key");
    }

    #[test]
    fn materialization_user_identity_is_reused_for_prompt_resolution() {
        let hook = ToolSearchPromptHook::new(
            Arc::new(UnusedToolSearchCaller),
            ToolSearchPromptHookConfig::default(),
        );
        let workspace = std::path::Path::new("/tmp/workspace");

        let materialization =
            hook.config_resolve_context("session-1", workspace, Some("user-1"));
        let prompt = hook.config_resolve_context("session-1", workspace, None);

        assert_eq!(materialization.user_id.as_deref(), Some("user-1"));
        assert_eq!(prompt.user_id.as_deref(), Some("user-1"));
    }

    struct ProbeBuiltinToolSearch {
        bind_count: Arc<AtomicUsize>,
    }

    impl taichu_plugin::BuiltinPlugin for ProbeBuiltinToolSearch {
        fn name(&self) -> &str {
            "probe"
        }

        fn kind(&self) -> taichu_plugin::PluginKind {
            taichu_plugin::PluginKind::ToolSearch
        }

        fn bind_host_services(
            &self,
            _services: &taichu_plugin::PluginHostServices,
        ) -> Result<(), String> {
            self.bind_count.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }

        fn init(
            &self,
            _session_id: &str,
            _model_policy: &taichu_plugin::ModelPolicySnapshot,
            _user_data_root: &std::path::Path,
        ) -> Result<(), String> {
            Ok(())
        }

        fn as_tool_search(&self) -> Option<&dyn taichu_plugin::BuiltinToolSearch> {
            Some(self)
        }
    }

    impl taichu_plugin::BuiltinToolSearch for ProbeBuiltinToolSearch {
        fn tool_search(&self, query: &str) -> Result<String, String> {
            Ok(format!("builtin:{query}"))
        }
    }

    #[test]
    fn plugin_manager_tool_search_caller_uses_builtin_slot() {
        let root = tempfile::tempdir().expect("tempdir");
        let plugin_json = root.path().join("plugin.json");
        std::fs::write(
            &plugin_json,
            r#"{
  "plugins": {
    "installs": {
      "tool_search": {
        "probe": {
          "version": "0.1.0",
          "description": "test builtin tool search",
          "builtin": true
        }
      }
    }
  }
}"#,
        )
        .expect("write plugin manifest");

        let mut manager = taichu_plugin::PluginManager::from_config_files(&[plugin_json.as_path()])
            .expect("plugin manager");
        let bind_count = Arc::new(AtomicUsize::new(0));
        manager.register_builtin(Arc::new(ProbeBuiltinToolSearch {
            bind_count: bind_count.clone(),
        }));
        let slots = HashMap::from([("tool_search".to_string(), "probe".to_string())]);
        assert!(manager.load_slots(&slots).is_empty());

        let caller = PluginManagerToolSearchCaller::new(
            "probe",
            Arc::new(manager),
            taichu_plugin::PluginHostServices::default(),
        );

        assert_eq!(
            caller.tool_search("needle").expect("tool_search"),
            "builtin:needle"
        );
        assert_eq!(bind_count.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn request_wire_includes_capability_snapshot_fields() {
        let req = ToolSearchRequest {
            schema_version: 1,
            op: "decide".to_string(),
            session_id: "session-1".to_string(),
            workspace_dir: "/tmp/workspace".to_string(),
            manuals_dir: Some("/tmp/manuals".to_string()),
            persistence_dir: Some("/tmp/persist".to_string()),
            config: None,
            mode_override: None,
            tool_domains: ToolDomainsWire::default(),
            query: Some(ToolSearchQuery {
                query_text: "query".to_string(),
                agent_role: "child".to_string(),
                runs_on: vec!["pc".to_string()],
                session_context_hint: None,
            }),
            capabilities: Some(ToolSearchCapabilities {
                active_tools: vec!["load_skill".to_string()],
                visible_skills: vec!["harmony".to_string()],
                agent_role: "child".to_string(),
                parent_session_id: Some("parent-1".to_string()),
                device_type: "desktop".to_string(),
                runs_on: vec!["pc".to_string()],
            }),
        };

        let value = serde_json::to_value(req).unwrap();
        let capabilities = value.get("capabilities").unwrap();
        assert_eq!(
            capabilities.get("active_tools").unwrap(),
            &serde_json::json!(["load_skill"])
        );
        assert_eq!(
            capabilities.get("visible_skills").unwrap(),
            &serde_json::json!(["harmony"])
        );
        assert_eq!(capabilities.get("agent_role").unwrap(), "child");
        assert_eq!(capabilities.get("parent_session_id").unwrap(), "parent-1");
        assert_eq!(capabilities.get("device_type").unwrap(), "desktop");
        assert_eq!(
            capabilities.get("runs_on").unwrap(),
            &serde_json::json!(["pc"])
        );
    }
}
